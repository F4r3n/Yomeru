//! Patterns with slots (しか〜ない): each piece on word edges, in order.

use crate::*;

impl Analyzer<'_> {
    pub(crate) fn slot_matches(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        /// The longest gap, in chars, between `pieces` found in order in
        /// an example's mark (何人か: 1); `None` if they aren't all there.
        fn slot_gap(mark: &str, pieces: &[String]) -> Option<usize> {
            let (first, rest) = pieces.split_first()?;
            let mut at = mark.find(first.as_str())? + first.len();
            let mut longest = 0;
            for piece in rest {
                let i = mark.get(at..)?.find(piece.as_str())?;
                longest = longest.max(mark[at..at + i].chars().count());
                at += i + piece.len();
            }
            Some(longest)
        }
        let mut out = Vec::new();
        for (pieces, entries) in &self.slots {
            // A slot crosses 、 only for a point whose examples do: paired
            // points (もあれば、…も, 書いては消し、書いては), not は〜が.
            let commas = entries.iter().any(|e| {
                e.examples.iter().any(|x| {
                    x.ja.iter().any(|s| {
                        matches!(s, grammar_core::Span::Highlight { text } if text.contains('、'))
                    })
                })
            });
            // Nor longer than about twice the longest the examples show:
            // 何〜か takes a counter (何人か), not a clause.
            let longest = entries
                .iter()
                .flat_map(|e| e.examples.iter())
                .flat_map(|x| x.ja.iter())
                .filter_map(|s| match s {
                    grammar_core::Span::Highlight { text } => slot_gap(text, pieces),
                    _ => None,
                })
                .max();
            let max_chars = longest.map_or(usize::MAX, |n| 2 * n + 2);
            for start in 0..text.len() {
                if !text.can_start(start) {
                    continue;
                }
                if let Some(spans) = text.slots_at(start, pieces, commas)
                    && spans.windows(2).all(|w| match w {
                        [a, b] => b.0.saturating_sub(a.0 + a.1) <= max_chars,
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
        out
    }
}
