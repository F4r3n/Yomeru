use anyhow::{Context, anyhow, bail};
use fst::Map;
use jmdict_types::label::WordLabel;
use jmdict_types::{ArchivedWordEntry, WordEntry};
use once_cell::sync::OnceCell;
use postcard::from_bytes;
use std::ops::Range;
use std::sync::Arc;

static DICT: OnceCell<DictionaryInner> = OnceCell::new();

/// A part of the dictionary file, read where it lies in the file's buffer.
/// Copying the parts out would hold the whole file twice, for good in WASM,
/// whose memory never shrinks.
pub(crate) struct Part {
    file: Arc<Vec<u8>>,
    range: Range<usize>,
}

impl AsRef<[u8]> for Part {
    fn as_ref(&self) -> &[u8] {
        self.file.get(self.range.clone()).unwrap_or_default()
    }
}

pub(crate) struct DictionaryInner {
    pub(crate) fst: Map<Part>,
    pub(crate) lookup_table: Vec<Vec<u32>>,
    pub(crate) entries_bytes: Part,
    /// (ent_seq, byte_offset) sorted by ent_seq, for binary-search lookup.
    pub(crate) seq_index: Vec<(u32, u32)>,
}

/// Load the binary dictionary produced by `jmdict-build` into the process-global
/// `OnceCell`. Idempotent: a second call with different bytes silently reuses the
/// first set — if you ever need a reload API, migrate `DICT` to `arc-swap` or
/// `Mutex<Option<…>>`.
pub fn init(bytes: &[u8]) -> anyhow::Result<()> {
    if DICT.get().is_some() {
        return Ok(());
    }
    init_owned(bytes.to_vec())
}

/// [`init`] for a caller done with `bytes`: they are kept, not copied.
pub fn init_owned(bytes: Vec<u8>) -> anyhow::Result<()> {
    if DICT.get().is_some() {
        return Ok(());
    }
    let inner = parse_binary(bytes)?;
    DICT.set(inner).map_err(|_| anyhow!("DICT already set"))?;
    Ok(())
}

/// Back-compat alias used by some host tests.
pub fn init_for_testing(bytes: &[u8]) -> anyhow::Result<()> {
    init(bytes)
}

pub(crate) fn fst_get(key: &str) -> Option<u64> {
    DICT.get()?.fst.get(key.as_bytes())
}

/// The FST walked once along a text, so the keys tried against that text
/// don't each start again from the root.
///
/// `states[i]` is where the walk stands after the text's first `i` bytes.
/// The walk stops at the first byte no key continues with, so a key sharing
/// more than `reach()` bytes with the text can't exist: [`FstWalk::get`]
/// answers it without touching the FST. Any other key resumes from the
/// state where it parts from the text.
#[derive(Default)]
pub(crate) struct FstWalk {
    states: Vec<(fst::raw::Node<'static>, fst::raw::Output)>,
}

impl FstWalk {
    /// Walk the dictionary's FST along `text`. Without a dictionary, every
    /// later [`FstWalk::get`] misses.
    pub(crate) fn walk(&mut self, text: &str) {
        self.states.clear();
        let Some(dict) = DICT.get() else {
            return;
        };
        let fst = dict.fst.as_fst();
        let mut node = fst.root();
        let mut out = fst::raw::Output::zero();
        self.states.push((node, out));
        for &b in text.as_bytes() {
            let Some(i) = node.find_input(b) else {
                break;
            };
            let t = node.transition(i);
            out = out.cat(t.out);
            node = fst.node(t.addr);
            self.states.push((node, out));
        }
    }

    /// Whether some key starts with the walked text's first `len` bytes.
    pub(crate) fn reaches(&self, len: usize) -> bool {
        len < self.states.len()
    }

    /// `fst_get(key)`, for a `key` tried against the walked `text`.
    pub(crate) fn get(&self, text: &str, key: &str) -> Option<u64> {
        let dict = DICT.get()?;
        let shared = text
            .bytes()
            .zip(key.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        // Past the reach, the walk proved no key starts this way.
        let &(mut node, mut out) = self.states.get(shared)?;
        let fst = dict.fst.as_fst();
        for &b in key.as_bytes().get(shared..)? {
            let t = node.transition(node.find_input(b)?);
            out = out.cat(t.out);
            node = fst.node(t.addr);
        }
        node.is_final()
            .then(|| out.cat(node.final_output()).value())
    }
}

pub(crate) fn get_entry_group(group_idx: u64) -> Option<&'static [u32]> {
    DICT.get()
        .and_then(|d| d.lookup_table.get(group_idx as usize))
        .map(Vec::as_slice)
}

/// Zero-copy access to the entry at byte `idx` in the entries blob.
///
/// Returns a reference straight into the process-global buffer — no allocation,
/// no decode. The `'static` lifetime is sound because `DICT` is a `OnceCell`
/// that, once set, lives for the rest of the process and is never mutated.
pub(crate) fn get_entry(idx: u32) -> Option<&'static ArchivedWordEntry> {
    let dict = DICT.get()?;
    let bytes: &'static [u8] = dict.entries_bytes.as_ref();
    let pos = idx as usize;
    let len_end = pos.checked_add(4)?;
    let len_bytes = bytes.get(pos..len_end)?;
    let len = u32::from_le_bytes(len_bytes.try_into().ok()?) as usize;
    let end = len_end.checked_add(len)?;
    let entry_bytes = bytes.get(len_end..end)?;
    // SAFETY: every entry in the blob was bytecheck-validated once at init
    // (see `validate_entries`), and the buffer is immutable for 'static, so the
    // archived layout is known-good and outlives this reference.
    Some(unsafe { rkyv::access_unchecked::<ArchivedWordEntry>(entry_bytes) })
}

/// Look up an entry by its JMdict ent_seq (sequence) number.
pub fn lookup_by_sequence(seq: u32) -> Option<&'static ArchivedWordEntry> {
    let dict = DICT.get()?;
    let pos = dict
        .seq_index
        .binary_search_by_key(&seq, |(s, _)| *s)
        .ok()?;
    let offset = dict.seq_index.get(pos)?.1;
    get_entry(offset)
}

/// What a list row shows of the entry `seq` (see [`WordLabel`]); `None`
/// when it isn't in the dictionary.
pub fn word_label(seq: u32) -> Result<Option<WordLabel>, rkyv::rancor::Error> {
    let Some(entry) = lookup_by_sequence(seq) else {
        return Ok(None);
    };
    let owned = rkyv::deserialize::<WordEntry, rkyv::rancor::Error>(entry)?;
    Ok(Some(WordLabel::of(&owned)))
}

pub(crate) fn fst_prefix_search(prefix: &str) -> Vec<(String, u64)> {
    let dict = match DICT.get() {
        Some(d) => d,
        None => return vec![],
    };
    use fst::Automaton;
    use fst::automaton::Str;
    let automaton = Str::new(prefix).starts_with();
    use fst::IntoStreamer;
    use fst::Streamer;
    let mut stream = dict.fst.search(automaton).into_stream();
    let mut results = Vec::new();
    while let Some((k, v)) = stream.next() {
        if let Ok(s) = std::str::from_utf8(k) {
            results.push((s.to_owned(), v));
        }
    }
    results
}

pub fn is_loaded() -> bool {
    DICT.get().is_some()
}

fn parse_binary(file: Vec<u8>) -> anyhow::Result<DictionaryInner> {
    let file = Arc::new(file);
    let bytes = file.as_slice();
    let part = |start: usize, len: usize| Part {
        file: Arc::clone(&file),
        range: start..start + len,
    };
    if bytes.len() < 9 {
        bail!("Dictionary binary too short");
    }
    if bytes.get(0..4) != Some(b"JMDI".as_slice()) {
        bail!("Invalid magic bytes");
    }
    let version = bytes.get(4).copied().unwrap_or(0);
    // xtask/docker-entrypoint.sh reads the version from this line.
    if version != 10 {
        bail!("Unsupported dictionary version {version}");
    }

    let mut pos = 5usize;

    let read_u32 = |bytes: &[u8], pos: usize| -> anyhow::Result<usize> {
        let raw = bytes
            .get(pos..pos + 4)
            .with_context(|| format!("dictionary binary truncated reading length at {pos}"))?;
        Ok(u32::from_le_bytes(raw.try_into()?) as usize)
    };
    let read_slice = |pos: usize, len: usize, what: &str| -> anyhow::Result<&[u8]> {
        bytes.get(pos..pos + len).with_context(|| {
            format!("dictionary binary truncated reading {what} ({len} bytes at {pos})")
        })
    };

    let fst_len = read_u32(bytes, pos)?;
    pos += 4;
    read_slice(pos, fst_len, "fst")?;
    let fst = Map::new(part(pos, fst_len))?;
    pos += fst_len;

    let lt_len = read_u32(bytes, pos)?;
    pos += 4;
    let lookup_table: Vec<Vec<u32>> = from_bytes(read_slice(pos, lt_len, "lookup table")?)?;
    pos += lt_len;

    let entries_len = read_u32(bytes, pos)?;
    pos += 4;
    let entries = read_slice(pos, entries_len, "entries")?;
    let entries_bytes = part(pos, entries_len);
    pos += entries_len;

    let seq_len = read_u32(bytes, pos)?;
    pos += 4;
    let seq_index: Vec<(u32, u32)> = from_bytes(read_slice(pos, seq_len, "seq index")?)?;

    // Validate every archived entry once, up front. This turns a corrupt blob —
    // or a `jmdict-types/full` feature mismatch between builder and reader — into
    // a loud init error instead of silent garbage, and lets `get_entry` use the
    // unchecked (zero-cost) access on the hot path.
    validate_entries(entries)?;

    Ok(DictionaryInner {
        fst,
        lookup_table,
        entries_bytes,
        seq_index,
    })
}

/// Walk the length-prefixed entries blob and bytecheck-validate each archived
/// `WordEntry`. Run once at init so the runtime hot path can skip validation.
fn validate_entries(bytes: &[u8]) -> anyhow::Result<()> {
    let mut pos = 0usize;
    while pos < bytes.len() {
        let len_end = pos
            .checked_add(4)
            .ok_or_else(|| anyhow!("entry length overflow at {pos}"))?;
        let len_bytes = bytes
            .get(pos..len_end)
            .ok_or_else(|| anyhow!("truncated entry length at {pos}"))?;
        let len = u32::from_le_bytes(len_bytes.try_into()?) as usize;
        let end = len_end
            .checked_add(len)
            .ok_or_else(|| anyhow!("entry body overflow at {pos}"))?;
        let entry = bytes
            .get(len_end..end)
            .ok_or_else(|| anyhow!("truncated entry body at {pos}"))?;
        rkyv::access::<ArchivedWordEntry, rkyv::rancor::Error>(entry)
            .map_err(|e| anyhow!("entry at offset {pos} failed rkyv validation: {e}"))?;
        pos = end;
    }
    Ok(())
}
