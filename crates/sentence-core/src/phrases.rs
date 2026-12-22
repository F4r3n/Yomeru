//! The words a learner sees: a phrase or expression the lattice keeps whole,
//! split into its own.

use crate::*;

/// The most chars after a phrase read along when splitting it.
const MAX_PHRASE_CONTEXT: usize = 12;

/// `words` with each phrase ([`Word::phrase`]) replaced by its words, and
/// the phrases split. `hand` is the sentence as the hand costs read it
/// ([`segment::segment_with`]): a word [`segment`] keeps whole that is
/// itself several words (のせいで, やってみる) shows the hand words in it.
/// With `expressions`, an expression both read whole shows its words too
/// where grammar crosses them ([`Analyzer::expression_words`]).
pub(crate) fn split_phrases(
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
            .skip(w.end())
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
    let end = w.end();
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

impl Analyzer<'_> {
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
                .any(|m| m.start < p.start && p.start < m.end())
        });
        crossed.then_some(parts)
    }
}
