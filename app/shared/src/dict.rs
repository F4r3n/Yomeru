//! Free-function shims that delegate to the [`crate::platform::DictClient`]
//! in Dioxus context, plus the entry helpers from `yomeru_core::dict`. The
//! HTTP implementation lives in `yomeru_core::platform`; the extension
//! provides its own implementation that messages the background script.
//!
//! All call sites in `routes/*` reach these from inside a `#[component]`
//! body via `spawn(...)`, where Dioxus' runtime scope is in-scope and
//! `consume_context` resolves correctly.

use std::collections::HashMap;

use dioxus::prelude::consume_context;
use examples_types::ExampleEntry;
use jmdict_types::WordEntry;
use kanjidic_types::{KanjiEntry, PartInfo, PartSearch, Stroke};
use yomeru_core::grammar::blank::BlankVerdict;
use yomeru_core::grammar::judge::Judge;
use yomeru_core::grammar::{Example, GrammarEntry, GrammarSummary, Jlpt, Verdict};

pub use yomeru_core::dict::*;

use crate::platform::{Platform, SentenceBreakdown, SentenceWord};

/// Exact lookup of a single headword/reading.
pub async fn lookup(word: &str) -> Result<Vec<WordEntry>, String> {
    consume_context::<Platform>().dict.lookup(word).await
}

/// Batched exact lookup. One round-trip per call regardless of words.len().
pub async fn lookup_many(words: &[String]) -> Result<Vec<Vec<WordEntry>>, String> {
    consume_context::<Platform>().dict.lookup_many(words).await
}

/// Look up entries by JMdict ent_seq. Returns one slot per requested
/// sequence, with `None` for sequences not found in the dictionary
/// (e.g. cards added before a JMdict update that retired the entry).
pub async fn lookup_by_sequence(sequences: &[u32]) -> Result<Vec<Option<WordEntry>>, String> {
    consume_context::<Platform>()
        .dict
        .lookup_by_sequence(sequences)
        .await
}

/// [`WordLabel`]s of `sequences` by sequence, through the label cache (see
/// [`yomeru_core::labels`]); one the dictionary lacks is left out.
pub async fn word_labels(sequences: &[u32]) -> Result<HashMap<u32, WordLabel>, String> {
    yomeru_core::labels::word_labels(&consume_context::<Platform>(), sequences).await
}

pub async fn lookup_prefix(text: &str, max: u8) -> Result<Vec<WordEntry>, String> {
    consume_context::<Platform>()
        .dict
        .lookup_prefix(text, max)
        .await
}

pub async fn kanji_for(word: &str) -> Result<Vec<KanjiEntry>, String> {
    consume_context::<Platform>().dict.kanji_for(word).await
}

/// The strokes of `kanji` in writing order; `None` when KanjiVG has none.
pub async fn kanji_strokes(kanji: char) -> Result<Option<Vec<Stroke>>, String> {
    consume_context::<Platform>()
        .dict
        .kanji_strokes(kanji)
        .await
}

/// Every part the kanji finder offers.
pub async fn kanji_parts() -> Result<Vec<PartInfo>, String> {
    consume_context::<Platform>().dict.kanji_parts().await
}

/// The kanji holding every char of `parts`, at most `max` of them.
pub async fn kanji_with_parts(parts: &str, max: u8) -> Result<PartSearch, String> {
    consume_context::<Platform>()
        .dict
        .kanji_with_parts(parts, max)
        .await
}

pub async fn examples_for(word: &str, max: u8) -> Result<Vec<ExampleEntry>, String> {
    consume_context::<Platform>()
        .dict
        .examples_for(word, max)
        .await
}

/// The grammar points a search box shows for `text`, at most `max`.
pub async fn grammar_search(text: &str, max: u8) -> Result<Vec<GrammarEntry>, String> {
    consume_context::<Platform>()
        .dict
        .grammar_search(text, max)
        .await
}

/// The points of `level` in study order, for the Grammar page.
pub async fn grammar_level(level: Jlpt) -> Result<Vec<GrammarSummary>, String> {
    consume_context::<Platform>()
        .dict
        .grammar_level(level)
        .await
}

/// The points grammar cards with these `sequence`s review, aligned with
/// `sequences`; `None` for a point that left the dictionary.
pub async fn grammar_by_seq(sequences: &[u32]) -> Result<Vec<Option<GrammarEntry>>, String> {
    if sequences.is_empty() {
        return Ok(vec![]);
    }
    consume_context::<Platform>()
        .dict
        .grammar_by_seq(sequences)
        .await
}

/// The words of `sentence`, for a production card's vocabulary hint.
pub async fn sentence_words(sentence: &str) -> Result<Vec<SentenceWord>, String> {
    consume_context::<Platform>()
        .dict
        .sentence_words(sentence)
        .await
}

/// `sentence` read into its words and their grammar (the Sentence tab).
pub async fn sentence_breakdown(sentence: &str) -> Result<SentenceBreakdown, String> {
    consume_context::<Platform>()
        .dict
        .sentence_breakdown(sentence)
        .await
}

/// Whether a typed production `answer` uses the point `id`.
pub async fn grammar_check(id: &str, answer: &str) -> Result<Verdict, String> {
    consume_context::<Platform>()
        .dict
        .grammar_check(id, answer)
        .await
}

/// Checks a training answer typed in the blank of `example`
/// (`yomeru_core::grammar::judge`).
pub async fn judge(
    point: &GrammarEntry,
    example: &Example,
    answer: &str,
) -> (String, BlankVerdict) {
    let dict = &*consume_context::<Platform>().dict;
    Judge {
        dict,
        point,
        example,
    }
    .blank(answer)
    .await
}

/// [`judge`] for the whole sentence of `example`.
pub async fn judge_whole(point: &GrammarEntry, example: &Example, answer: &str) -> BlankVerdict {
    let dict = &*consume_context::<Platform>().dict;
    Judge {
        dict,
        point,
        example,
    }
    .sentence(answer)
    .await
}
