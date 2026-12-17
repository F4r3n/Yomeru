use std::collections::HashSet;

use jmdict_types::{ArchivedFreqKind, ArchivedWordEntry};

use crate::dictionary::{FstWalk, fst_get, fst_prefix_search, get_entry, get_entry_group};

/// Exact lookup by headword or reading.
///
/// Entries are returned as zero-copy references into the global dictionary
/// buffer (`'static`, never mutated after init).
pub fn lookup(text: &str) -> Vec<&'static ArchivedWordEntry> {
    let Some(group_idx) = fst_get(text) else {
        return vec![];
    };
    entries_of(group_idx, text).unwrap_or_default()
}

/// Hover lookup: deinflect `text`, then for each candidate form try
/// longest-match against the dictionary. Returns entries for the first
/// (longest / least-transformed) match found, plus the char count of the
/// surface form that produced the match (used for highlighting).
pub fn lookup_longest_match(
    text: &str,
    max_chars: usize,
) -> Option<(Vec<&'static ArchivedWordEntry>, usize)> {
    lookup_longest_match_with(text, max_chars, &mut Scratch::default())
}

/// Reusable buffers for [`lookup_longest_match_with`].
///
/// Their contents are rebuilt on every call, so a caller that scans a whole
/// document — one call per character position — would otherwise pay their
/// allocations at every character. Hoisting them into a scratch struct lets
/// that caller keep the capacity across positions.
#[derive(Default)]
struct Scratch {
    boundaries: Vec<usize>,
    deinflector: deinflect::Deinflector,
    walk: FstWalk,
}

/// Body of [`lookup_longest_match`], with the scratch buffers passed in.
/// Contents are reset on entry; only the allocations are reused.
fn lookup_longest_match_with(
    text: &str,
    max_chars: usize,
    scratch: &mut Scratch,
) -> Option<(Vec<&'static ArchivedWordEntry>, usize)> {
    let Scratch {
        boundaries,
        deinflector,
        walk,
    } = scratch;
    boundaries.clear();

    // boundaries[k] is the byte offset just past the k-char prefix, so an
    // entry's *index* is that prefix's char count — which is why no separate
    // byte→char lookup is needed here.
    boundaries.extend(
        text.char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(text.len()))
            .take(max_chars + 1),
    );
    // One walk of the FST along the window serves every form tried below:
    // they all start like the text, and most part from it within a few
    // bytes or are dismissed for sharing more than any key does.
    let window = &text[..boundaries.last().copied().unwrap_or(0)];
    walk.walk(window);

    for (char_count, &end_byte) in boundaries.iter().enumerate().rev() {
        if end_byte == 0 {
            continue;
        }
        let surface = &text[..end_byte];

        // The deinflector lists the surface itself first. A form can come up
        // again from a shorter prefix; looking it up twice costs less than
        // remembering every miss in a set.
        // With no rule for its ending, the surface is the only form; past
        // the walk's reach it can't be a word either. Most long prefixes
        // end here, before paying for a deinflection.
        if !walk.reaches(end_byte) && !deinflect::can_deinflect(surface) {
            continue;
        }
        for form in deinflector.run(surface) {
            if let Some(entries) = walk.get(window, form).and_then(|g| entries_of(g, form)) {
                return Some((entries, char_count));
            }
        }
    }

    None
}

/// The entries of `key`'s lookup group, commonest first, or `None` when it has none.
fn entries_of(group_idx: u64, key: &str) -> Option<Vec<&'static ArchivedWordEntry>> {
    let indices = get_entry_group(group_idx)?;
    let mut entries: Vec<&'static ArchivedWordEntry> =
        indices.iter().filter_map(|&i| get_entry(i)).collect();
    // Stable: ties keep JMdict order.
    entries.sort_by_key(|e| commonness(e, key));
    (!entries.is_empty()).then_some(entries)
}

/// Sort key for how common `key` is as a spelling of `e`: lower is commoner.
/// Groups are in ent_seq order, which put 宵 before 良い for よい. Equally
/// common, the entry `key` is an earlier spelling of goes first
/// ([`spelling_place`]).
fn commonness(e: &ArchivedWordEntry, key: &str) -> (u8, u8, usize) {
    let kanji = e.kanji_forms.iter().filter(|k| k.text.as_str() == key);
    let readings = e.reading_forms.iter().filter(|r| r.text.as_str() == key);
    let tags = kanji
        .flat_map(|k| k.priorities.iter())
        .chain(readings.flat_map(|r| r.priorities.iter()));
    let (mut tier, mut nf) = (2, u8::MAX);
    for f in tags {
        if matches!(f.kind, ArchivedFreqKind::Nf) {
            nf = nf.min(f.value);
        } else {
            tier = tier.min(if f.value == 1 { 0 } else { 1 });
        }
    }
    (tier, nf, spelling_place(e, key))
}

/// Where `key` comes among `e`'s spellings of its kind, when JMdict tags it
/// as common: 0 for its headword (本 of ほん), 1 for its second (本 of もと,
/// after 元). An untagged spelling says nothing of how common it is (香 is
/// the headword of the shogi piece きょう, not of かおり): it ranks last, as
/// does a kana one, which the lattice's costs tell apart (and whose groups,
/// は, い, are long to scan).
pub(crate) fn spelling_place(e: &ArchivedWordEntry, key: &str) -> usize {
    if !key.chars().any(japanese_utils::is_kanji) {
        return usize::MAX;
    }
    let kanji = e
        .kanji_forms
        .iter()
        .enumerate()
        .find(|(_, k)| k.text.as_str() == key)
        .map(|(i, k)| (i, !k.priorities.is_empty()));
    let reading = || {
        e.reading_forms
            .iter()
            .enumerate()
            .find(|(_, r)| r.text.as_str() == key)
            .map(|(i, r)| (i, !r.priorities.is_empty()))
    };
    match kanji.or_else(reading) {
        Some((i, true)) => i,
        _ => usize::MAX,
    }
}

/// Prefix search: find entries whose headword *starts with* `text`.
/// Useful for autocomplete / options search UI.
pub fn lookup_prefix(text: &str, max_results: u8) -> Vec<&'static ArchivedWordEntry> {
    let max = max_results as usize;
    let mut seen = std::collections::BTreeSet::new();
    let mut entries: Vec<&'static ArchivedWordEntry> = Vec::new();

    // Exact match first, then FST prefix hits.
    for e in lookup(text) {
        if seen.insert(e.sequence.to_native()) {
            entries.push(e);
        }
    }

    if entries.len() < max {
        for (_key, group_idx) in fst_prefix_search(text) {
            if entries.len() >= max {
                break;
            }
            for &i in get_entry_group(group_idx).unwrap_or_default() {
                if entries.len() >= max {
                    break;
                }
                if let Some(e) = get_entry(i)
                    && seen.insert(e.sequence.to_native())
                {
                    entries.push(e);
                }
            }
        }
    }

    entries
}

/// Longest surface form (in chars) considered when scanning running text.
const MAX_SCAN_CHARS: usize = 20;

/// Scan `text` for all positions matching entries in `known` (a set of JMdict
/// `ent_seq` values — what SRS cards are keyed on).
///
/// Matching is by entry, not by surface string. A lookup group holds every
/// entry sharing a key, so string matching underlines unrelated words: か's
/// group contains a 日 entry, so a saved 日 lit up every question particle.
///
/// Returns `[start, len]` pairs measured in **UTF-16 code units**, not chars or
/// bytes. The sole consumer feeds these straight to `Range.setStart`/`setEnd`,
/// and DOM offsets into a text node are UTF-16 — so a char index silently
/// misaligns every highlight after the first astral-plane character on the page
/// (emoji, or rare kanji like 𠮟 U+20B9F, which occupy two code units each).
///
/// Non-Japanese chars are skipped; matched segments are advanced past to avoid
/// double-counting.
pub fn find_in_text(text: &str, known: &HashSet<u32>) -> Vec<[usize; 2]> {
    if known.is_empty() {
        return Vec::new();
    }

    let mut results: Vec<[usize; 2]> = Vec::new();
    let mut chars = text.char_indices().peekable();
    let mut utf16_off = 0usize;
    // One set of buffers for the whole document rather than per position.
    let mut scratch = Scratch::default();

    while let Some((byte_off, ch)) = chars.peek().copied() {
        if !japanese_utils::is_japanese(ch) {
            utf16_off += ch.len_utf16();
            chars.next();
            continue;
        }

        // Only scan as far as the Japanese run actually extends. Headwords are
        // wholly Japanese, so prefixes reaching past the run can never match —
        // and each one costs a full deinflection pass. On mixed text this is
        // the difference between MAX_SCAN_CHARS attempts per position and the
        // handful the run can support.
        let run_chars = text[byte_off..]
            .chars()
            .take(MAX_SCAN_CHARS)
            .take_while(|c| japanese_utils::is_japanese(*c))
            .count();

        match lookup_longest_match_with(&text[byte_off..], run_chars, &mut scratch) {
            Some((entries, match_len)) => {
                // Walk the matched chars, summing their UTF-16 width as we go.
                // The whole match is consumed even when it isn't a known word,
                // mirroring hover's greedy segmentation: otherwise a known word
                // embedded in a longer one (本 in 日本) gets underlined.
                let mut width = 0usize;
                for _ in 0..match_len {
                    match chars.next() {
                        Some((_, c)) => width += c.len_utf16(),
                        None => break,
                    }
                }
                let is_known = entries
                    .iter()
                    .any(|e| known.contains(&e.sequence.to_native()));
                if is_known {
                    results.push([utf16_off, width]);
                }
                utf16_off += width;
            }
            None => {
                utf16_off += ch.len_utf16();
                chars.next();
            }
        }
    }

    results
}
