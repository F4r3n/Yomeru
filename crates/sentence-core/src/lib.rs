//! A sentence's breakdown: its words, read by jmdict-core's lattice
//! ([`jmdict_core::segment`]), and the grammar points of `grammar.toml`
//! they make up.
//!
//! Grammar is matched on the words, not on the raw text, so a pattern
//! can't start or end in the middle of a word (ら in 彼ら isn't たち's ら).
//! Three kinds of points are found:
//!
//! - **Text** patterns (てもいい, がある, なければならない), as written or
//!   conjugated. A match starts and ends where words do, or inside a
//!   word's conjugated ending: the て of 食べても.
//! - Patterns with **slots**, `〜` in `grammar.toml` (しか〜ない,
//!   たとえ〜ても): each piece on word edges, in order, with one to
//!   [`MAX_SLOT_WORDS`] words between, within a sentence.
//! - **Conjugations** (passive, causative): read from the words'
//!   deinflection, for the points whose answer check names a form.

mod check;
mod clause;
mod entry;
mod head;
mod matchers;
mod phrases;
mod rules;
mod text;

pub use clause::{Clause, Tie};
use deinflect::{Reason, Reasons};
use entry::*;
use grammar_core::{After, AnswerCheck, GrammarDict, GrammarEntry, Inflection};
use head::*;
use jmdict_core::segment::{self, Class, Word};
use matchers::Slot;
use phrases::split_phrases;
use rules::*;
use std::cell::Cell;
use std::sync::Arc;
use text::*;

/// The longest text pattern tried, in chars.
const MAX_PATTERN_CHARS: usize = 24;

/// The most words a slot holds.
pub const MAX_SLOT_WORDS: usize = 6;

/// The points the breakdown often misreads, kept in grammar-core so the
/// web app, which gets its breakdown from the server, can mark them too.
pub use grammar_core::{PointId, UNSURE, unsure};

/// How a grammar point was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    Text,
    Slots,
    Conjugation,
}

/// One grammar point found in a sentence.
#[derive(Debug, Clone)]
pub struct GrammarMatch {
    /// Position and length in chars, from the first piece to the last.
    pub start: usize,
    pub len: usize,
    /// The points spelled this way (homographs share a match).
    pub entries: Vec<Arc<GrammarEntry>>,
    /// The pattern's own text as `(start, len)` pieces: ければ and ほど of
    /// 早ければ早いほど. One piece, the whole match, but for slots.
    pub pieces: Vec<(usize, usize)>,
    pub kind: MatchKind,
}

impl GrammarMatch {
    /// A match of one piece.
    pub(crate) fn new(
        start: usize,
        len: usize,
        entries: Vec<Arc<GrammarEntry>>,
        kind: MatchKind,
    ) -> Self {
        Self {
            start,
            len,
            entries,
            pieces: vec![(start, len)],
            kind,
        }
    }

    /// Where the match ends, in chars.
    pub fn end(&self) -> usize {
        self.start + self.len
    }

    /// Whether the match spells point `id`.
    pub fn has(&self, id: PointId) -> bool {
        self.entries.iter().any(|e| e.id == id)
    }

    /// Whether point `id` is the only one the match spells.
    pub(crate) fn is_only(&self, id: PointId) -> bool {
        matches!(self.entries.as_slice(), [e] if e.id == id)
    }

    /// Reads the match as point `id` alone, if `dict` has it; whether it
    /// does.
    pub(crate) fn read_as(&mut self, dict: &GrammarDict, id: PointId) -> bool {
        let Some(e) = dict.by_id(id) else {
            return false;
        };
        self.entries = vec![e];
        true
    }

    /// Moves the match to `len` chars from `start`, in one piece.
    pub(crate) fn move_to(&mut self, start: usize, len: usize) {
        self.start = start;
        self.len = len;
        self.pieces = vec![(start, len)];
    }

    /// Whether both matches spell one of the same points.
    pub fn shares_point(&self, other: &GrammarMatch) -> bool {
        self.entries.iter().any(|e| other.has(e.id))
    }
}

/// The names ([`Reason::name`]) of `reasons`, in the order of
/// [`Reason::ALL`]: what a client shows of how a word is conjugated.
pub fn reason_names(reasons: Reasons) -> Vec<&'static str> {
    reasons.iter().map(Reason::name).collect()
}

/// A sentence read into words and grammar.
pub struct Breakdown {
    /// A phrase JMdict lists whole (と言った, 雨が降る) shows as its
    /// words: と|言った.
    pub words: Vec<Word>,
    /// Ordered by start, longer first.
    pub grammar: Vec<GrammarMatch>,
    /// The phrases split in `words`, as the expressions read: their
    /// entries, a learner's to open.
    pub phrases: Vec<Word>,
}

impl Breakdown {
    /// The clauses of `sentence`, which this is the breakdown of.
    pub fn clauses(&self, sentence: &str) -> Vec<Clause> {
        clause::clauses(&Text::new(sentence, &self.words))
    }
}

/// The grammar dictionary with what the matching needs indexed: its slot
/// patterns and its conjugation points. Build once, analyze many.
pub struct Analyzer<'a> {
    dict: &'a GrammarDict,
    /// Each key with a `〜`: its pieces and the entries it spells.
    slots: Vec<Slot>,
    inflections: Vec<(Inflection, Arc<GrammarEntry>)>,
    /// The points read off a word's form (`reads`): the く adverb, the さ
    /// noun.
    reads: Vec<(Reasons, Arc<GrammarEntry>)>,
}

impl<'a> Analyzer<'a> {
    pub fn new(dict: &'a GrammarDict) -> Self {
        // Each slot pattern, with the points it is a key of.
        let mut slots: Vec<(String, Vec<Arc<GrammarEntry>>)> = Vec::new();
        let mut inflections = Vec::new();
        let mut reads = Vec::new();
        for e in dict.entries() {
            let r = e.read_reasons();
            if !r.is_empty() {
                reads.push((r, e.clone()));
            }
            if let AnswerCheck::Inflection { forms } = &e.check {
                inflections.extend(forms.iter().map(|&f| (f, e.clone())));
            }
            for key in e.keys() {
                // お〜 / ご〜 take a verb stem or a noun, which the
                // dictionary's own honorific match checks.
                if !key.contains('〜') || key.starts_with("お〜") || key.starts_with("ご〜") {
                    continue;
                }
                match slots.iter_mut().find(|(k, _)| k == key) {
                    Some((_, entries)) => {
                        if !entries.iter().any(|x| x.id == e.id) {
                            entries.push(e.clone());
                        }
                    }
                    None => slots.push((key.to_owned(), vec![e.clone()])),
                }
            }
        }
        Self {
            dict,
            slots: slots
                .into_iter()
                .map(|(key, entries)| {
                    let pieces = key
                        .split('〜')
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned)
                        .collect();
                    Slot::new(pieces, entries)
                })
                .collect(),
            inflections,
            reads,
        }
    }

    /// The words of `sentence` and the grammar they make up.
    pub fn analyze(&self, sentence: &str) -> Breakdown {
        let (learned, hand) = segment::segment_and_hand(sentence);
        self.analyze_segmented(sentence, learned, &hand)
    }

    /// [`Self::analyze`] past the segmentation, given its two readings
    /// ([`segment::segment_and_hand`]): for timing the grammar alone.
    #[doc(hidden)]
    pub fn analyze_segmented(
        &self,
        sentence: &str,
        learned: Vec<Word>,
        hand: &[Word],
    ) -> Breakdown {
        self.read(sentence, learned, hand, true)
    }

    /// [`Self::analyze_segmented`]; splitting expressions too if
    /// `expressions` ([`split_phrases`]).
    fn read(
        &self,
        sentence: &str,
        learned: Vec<Word>,
        hand: &[Word],
        expressions: bool,
    ) -> Breakdown {
        let chars: Vec<char> = sentence.chars().collect();
        // The grammar is read on the words a learner sees: a phrase JMdict
        // lists whole (家を出る) split, so its particle is a point too.
        let (words, phrases) = split_phrases(expressions.then_some(self), &chars, learned, hand);
        let text = Text::new(sentence, &words);
        let mut grammar = self.text_matches(&text);
        let hidden = self.merge_conjugations(&text, &mut grammar);
        self.merge_reads(&text, &mut grammar);
        self.apply_rules(&text, &mut grammar);
        matchers::restore_plain(&text, hidden, &mut grammar);
        grammar.sort_by_key(|m| (m.start, std::cmp::Reverse(m.len)));
        let mut words = words;
        copula_na(&chars, &mut words);
        Breakdown {
            words,
            grammar,
            phrases,
        }
    }
}

/// The な that links a word to what it describes (急な資料) is the copula's:
/// its entry is だ. JMdict's な is only the one that ends a clause, "don't".
/// The rules read な as a particle, so this comes after them.
fn copula_na(chars: &[char], words: &mut [Word]) {
    /// だ "be, is".
    const DA: u32 = 2_089_020;
    for i in 1..words.len() {
        let (Some(prev), Some(w)) = (words.get(i - 1), words.get(i)) else {
            continue;
        };
        let links = w.len == 1
            && chars.get(w.start) == Some(&'な')
            && w.class == Class::Particle
            && prev.start + prev.len == w.start
            && matches!(prev.class, Class::NaAdjective | Class::Noun)
            && words
                .get(i + 1)
                .is_some_and(|n| n.start == w.start + 1 && n.class != Class::Particle);
        if let Some(w) = words.get_mut(i).filter(|_| links)
            && let Some(da) = jmdict_core::lookup_by_sequence(DA)
        {
            w.entry = Some(da);
            "だ".clone_into(&mut w.base);
            w.class = Class::Auxiliary;
        }
    }
}

#[cfg(test)]
mod tests;
