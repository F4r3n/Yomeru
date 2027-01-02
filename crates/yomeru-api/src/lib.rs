//! The JSON the dictionary endpoints (`/api/*`) take and answer, shared by
//! the server and its clients. The extension's background answers the same
//! shapes to its messages.
//!
//! The responses are generic over the entries they carry: the server
//! serializes the ones in its dictionary's buffer (`&ArchivedWordEntry`,
//! `Arc<GrammarEntry>`) without copying them, and clients read owned ones,
//! the default.
//!
//! The sync types aren't here: the server reads those loosely on purpose, and
//! the fixtures in `testdata/sync/` pin them.

use examples_types::ExampleEntry;
use grammar_core::{GrammarEntry, GrammarSummary, Jlpt, Verdict};
use jmdict_types::WordEntry;
use jmdict_types::label::WordLabel;
use kanjidic_types::{KanjiEntry, PartInfo, Stroke};
use serde::{Deserialize, Serialize};

// ── Words ─────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LookupBody {
    pub words: Vec<String>,
}

/// The entries of each word, aligned with the request.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LookupResponse<E = WordEntry> {
    pub results: Vec<Vec<E>>,
}

/// A search's options.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SearchBody {
    /// The spellings of what was typed (たべる and タベル for "taberu").
    pub texts: Vec<String>,
    /// Words per prefix.
    #[serde(default = "default_prefix_max")]
    pub max: u8,
    #[serde(default = "default_grammar_max")]
    pub grammar_max: u8,
}

/// What a search finds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WordSearch<E = WordEntry, G = GrammarEntry> {
    /// The words spelled as typed, aligned with the texts.
    pub exact: Vec<Vec<E>>,
    /// The words the texts may be conjugated from, whatever their class.
    pub conjugated: Vec<E>,
    /// The words starting with each text, aligned with the texts.
    pub prefix: Vec<Vec<E>>,
    /// The grammar points for the first text: patterns are kana, and seldom
    /// katakana.
    pub grammar: Vec<G>,
}

// By hand: a derived one would ask it of the entries too.
impl<E, G> Default for WordSearch<E, G> {
    fn default() -> Self {
        Self {
            exact: Vec::new(),
            conjugated: Vec::new(),
            prefix: Vec::new(),
            grammar: Vec::new(),
        }
    }
}

/// Entries by number: words, their labels, or grammar points.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LookupBySequenceBody {
    pub sequences: Vec<u32>,
}

/// Aligned with the request; `null` for an entry that isn't in the
/// dictionary.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LookupBySequenceResponse<E = WordEntry> {
    pub results: Vec<Option<E>>,
}

/// Aligned with the request, as [`LookupBySequenceResponse`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WordLabelsResponse {
    pub results: Vec<Option<WordLabel>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LookupPrefixBody {
    pub text: String,
    #[serde(default = "default_prefix_max")]
    pub max: u8,
}

pub fn default_prefix_max() -> u8 {
    30
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LookupPrefixResponse<E = WordEntry> {
    pub results: Vec<E>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DictVersionResponse {
    /// An id of the server's `jmdict.bin`; `null` when none is loaded.
    pub jmdict: Option<String>,
    /// An id of its kanji entries, mnemonics and part names included. An
    /// older server sends none.
    #[serde(default)]
    pub kanji: Option<String>,
    /// An id of its `grammar.bin`. An older server sends none.
    #[serde(default)]
    pub grammar: Option<String>,
}

// ── Kanji ─────────────────────────────────────────────────────────────

/// Asks for the kanji of a word (and, in the extension, for its entries).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WordBody {
    pub word: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KanjiResponse {
    pub entries: Vec<KanjiEntry>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KanjiStrokesBody {
    pub kanji: char,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KanjiStrokesResponse {
    /// `null` for a kanji KanjiVG doesn't draw.
    pub strokes: Option<Vec<Stroke>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KanjiPartsResponse {
    pub parts: Vec<PartInfo>,
}

/// Answered by a [`kanjidic_types::PartSearch`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KanjiByPartsBody {
    /// The selected parts, one char each.
    pub parts: String,
    #[serde(default = "default_by_parts_max")]
    pub max: u8,
}

fn default_by_parts_max() -> u8 {
    100
}

// ── Examples ──────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ExamplesBody {
    pub word: String,
    #[serde(default = "default_examples_max")]
    pub max: u8,
}

fn default_examples_max() -> u8 {
    5
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ExamplesResponse {
    pub entries: Vec<ExampleEntry>,
}

// ── Grammar ───────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrammarBody {
    pub text: String,
    #[serde(default = "default_grammar_max")]
    pub max: u8,
}

pub fn default_grammar_max() -> u8 {
    8
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrammarResponse<G = GrammarEntry> {
    pub entries: Vec<G>,
}

/// Aligned with the request; `null` for a point that left the dictionary.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrammarBySeqResponse<G = GrammarEntry> {
    pub results: Vec<Option<G>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrammarLevelBody {
    pub level: Jlpt,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrammarLevelResponse {
    pub points: Vec<GrammarSummary>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrammarCheckBody {
    /// The point's id.
    pub id: String,
    pub answer: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrammarCheckResponse {
    pub verdict: Verdict,
}

// ── Sentences ─────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SentenceBody {
    pub text: String,
}

/// One word of a sentence: where it is, in chars, and its entry.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SentenceWord<E = WordEntry> {
    pub start: usize,
    pub len: usize,
    /// How the text is conjugated from the entry (`deinflect::Reason`
    /// names: `past`, `polite`), empty for the dictionary form. `None` from
    /// an older server, which doesn't say.
    #[serde(default)]
    pub reasons: Option<Vec<String>>,
    pub entry: E,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SentenceWordsResponse<E = WordEntry> {
    pub words: Vec<SentenceWord<E>>,
}

/// A sentence read into words and grammar.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SentenceBreakdown<E = WordEntry, G = GrammarEntry> {
    pub words: Vec<BreakdownWord<E>>,
    pub grammar: Vec<BreakdownGrammar<G>>,
    /// The expressions JMdict lists whole that `words` shows split
    /// (と言った as と|言った). An older server sends none.
    // `Vec::new` rather than the plain default, which would ask `E: Default`.
    #[serde(default = "Vec::new")]
    pub phrases: Vec<BreakdownWord<E>>,
}

impl<E, G> Default for SentenceBreakdown<E, G> {
    fn default() -> Self {
        Self {
            words: Vec::new(),
            grammar: Vec::new(),
            phrases: Vec::new(),
        }
    }
}

/// One word of a [`SentenceBreakdown`]: where it is, in chars, its
/// dictionary form, how it is conjugated from it (`deinflect::Reason`
/// names: `past`, `te-form`) and its entry, if it has one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BreakdownWord<E = WordEntry> {
    pub start: usize,
    pub len: usize,
    pub base: String,
    pub reasons: Vec<String>,
    pub entry: Option<E>,
}

/// One grammar point of a [`SentenceBreakdown`]: where it is, in chars,
/// its pattern's own text as `(start, len)` pieces (ければ and ほど of
/// 早ければ早いほど), and the points spelled that way.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BreakdownGrammar<G = GrammarEntry> {
    pub start: usize,
    pub len: usize,
    pub pieces: Vec<(usize, usize)>,
    pub entries: Vec<G>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_older_servers_breakdown_is_read_without_phrases() {
        let b: SentenceBreakdown = serde_json::from_str(r#"{"words":[],"grammar":[]}"#).unwrap();
        assert_eq!(b, SentenceBreakdown::default());
    }

    #[test]
    fn an_omitted_max_takes_the_default() {
        let b: SearchBody = serde_json::from_str(r#"{"texts":["たべる"]}"#).unwrap();
        assert_eq!((b.max, b.grammar_max), (30, 8));
        let b: KanjiByPartsBody = serde_json::from_str(r#"{"parts":"口"}"#).unwrap();
        assert_eq!(b.max, 100);
        let b: ExamplesBody = serde_json::from_str(r#"{"word":"口"}"#).unwrap();
        assert_eq!(b.max, 5);
    }
}
