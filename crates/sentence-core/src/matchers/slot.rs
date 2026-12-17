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
}

impl Analyzer<'_> {
    pub(crate) fn slot_matches(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        let mut out = Vec::new();
        for slot in &self.slots {
            let Slot {
                pieces,
                entries,
                commas,
                max_chars,
            } = slot;
            // A first piece followed by others is matched as written: none
            // in the sentence, no match.
            if pieces.len() > 1
                && pieces
                    .first()
                    .is_some_and(|first| !text.sentence.contains(first.as_str()))
            {
                continue;
            }
            for start in 0..text.len() {
                if !text.can_start(start) {
                    continue;
                }
                if let Some(spans) = text.slots_at(start, pieces, *commas)
                    && spans.windows(2).all(|w| match w {
                        [a, b] => b.0.saturating_sub(a.0 + a.1) <= *max_chars,
                        _ => true,
                    })
                    && let (Some(&first), Some(&last)) = (spans.first(), spans.last())
                {
                    out.push(GrammarMatch {
                        start: first.0,
                        len: last.0 + last.1 - first.0,
                        entries: entries.clone(),
                        pieces: spans,
                        kind: MatchKind::Slots,
                    });
                }
            }
        }
        // A point's keys nest (ければ〜ほど, れば〜ほど, ば〜ほど): of its
        // matches ending together, one starting inside another's first
        // piece is that one's.
        let nested = |m: &GrammarMatch| {
            out.iter().any(|o| {
                o.start < m.start
                    && o.start + o.len == m.start + m.len
                    && o.pieces.first().is_some_and(|&(s, n)| m.start < s + n)
                    && o.entries
                        .iter()
                        .any(|e| m.entries.iter().any(|x| x.id == e.id))
            })
        };
        let keep: Vec<bool> = out.iter().map(|m| !nested(m)).collect();
        let mut keep = keep.into_iter();
        out.retain(|_| keep.next().unwrap_or(true));
        out
    }
}
