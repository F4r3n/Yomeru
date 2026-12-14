//! Thin `#[wasm_bindgen]` shim over `jmdict-core`. All real logic lives in
//! `jmdict-core`; this crate exists only to expose it to JavaScript.

use jmdict_types::ArchivedWordEntry;
use serde::Serialize;
use std::collections::HashSet;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn init_jmdict_wasm() {
    console_error_panic_hook::set_once();
    wasm_logger::init(wasm_logger::Config::default());
}

#[derive(Serialize)]
struct LookupAtResult {
    // Zero-copy refs into the global dict buffer (`'static`); serialized straight
    // to JsValue via the archived `Serialize` impl — no owned `WordEntry`.
    entries: Vec<&'static ArchivedWordEntry>,
    match_len: usize,
}

/// JS-facing dictionary handle. Dictionary state is held in a process-global
/// in `jmdict-core`; the handle itself only carries the known-word set that
/// `find_in_text` matches against, so it is built once per change to the
/// user's cards instead of once per scanned text node.
#[derive(Serialize)]
struct SentenceWord {
    start: usize,
    len: usize,
    entry: &'static ArchivedWordEntry,
}

#[wasm_bindgen]
pub struct Dictionary {
    known: HashSet<u32>,
}

#[wasm_bindgen]
impl Dictionary {
    #[wasm_bindgen(constructor)]
    pub fn new(dict_bytes: &[u8]) -> Result<Dictionary, JsError> {
        jmdict_core::init(dict_bytes)
            .map_err(|e| JsError::new(&format!("Failed to load dictionary: {e}")))?;
        Ok(Dictionary {
            known: HashSet::new(),
        })
    }

    /// Exact lookup by headword or reading.
    pub fn lookup(&self, text: &str) -> Result<JsValue, JsError> {
        let entries = jmdict_core::lookup(text);
        serde_wasm_bindgen::to_value(&entries).map_err(|e| JsError::new(&e.to_string()))
    }

    /// Hover lookup: tries the full text, then progressively shorter prefixes,
    /// returning the longest dictionary match found. Returns `null` if no match.
    /// Otherwise returns `{ entries: WordEntry[], match_len: number }` where
    /// `match_len` is the number of Unicode chars in the matched surface text.
    pub fn lookup_at(&self, text: &str) -> Result<JsValue, JsError> {
        if let Some((entries, match_len)) = jmdict_core::lookup_longest_match(text, 20) {
            let result = LookupAtResult { entries, match_len };
            serde_wasm_bindgen::to_value(&result).map_err(|e| JsError::new(&e.to_string()))
        } else {
            Ok(JsValue::null())
        }
    }

    /// Replace the set of JMdict sequence numbers `find_in_text` underlines.
    /// Call again whenever the user's cards gain or lose an entry.
    pub fn set_known(&mut self, sequences: Vec<u32>) {
        self.known = sequences.into_iter().collect();
    }

    /// Scan `text` for all positions matching entries in the known set (see
    /// `set_known`).
    ///
    /// Returns a JS array of `[start, len]` pairs in **UTF-16 code units**, so
    /// they can be handed to `Range.setStart`/`setEnd` directly — DOM offsets
    /// into a text node are UTF-16, and a char index would drift on any text
    /// containing surrogate pairs.
    pub fn find_in_text(&self, text: &str) -> JsValue {
        let results = jmdict_core::find_in_text(text, &self.known);
        serde_wasm_bindgen::to_value(&results)
            .unwrap_or_else(|_| JsValue::from(js_sys::Array::new()))
    }

    /// Resolve JMdict `ent_seq` values to their entries. Takes a JS array of
    /// numbers and returns `Vec<Option<WordEntry>>` aligned by index (`null`
    /// for a sequence no longer in the dictionary). Used by SRS cards, which
    /// key on `sequence` rather than a surface string.
    pub fn lookup_by_sequence(&self, sequences: js_sys::Array) -> Result<JsValue, JsError> {
        let results: Vec<Option<&'static ArchivedWordEntry>> = sequences
            .iter()
            .map(|v| {
                v.as_f64()
                    .and_then(|n| jmdict_core::lookup_by_sequence(n as u32))
            })
            .collect();
        serde_wasm_bindgen::to_value(&results).map_err(|e| JsError::new(&e.to_string()))
    }

    /// [`Self::lookup_by_sequence`] with only what a list row shows
    /// (`jmdict_types::label::WordLabel`), for a whole deck at once.
    pub fn word_labels(&self, sequences: &[u32]) -> Result<JsValue, JsError> {
        let results: Vec<_> = sequences
            .iter()
            .map(|&s| {
                jmdict_core::word_label(s).unwrap_or_else(|e| {
                    log::warn!("word_labels: decoding entry {s}: {e}");
                    None
                })
            })
            .collect();
        serde_wasm_bindgen::to_value(&results).map_err(|e| JsError::new(&e.to_string()))
    }

    /// Prefix search: find entries whose headword starts with `text`.
    pub fn lookup_prefix(&self, text: &str, max_results: u8) -> Result<JsValue, JsError> {
        let entries = jmdict_core::lookup_prefix(text, max_results);
        serde_wasm_bindgen::to_value(&entries).map_err(|e| JsError::new(&e.to_string()))
    }

    /// Whether `base`, a dictionary form, is a verb
    /// (`jmdict_core::vocab::is_verb`). For grammar-wasm's answer check.
    pub fn is_verb(&self, base: &str) -> bool {
        jmdict_core::vocab::is_verb(base)
    }

    /// Chars of the longest word at `char_offset` of `text`, 1 when none
    /// (`jmdict_core::vocab::word_len_at`). For grammar-wasm's answer check.
    pub fn word_len_at(&self, text: &str, char_offset: usize) -> usize {
        jmdict_core::vocab::word_len_at(text, char_offset)
    }

    /// `[{start, len, entry}]`: the words of `sentence`, in chars
    /// (`jmdict_core::vocab::sentence_words`).
    pub fn sentence_words(&self, sentence: &str) -> Result<JsValue, JsError> {
        let words: Vec<SentenceWord> = jmdict_core::vocab::sentence_words(sentence)
            .into_iter()
            .map(|(start, len, entry)| SentenceWord { start, len, entry })
            .collect();
        serde_wasm_bindgen::to_value(&words).map_err(|e| JsError::new(&e.to_string()))
    }

    pub fn is_loaded(&self) -> bool {
        jmdict_core::dictionary::is_loaded()
    }
}

/// Extract the longest Japanese run from `text` starting at `char_offset`.
#[wasm_bindgen]
pub fn extract_japanese_run(text: &str, char_offset: usize) -> String {
    japanese_utils::extract_japanese_run(text, char_offset)
}

/// Returns true if the character (as a JS string of length 1) is Japanese.
#[wasm_bindgen]
pub fn is_japanese_str(s: &str) -> bool {
    s.chars()
        .next()
        .map(japanese_utils::is_japanese)
        .unwrap_or(false)
}
