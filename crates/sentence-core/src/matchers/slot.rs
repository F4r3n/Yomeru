//! Patterns with slots (しか〜ない): each piece on word edges, in order.

use crate::*;

/// A key with a `〜` (しか〜ない): its pieces, the entries it spells, and
/// what its examples allow, worked out once.
pub(crate) struct Slot {
    pieces: Vec<String>,
    entries: Vec<Arc<GrammarEntry>>,
    /// Whether the slot may cross 、: only for a point whose examples do
    /// (paired points: もあれば、…も, 書いては消し、書いては), not は〜が.
    commas: bool,
    /// The longest a slot may be, in chars: about twice the longest the
    /// examples show, as 何〜か takes a counter (何人か), not a clause.
    max_chars: usize,
}

impl Slot {
    pub(crate) fn new(pieces: Vec<String>, entries: Vec<Arc<GrammarEntry>>) -> Self {
        /// The longest gap, in chars, between `pieces` found in order in
        /// an example's mark (何人か: 1); `None` if they aren't all there.
        fn slot_gap(mark: &str, pieces: &[String]) -> Option<usize> {
            let (first, rest) = pieces.split_first()?;
            let mut at = mark.find(first.as_str())? + first.len();
            let mut longest = 0;
            for piece in rest {
                let i = mark.get(at..)?.find(piece.as_str())?;
                longest = longest.max(mark.get(at..at + i)?.chars().count());
                at += i + piece.len();
            }
            Some(longest)
        }
        let marks = || {
            entries
                .iter()
                .flat_map(|e| e.examples.iter())
                .flat_map(|x| x.ja.iter())
                .filter_map(|s| match s {
                    grammar_core::Span::Highlight { text } => Some(text.as_str()),
                    _ => None,
                })
        };
        let commas = marks().any(|m| m.contains('、'));
        let max_chars = marks()
            .filter_map(|m| slot_gap(m, &pieces))
            .max()
            .map_or(usize::MAX, |n| 2 * n + 2);
        Self {
            pieces,
            entries,
            commas,
            max_chars,
        }
    }

    /// This slot's matches in `text`.
    fn matches<'a>(&'a self, text: &'a Text<'_>) -> impl Iterator<Item = GrammarMatch> + 'a {
        // A first piece followed by others is matched as written: none in
        // the sentence, no match.
        let absent = matches!(self.pieces.as_slice(),
            [first, _, ..] if !text.sentence.contains(first.as_str()));
        (0..text.len())
            .filter(move |&start| !absent && text.can_start(start))
            .filter_map(|start| text.slots_at(start, &self.pieces, self.commas))
            .filter(|spans| {
                spans
                    .iter()
                    .zip(spans.iter().skip(1))
                    .all(|(a, b)| b.0.saturating_sub(a.0 + a.1) <= self.max_chars)
            })
            .filter_map(|spans| {
                let (&(start, _), &(last, n)) = (spans.first()?, spans.last()?);
                Some(GrammarMatch {
                    start,
                    len: last + n - start,
                    entries: self.entries.clone(),
                    pieces: spans,
                    kind: MatchKind::Slots,
                })
            })
    }
}

impl Analyzer<'_> {
    pub(crate) fn slot_matches(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        let found: Vec<GrammarMatch> = self.slots.iter().flat_map(|s| s.matches(text)).collect();
        // A point's keys nest (ければ〜ほど, れば〜ほど, ば〜ほど): of its
        // matches ending together, one starting inside another's first
        // piece is that one's.
        let inner = |m: &GrammarMatch| {
            found.iter().any(|o| {
                o.start < m.start
                    && o.end() == m.end()
                    && o.pieces.first().is_some_and(|&(s, n)| m.start < s + n)
                    && o.shares_point(m)
            })
        };
        // Nor is one shown twice from the same place, by two of its keys
        // (ほど〜ない, ほど〜はない): the longest, or the first.
        let again = |i: usize, m: &GrammarMatch| {
            found.iter().enumerate().any(|(j, o)| {
                o.start == m.start
                    && o.shares_point(m)
                    && (o.len > m.len || (o.len == m.len && j < i))
            })
        };
        let keep: Vec<bool> = found
            .iter()
            .enumerate()
            .map(|(i, m)| !inner(m) && !again(i, m))
            .collect();
        found
            .into_iter()
            .zip(keep)
            .filter_map(|(m, k)| k.then_some(m))
            .collect()
    }
}
