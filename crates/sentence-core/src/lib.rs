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
mod entry;
mod head;
mod matchers;
mod rules;
mod text;

use deinflect::{Reason, Reasons};
use entry::*;
use grammar_core::{After, AnswerCheck, GrammarDict, GrammarEntry, Inflection};
use head::*;
use jmdict_core::segment::{self, Class, Word};
use matchers::Slot;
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

    /// Whether both matches spell one of the same points.
    pub fn shares_point(&self, other: &GrammarMatch) -> bool {
        self.entries.iter().any(|e| other.has(e.id))
    }
}

/// The points shown inside a longer point that ends with them (see
/// `text_matches`): ます, ている, ていた, ていく, てくる, たい, ば, たら, なさい
/// and the particles の, に, は, か.
const NESTED_SHOWN: &[PointId] = &[
    PointId::Masu,
    PointId::Nasai,
    PointId::TeIru,
    PointId::TeIta,
    PointId::TeIku,
    PointId::TeKuru,
    PointId::Tai,
    PointId::Ba,
    PointId::Tara,
    PointId::NoParticle,
    PointId::NiParticle,
    PointId::WaParticle,
    PointId::KaParticle,
    PointId::QuestionKa,
];

/// The most chars after a phrase read along when splitting it.
const MAX_PHRASE_CONTEXT: usize = 12;

/// The text of `w` in `chars`.
pub(crate) fn surface(chars: &[char], w: &Word) -> String {
    chars
        .get(w.start..w.start + w.len)
        .unwrap_or_default()
        .iter()
        .collect()
}

/// `words` with each phrase ([`Word::phrase`]) replaced by its words, and
/// the phrases split. `hand` is the sentence as the hand costs read it
/// ([`segment::segment_with`]): a word [`segment`] keeps whole that is
/// itself several words (のせいで, やってみる) shows the hand words in it.
/// With `expressions`, an expression both read whole shows its words too
/// where grammar crosses them ([`Analyzer::expression_words`]).
fn split_phrases(
    expressions: Option<&Analyzer<'_>>,
    chars: &[char],
    words: Vec<Word>,
    hand: &[Word],
) -> (Vec<Word>, Vec<Word>) {
    let mut out = Vec::with_capacity(words.len());
    let mut phrases = Vec::new();
    for w in words {
        let surface = surface(chars, &w);
        // What follows, to the end of the clause.
        let after: String = chars
            .iter()
            .skip(w.start + w.len)
            .take(MAX_PHRASE_CONTEXT)
            .take_while(|&&c| !matches!(c, '、' | '。' | '，' | '．' | '！' | '？'))
            .collect();
        let placed = |parts: Vec<Word>| -> Vec<Word> {
            parts
                .into_iter()
                .map(|p| Word {
                    start: w.start + p.start,
                    ..p
                })
                .collect()
        };
        let split = if w.phrase {
            segment::split_phrase(&surface, &after, w.reasons).map(placed)
        } else if w.class == Class::Expression {
            hand_words(&w, hand).or_else(|| {
                expressions
                    .and_then(|a| a.expression_words(&w, &surface))
                    .map(placed)
            })
        } else {
            hand_words(&w, hand).or_else(|| {
                // A noun of two words and の (目の不自由): its の shows.
                matches!(w.class, Class::Noun | Class::NaAdjective)
                    .then(|| segment::split_no_compound(&surface))
                    .flatten()
                    .map(placed)
            })
        };
        // A conjugated phrase keeps its conjugation on its last word: 気が
        // して isn't 気|が|して with the particle して.
        let split = split.filter(|parts: &Vec<Word>| {
            w.reasons.is_empty()
                || parts
                    .last()
                    .is_some_and(|p| p.reasons.contains_all(w.reasons))
        });
        match split {
            Some(parts) => {
                out.extend(parts);
                phrases.push(w);
            }
            None => out.push(w),
        }
    }
    (out, phrases)
}

/// The hand words tiling `w` when they are two or more dictionary words
/// and `w`'s dictionary form is several words too (a JMdict expression, or
/// split by the hand costs): の|せい|で in のせいで,
/// やって|みろ in やってみろ, but not 話して|いる in 話している (話す is
/// one word), or a name no entry covers (加野).
fn hand_words(w: &Word, hand: &[Word]) -> Option<Vec<Word>> {
    let end = w.start + w.len;
    let first = hand.iter().position(|h| h.start == w.start)?;
    let mut parts = Vec::new();
    for h in hand.get(first..)? {
        if h.start >= end {
            break;
        }
        parts.push(h.clone());
    }
    let tiles = parts.last().is_some_and(|h| h.start + h.len == end);
    (tiles
        && w.class != Class::Unknown
        && parts.len() >= 2
        && parts.iter().all(|h| h.entry.is_some())
        && (w
            .entry
            .is_some_and(|e| segment::classes(e).contains(Class::Expression))
            || segment::segment_with(&w.base, &segment::Costs::default()).len() >= 2))
        .then_some(parts)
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

    /// The words of expression `w`, written `surface`, that both readings
    /// keep whole (早ければ早いほどいい), so the grammar in it is found
    /// (ば〜ほど): when it isn't a point itself, as written or conjugated
    /// (によると, ですか, こういった), and a point read on it alone crosses
    /// its words (not こう of こう|いった). Positions within `surface`.
    fn expression_words(&self, w: &Word, surface: &str) -> Option<Vec<Word>> {
        // Cheapest first: most expressions are points spelled as written.
        let point = !self.dict.lookup(surface).is_empty() || !self.dict.lookup(&w.base).is_empty();
        // Though a point made polite and negative (なければなりません)
        // shows its ません.
        if point {
            if !surface.ends_with("ません") && !surface.ends_with("ませんでした") {
                return None;
            }
            return segment::split_expression(surface, "").filter(|parts| {
                parts
                    .last()
                    .is_some_and(|p| p.reasons.contains(Reason::Polite))
            });
        }
        let parts = segment::split_expression(surface, "")?;
        if self
            .dict
            .matches_at(surface, MAX_PATTERN_CHARS)
            .iter()
            .any(|&(_, n)| n == w.len)
        {
            return None;
        }
        let alone = self.read(surface, parts.clone(), &parts, false);
        let crossed = parts.iter().skip(1).any(|p| {
            alone
                .grammar
                .iter()
                .any(|m| m.start < p.start && p.start < m.start + m.len)
        });
        crossed.then_some(parts)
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
        let mut grammar = self.text_matches(&text, &words);
        self.merge_conjugations(&text, &words, &mut grammar);
        // A point read off a word's form is found that way only: its
        // pattern (く) also matches as a verb's ending (負けた as 負く).
        for m in &mut grammar {
            m.entries.retain(|e| e.reads.is_empty());
        }
        grammar.retain(|m| !m.entries.is_empty());
        // A word that is a point of its own (まったく) isn't also read
        // off its form, nor a て a longer point holds (てあげる, くて).
        let reads: Vec<GrammarMatch> = self
            .read_matches(&text, &words)
            .into_iter()
            .filter(|r| {
                !grammar.iter().any(|m| {
                    (m.start, m.len) == (r.start, r.len)
                        || (r.len == 1 && m.start <= r.start && r.start < m.start + m.len)
                })
            })
            .collect();
        grammar.extend(reads);
        drop_misreads(&text, &words, &mut grammar);
        self.unask_invitations(&text, &words, &mut grammar);
        self.ask_not(&text.chars, &mut grammar);
        self.try_to(&text, &words, &mut grammar);
        self.copula(&text, &words, &mut grammar);
        self.time_words(&text, &words, &mut grammar);
        self.drop_strays(&text, &words, &mut grammar);
        self.dropped_particles(&words, &mut grammar);
        let slots = self.fitting_slots(&text, &words);
        self.not_yet(&text.chars, &slots, &mut grammar);
        grammar.extend(slots);
        grammar.sort_by_key(|m| (m.start, std::cmp::Reverse(m.len)));
        Breakdown {
            words,
            grammar,
            phrases,
        }
    }
}

#[cfg(test)]
mod tests;
