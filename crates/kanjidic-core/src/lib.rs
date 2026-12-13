//! Pure-Rust KANJIDIC runtime: binary loader + lookup. `kanjidic-wasm` is a
//! thin `#[wasm_bindgen]` shim on top of this.

use anyhow::{anyhow, bail, Context};
use japanese_utils::is_kanji;
use kanjidic_types::{KanjiEntry, KanjiRecord, PartIndexRecord, PartInfo, PartSearch, Stroke};
use once_cell::sync::OnceCell;
use postcard::from_bytes;
use serde::Deserialize;
use std::collections::HashMap;

pub mod parts;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;
use parts::PartIndex;

static KDICT: OnceCell<KanjiDictInner> = OnceCell::new();

/// Mnemonic phrases by kanji, from `kanji-mnemonics.tsv`. A separate file so
/// rebuilding `kanjidic.bin` from a newer KANJIDIC never touches them.
static MNEMONICS: OnceCell<HashMap<char, String>> = OnceCell::new();

/// Plain names for kanji parts, from `part-names.tsv` ("roof" for 宀, where
/// KANJIDIC says "katakana u radical (no. 40)"). Same separate-file reasoning
/// as [`MNEMONICS`].
static PART_NAMES: OnceCell<HashMap<char, String>> = OnceCell::new();

struct KanjiDictInner {
    version: u8,
    entries: Section,
    /// The postcard [`PartIndexRecord`], decoded on first use. Empty before
    /// version 3.
    parts: Vec<u8>,
    /// Each kanji's postcard `Vec<Stroke>`. Empty before version 5.
    strokes: Section,
}

/// Records keyed by codepoint: `(codepoint, byte offset)` pairs sorted for
/// binary search, and the blob of `u32 LE` length-prefixed records.
#[derive(Default)]
struct Section {
    index: Vec<(u32, u32)>,
    data: Vec<u8>,
}

impl Section {
    fn get(&self, codepoint: u32) -> Option<&[u8]> {
        let pos = self
            .index
            .binary_search_by_key(&codepoint, |&(cp, _)| cp)
            .ok()?;
        let offset = self.index.get(pos)?.1 as usize;
        let len = u32::from_le_bytes(self.data.get(offset..offset + 4)?.try_into().ok()?) as usize;
        self.data.get(offset + 4..offset + 4 + len)
    }

    /// Reads a section starting at `*pos` (count, index, data length, data)
    /// and moves `*pos` past it.
    fn read(bytes: &[u8], pos: &mut usize) -> anyhow::Result<Self> {
        let count = read_u32(bytes, *pos)? as usize;
        *pos += 4;
        let mut index = Vec::with_capacity(count);
        for _ in 0..count {
            index.push((read_u32(bytes, *pos)?, read_u32(bytes, *pos + 4)?));
            *pos += 8;
        }
        let data_len = read_u32(bytes, *pos)? as usize;
        *pos += 4;
        let data = bytes
            .get(*pos..*pos + data_len)
            .context("data blob truncated")?
            .to_vec();
        *pos += data_len;
        Ok(Section { index, data })
    }
}

fn read_u32(bytes: &[u8], pos: usize) -> anyhow::Result<u32> {
    let raw = bytes
        .get(pos..pos + 4)
        .with_context(|| format!("kanjidic binary truncated at {pos}"))?;
    Ok(u32::from_le_bytes(raw.try_into()?))
}

/// Entry layout of version-1 binaries, from before KanjiVG parts. Still read
/// so a server whose dictionary volume predates parts keeps working.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct KanjiEntryV1 {
    literal: char,
    stroke_count: u8,
    grade: Option<u8>,
    freq: Option<u16>,
    jlpt: Option<u8>,
    on_readings: Vec<String>,
    kun_readings: Vec<String>,
    meanings: Vec<String>,
}

impl From<KanjiEntryV1> for KanjiEntry {
    fn from(e: KanjiEntryV1) -> Self {
        KanjiEntry {
            literal: e.literal,
            stroke_count: e.stroke_count,
            grade: e.grade,
            freq: e.freq,
            jlpt: e.jlpt,
            on_readings: e.on_readings,
            kun_readings: e.kun_readings,
            meanings: e.meanings,
            parts: vec![],
            mnemonic: None,
        }
    }
}

/// Load a KANJIDIC binary into the process-global cell. Idempotent: a second
/// call with different bytes silently reuses the first set.
pub fn init_from_bytes(bytes: &[u8]) -> anyhow::Result<()> {
    if KDICT.get().is_some() {
        return Ok(());
    }
    let inner = parse_binary(bytes)?;
    KDICT.set(inner).map_err(|_| anyhow!("KDICT already set"))?;
    Ok(())
}

pub fn is_loaded() -> bool {
    KDICT.get().is_some()
}

/// Load the mnemonic file into the process-global overlay. Idempotent like
/// [`init_from_bytes`]. Lookups work without it, just with no mnemonics.
pub fn init_mnemonics(tsv: &str) -> anyhow::Result<()> {
    if MNEMONICS.get().is_some() {
        return Ok(());
    }
    MNEMONICS
        .set(parse_tsv(tsv))
        .map_err(|_| anyhow!("MNEMONICS already set"))?;
    Ok(())
}

/// Load the part-name file. Idempotent like [`init_from_bytes`]. A named
/// part's lookup gets the name as its first meaning; a part KANJIDIC has no
/// entry for (⺍) gets a minimal entry holding just the name.
pub fn init_part_names(tsv: &str) -> anyhow::Result<()> {
    if PART_NAMES.get().is_some() {
        return Ok(());
    }
    PART_NAMES
        .set(parse_tsv(tsv))
        .map_err(|_| anyhow!("PART_NAMES already set"))?;
    Ok(())
}

fn part_name(c: char) -> Option<&'static String> {
    PART_NAMES.get()?.get(&c)
}

/// `<kanji>\t<text>` per line, the format of both overlay files. Blank lines and `#` comments are skipped,
/// as is any line that doesn't start with a single char and a tab, so one
/// bad hand edit doesn't lose the rest of the file.
fn parse_tsv(tsv: &str) -> HashMap<char, String> {
    tsv.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let (k, phrase) = l.split_once('\t')?;
            let mut chars = k.trim().chars();
            let c = chars.next()?;
            let phrase = phrase.trim();
            (chars.next().is_none() && !phrase.is_empty()).then(|| (c, phrase.to_string()))
        })
        .collect()
}

/// Lookup one kanji character.
pub fn lookup_one(ch: char) -> Option<KanjiEntry> {
    get_entry(ch as u32)
}

/// The strokes of `ch` in writing order (see [`Stroke`]); `None` for a
/// kanji KanjiVG doesn't draw, or a binary from before version 5.
pub fn strokes_for(ch: char) -> Option<Vec<Stroke>> {
    from_bytes(KDICT.get()?.strokes.get(ch as u32)?).ok()
}

/// Extract kanji chars from `word`, return entries for each.
pub fn lookup_many(word: &str) -> Vec<KanjiEntry> {
    word.chars()
        .filter(|&c| is_kanji(c) || part_name(c).is_some())
        .filter_map(|c| get_entry(c as u32))
        .collect()
}

/// Every part the kanji finder can offer, by stroke count then by how many
/// kanji use it.
pub fn parts() -> Vec<PartInfo> {
    part_index().map_or_else(Vec::new, |i| i.listed().to_vec())
}

/// The kanji containing all of `selected`, at any depth: 言 finds 語 through
/// its part 言, 口 finds it through 吾. A kanji counts as containing itself,
/// so picking 青 lists 青 too. Best known first (KANJIDIC frequency, then
/// fewer strokes); at most `max` entries come back.
pub fn kanji_with_parts(selected: &[char], max: usize) -> PartSearch {
    let (matches, open_parts) = part_index().map(|i| i.search(selected)).unwrap_or_default();
    PartSearch {
        kanji: matches
            .iter()
            .take(max)
            .filter_map(|&k| lookup_one(k))
            .collect(),
        total: matches.len() as u32,
        open_parts,
    }
}

static PART_INDEX: OnceCell<PartIndex> = OnceCell::new();

/// The finder's index: read from the binary, or for a binary from before
/// version 4, built from every entry on first use.
fn part_index() -> Option<&'static PartIndex> {
    let dict = KDICT.get()?;
    Some(PART_INDEX.get_or_init(|| {
        let stored = (!dict.parts.is_empty())
            .then(|| from_bytes::<PartIndexRecord>(&dict.parts).ok())
            .flatten();
        PartIndex::new(stored.unwrap_or_else(|| {
            let entries: Vec<KanjiEntry> = dict
                .entries
                .index
                .iter()
                .filter_map(|&(cp, _)| dict.entry(cp))
                .collect();
            parts::build_index(&entries)
        }))
    }))
}

fn get_entry(codepoint: u32) -> Option<KanjiEntry> {
    let found = KDICT.get()?.entry(codepoint);
    let c = char::from_u32(codepoint)?;
    let name = part_name(c);
    let mut e = match (found, name) {
        (Some(e), _) => e,
        (None, Some(_)) => KanjiEntry {
            literal: c,
            stroke_count: 0,
            grade: None,
            freq: None,
            jlpt: None,
            on_readings: vec![],
            kun_readings: vec![],
            meanings: vec![],
            parts: vec![],
            mnemonic: None,
        },
        (None, None) => return None,
    };
    if let Some(name) = name {
        e.meanings.retain(|m| m != name);
        e.meanings.insert(0, name.clone());
    }
    e.mnemonic = MNEMONICS.get().and_then(|m| m.get(&e.literal).cloned());
    Some(e)
}

impl KanjiDictInner {
    fn entry(&self, codepoint: u32) -> Option<KanjiEntry> {
        let raw = self.entries.get(codepoint)?;
        if self.version == 1 {
            from_bytes::<KanjiEntryV1>(raw).ok().map(KanjiEntry::from)
        } else {
            from_bytes::<KanjiRecord>(raw).ok().map(KanjiEntry::from)
        }
    }
}

fn parse_binary(bytes: &[u8]) -> anyhow::Result<KanjiDictInner> {
    if bytes.len() < 9 {
        bail!("kanjidic binary too short");
    }
    if bytes.get(0..4) != Some(b"KDIC".as_slice()) {
        bail!("invalid magic bytes");
    }
    let version = bytes.get(4).copied().unwrap_or(0);
    if !matches!(version, 1..=5) {
        bail!("unsupported version {version}");
    }

    let mut pos = 5usize;
    let entries = Section::read(bytes, &mut pos)?;

    let parts = if version >= 3 {
        let len = read_u32(bytes, pos)? as usize;
        pos += 4;
        let parts = bytes
            .get(pos..pos + len)
            .context("parts index truncated")?
            .to_vec();
        pos += len;
        parts
    } else {
        vec![]
    };
    // Version 3's index has part names, which postcard would misread as v4.
    let parts = if version >= 4 { parts } else { vec![] };
    let strokes = if version >= 5 {
        Section::read(bytes, &mut pos)?
    } else {
        Section::default()
    };

    Ok(KanjiDictInner {
        version,
        entries,
        parts,
        strokes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::{build_binary, build_raw, entry};
    use postcard::to_allocvec;

    #[test]
    fn parse_binary_roundtrip() {
        let e1 = entry('漢', 13, &["カン"], &[], &["Sino-", "China"]);
        let e2 = entry('字', 6, &["ジ"], &["あざ"], &["character", "letter"]);
        let bin = build_binary(&[e1.clone(), e2.clone()]);

        let inner = parse_binary(&bin).expect("parse");
        assert_eq!(inner.entries.index.len(), 2);
        // Sorted ascending by codepoint already (字 = 0x5B57 < 漢 = 0x6F22).
        assert_eq!(inner.entries.index[0].0, '字' as u32);
        assert_eq!(inner.entries.index[1].0, '漢' as u32);
    }

    #[test]
    fn version_5_carries_strokes() {
        let ni: Vec<Stroke> = vec![vec![[58, 60], [158, 58]], vec![[26, 162], [190, 160]]];
        let mut ni_entry = entry('二', 2, &["ニ"], &[], &["two"]);
        ni_entry.parts = crate::test_utils::parts(&['一', '一']);
        let bin = crate::test_utils::build_with_strokes(&[ni_entry], &[('二', ni.clone())]);
        let dict = parse_binary(&bin).expect("parse");
        assert!(
            !dict.parts.is_empty(),
            "the strokes come after a parts index"
        );
        assert_eq!(dict.entry('二' as u32).unwrap().meanings, ["two"]);
        let raw = dict.strokes.get('二' as u32).expect("strokes");
        assert_eq!(from_bytes::<Vec<Stroke>>(raw).unwrap(), ni);
        assert!(dict.strokes.get('三' as u32).is_none());
    }

    #[test]
    fn before_version_5_there_are_no_strokes() {
        let bin = build_binary(&[entry('二', 2, &["ニ"], &[], &["two"])]);
        assert!(parse_binary(&bin)
            .unwrap()
            .strokes
            .get('二' as u32)
            .is_none());
    }

    #[test]
    fn version_1_entries_load_without_parts() {
        let v1 = KanjiEntryV1 {
            literal: '字',
            stroke_count: 6,
            grade: Some(1),
            freq: None,
            jlpt: None,
            on_readings: vec!["ジ".into()],
            kun_readings: vec![],
            meanings: vec!["character".into()],
        };
        let bin = build_raw(1, vec![('字', to_allocvec(&v1).unwrap())]);
        let dict = parse_binary(&bin).expect("parse");
        let e = dict.entry('字' as u32).expect("v1 entry decodes");
        assert_eq!(e.meanings, vec!["character".to_string()]);
        assert!(e.parts.is_empty());
    }

    #[test]
    fn version_2_entries_keep_their_parts() {
        let mut e = entry('語', 14, &["ゴ"], &[], &["word"]);
        e.parts = vec![kanjidic_types::KanjiPart {
            element: '言',
            original: None,
            radical: true,
            phonetic: false,
        }];
        let dict = parse_binary(&build_binary(std::slice::from_ref(&e))).expect("parse");
        assert_eq!(dict.entry('語' as u32), Some(e));
    }

    #[test]
    fn version_4_reads_the_stored_parts_index() {
        let rec = parts::build_index(&[entry('口', 3, &[], &[], &["mouth"])]);
        let mut bin = build_raw(
            4,
            vec![(
                '口',
                to_allocvec(&KanjiRecord::from(&entry('口', 3, &[], &[], &["mouth"]))).unwrap(),
            )],
        );
        let stored = to_allocvec(&rec).unwrap();
        bin.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        bin.extend_from_slice(&stored);
        let dict = parse_binary(&bin).expect("parse");
        assert_eq!(from_bytes::<PartIndexRecord>(&dict.parts).unwrap(), rec);
        assert!(dict.entry('口' as u32).is_some());

        // Version 3's index has another shape: it's dropped, to be rebuilt.
        bin[4] = 3;
        assert!(parse_binary(&bin).expect("parse v3").parts.is_empty());
        bin[4] = 4;

        // A file cut short in its index section is refused.
        let err = parse_binary(&bin[..bin.len() - 2])
            .err()
            .expect("truncated");
        assert!(err.to_string().contains("truncated"), "got: {err}");
    }

    #[test]
    fn mnemonics_parse_skips_comments_blanks_and_bad_lines() {
        let m = parse_tsv(
            "# header\n\n惑\tA heart torn between this or that.\n論 no tab here\n漢字\ttwo chars\n字\t  \n語\t Words, spoken. \n",
        );
        assert_eq!(m.len(), 2);
        assert_eq!(m[&'惑'], "A heart torn between this or that.");
        assert_eq!(m[&'語'], "Words, spoken.");
    }

    #[test]
    fn parse_binary_rejects_short_input() {
        let err = parse_binary(&[0u8; 4])
            .err()
            .expect("expected parse error")
            .to_string();
        assert!(err.contains("too short"), "got: {err}");
    }

    #[test]
    fn parse_binary_rejects_bad_magic() {
        let mut bin = build_binary(&[entry('a', 1, &[], &[], &[])]);
        bin[0] = b'X';
        let err = parse_binary(&bin)
            .err()
            .expect("expected parse error")
            .to_string();
        assert!(err.contains("magic"), "got: {err}");
    }

    #[test]
    fn parse_binary_rejects_bad_version() {
        let mut bin = build_binary(&[entry('a', 1, &[], &[], &[])]);
        bin[4] = 99;
        let err = parse_binary(&bin)
            .err()
            .expect("expected parse error")
            .to_string();
        assert!(err.contains("unsupported version"), "got: {err}");
    }

    #[test]
    fn parse_binary_rejects_truncated_data() {
        let bin = build_binary(&[entry('字', 6, &["ジ"], &[], &["character"])]);
        // Cut off the last few bytes of the data blob.
        let truncated = &bin[..bin.len() - 4];
        let err = parse_binary(truncated)
            .err()
            .expect("expected parse error")
            .to_string();
        assert!(err.contains("truncated"), "got: {err}");
    }

    /// End-to-end: init once and exercise the public lookup fns against the
    /// process-global cell. Other tests in this file work on `parse_binary`
    /// directly so they don't fight over the OnceCell.
    #[test]
    fn init_and_lookup() {
        let entries = [
            entry('漢', 13, &["カン"], &[], &["Sino-"]),
            entry('字', 6, &["ジ"], &[], &["character"]),
        ];
        let bin = build_binary(&entries);
        init_from_bytes(&bin).expect("init");
        assert!(is_loaded());

        // No mnemonic file loaded yet: lookups still work.
        assert_eq!(lookup_one('字').expect("字 present").mnemonic, None);
        init_mnemonics("漢\tHan people, written.\n").expect("mnemonics");

        let kan = lookup_one('漢').expect("漢 present");
        assert_eq!(kan.literal, '漢');
        assert_eq!(kan.mnemonic.as_deref(), Some("Han people, written."));
        assert_eq!(lookup_one('字').expect("字 present").mnemonic, None);

        // Part names: listed first, and an entry appears for a part
        // KANJIDIC doesn't have.
        init_part_names("字\tletter\n⺍\tsparkle\n").expect("part names");
        assert_eq!(
            lookup_one('字').expect("字 present").meanings,
            vec!["letter".to_string(), "character".to_string()]
        );
        let sparkle = lookup_one('⺍').expect("named part gets an entry");
        assert_eq!(sparkle.meanings, vec!["sparkle".to_string()]);
        assert_eq!(
            lookup_many("⺍字")
                .iter()
                .map(|e| e.literal)
                .collect::<Vec<_>>(),
            vec!['⺍', '字']
        );
        assert_eq!(kan.stroke_count, 13);
        assert_eq!(kan.on_readings, vec!["カン".to_string()]);

        // A version 2 binary has no stored parts index: it's built from the
        // entries on first use.
        let found = kanji_with_parts(&['字'], 10);
        assert_eq!(
            found.kanji.iter().map(|e| e.literal).collect::<Vec<_>>(),
            vec!['字']
        );
        assert!(parts().is_empty(), "no kanji here has parts");

        // ASCII char is not kanji → not present, returns None.
        assert!(lookup_one('a').is_none());

        // Mix kanji + kana + ascii; only kanji entries that exist come back.
        let many = lookup_many("漢a字ぁ");
        let chars: Vec<char> = many.iter().map(|e| e.literal).collect();
        assert_eq!(chars, vec!['漢', '字']);
    }
}
