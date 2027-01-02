//! Slot points (は〜が, を〜とする) the words between their pieces rule out,
//! and まだ, whose negative comes later in the clause.

use crate::*;

impl Analyzer<'_> {
    /// Adds the slot points of `text`, less the misread ones, and gives まだ
    /// its negative ([`Self::not_yet`]).
    pub(crate) fn add_slots(&self, text: &Text<'_>, grammar: &mut Vec<GrammarMatch>) {
        let slots = self.fitting_slots(text);
        self.not_yet(&text.chars, &slots, grammar);
        // The ほど of 読めば読むほど, 泣くほど痛くない is the slot point's.
        grammar.retain(|m| {
            !(m.has(PointId::HodoExtent)
                && slots.iter().any(|s| {
                    (s.has(PointId::BaHodo) || s.has(PointId::HodoNai))
                        && s.start < m.end()
                        && m.start < s.end()
                }))
        });
        // The とする of 彼を友達とする takes A as B: nothing is supposed.
        grammar.retain_mut(|m| {
            if m.has(PointId::ToSuru)
                && slots.iter().any(|s| {
                    s.has(PointId::WoToSuru) && s.pieces.last().is_some_and(|p| p.0 == m.start)
                })
            {
                m.entries.retain(|e| e.id != PointId::ToSuru);
            }
            !m.entries.is_empty()
        });
        grammar.extend(slots);
    }

    /// The slot points of `text`, less the misread ones.
    fn fitting_slots(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        let mut slots = self.slot_matches(text);
        slots.retain_mut(|m| {
            let head = head_before(text, m.start);
            m.entries
                .retain(|e| e.after.is_empty() || e.after.iter().any(|&k| head.is(k)));
            !(m.entries.is_empty()
                || on_double_particle(text, m)
                || wo_of_another_verb(text, m)
                || (m.has(PointId::WoToSuru)
                    && (ends_on_an_adverbs_to(text, m) || claims(text, m)))
                // どれほど〜か分からない asks "how much": nothing is compared.
                || (m.has(PointId::HodoNai) && text.before_is(m.start, "どれ"))
                || joins_clauses(text, m)
                || (m.is_only(PointId::ToShiteNai) && !counts_one(text, m)))
        });
        slots
    }

    /// まだ as "not yet" where a negative follows it.
    fn not_yet(&self, chars: &[char], slots: &[GrammarMatch], grammar: &mut Vec<GrammarMatch>) {
        // まだ inside まだ〜ていない is that point's; with another negative
        // later in its clause it is "not yet" too (まだ…したことがない).
        grammar.retain_mut(|m| {
            if !m.is_only(PointId::Mada) {
                return true;
            }
            if slots
                .iter()
                .any(|s| s.start == m.start && s.has(PointId::MadaTeInai))
            {
                return false;
            }
            let clause = clause_from(chars, m.end());
            if clause.contains("ない") || clause.contains("ません") {
                m.read_as(self.dict, PointId::MadaTeInai);
            }
            true
        });
    }
}

/// Whether a piece is the は of には or では (私には, 交渉では).
fn on_double_particle(text: &Text<'_>, m: &GrammarMatch) -> bool {
    m.pieces.iter().any(|&(s, _)| {
        s > 0
            && text
                .chars
                .get(s - 1)
                .is_some_and(|c| ['に', 'で'].contains(c))
            && !text.word_start(s)
    })
}

/// Whether the first piece's を isn't を〜とする's: a verb (or a する noun
/// with its する) right after it takes it as its object (モックを推奨する
/// ロンドン学派とし), or it is をはじめとする "such as".
fn wo_of_another_verb(text: &Text<'_>, m: &GrammarMatch) -> bool {
    let Some(after) = m
        .pieces
        .first()
        .map(|&(s, n)| s + n)
        .filter(|&p| text.chars.get(p - 1) == Some(&'を'))
    else {
        return false;
    };
    text.word_starting(after)
        .is_some_and(|w| w.class == Class::Verb || w.reasons.contains(Reason::SuruStem))
        || ["はじめ", "始め", "初め"]
            .iter()
            .any(|k| text.starts_at(after, k))
}

/// Whether the last piece's と is an adverb's: 会社を転々とした has its own
/// する, and nothing is taken as 転々.
fn ends_on_an_adverbs_to(text: &Text<'_>, m: &GrammarMatch) -> bool {
    m.pieces
        .last()
        .is_some_and(|&(s, _)| head_before(text, s).is(After::ToAdverb))
}

/// Whether the last piece's とする reports a claim, と following a clause
/// (批判を偽善であるとして) or a noun of what goes on (写真展を開催中として
/// いる): とする's own point, and nothing is taken as anything.
fn claims(text: &Text<'_>, m: &GrammarMatch) -> bool {
    m.pieces.last().is_some_and(|&(s, _)| {
        // 会談を「有意義だった」とした: the clause is in the quote.
        let quoted = text.before_is(s, "」") || text.before_is(s, "』");
        head_before(text, s - usize::from(quoted)).is(After::Predicate) || text.before_is(s, "中")
    })
}

/// Whether a が after a bare topic は joins two clauses, "but": right after a
/// verb or adjective (妻はいないとしてきたが、… isn't は〜が; ことは〜が's が is
/// that "but", 行くことは行くが) or a copula's ending (そうだが, のですが).
fn joins_clauses(text: &Text<'_>, m: &GrammarMatch) -> bool {
    let is = |s: usize, n: usize, c: char| n == 1 && text.chars.get(s) == Some(&c);
    let after_copula = |s: usize| {
        s > 0
            && text
                .chars
                .get(s - 1)
                .is_some_and(|c| ['だ', 'す'].contains(c))
            && text.word_ending(s).is_some_and(|w| w.len >= 2)
    };
    m.pieces.first().is_some_and(|&(s, n)| is(s, n, 'は'))
        && m.pieces.iter().any(|&(s, n)| {
            is(s, n, 'が') && (head_before(text, s).is(After::Predicate) || after_copula(s))
        })
}

/// Whether として〜ない counts one of something first, "not even one" (一人
/// として, 誰一人として): not として "as" (証拠が無いとして).
fn counts_one(text: &Text<'_>, m: &GrammarMatch) -> bool {
    text.words
        .iter()
        .rfind(|w| w.end() <= m.start)
        .is_some_and(|w| text.word(w).contains('一'))
        || text
            .slice(m.start, m.end())
            .is_some_and(|t| t.starts_with('一') || t.contains("一つ"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{entry, with_words};

    fn slot(pieces: &[(usize, usize)]) -> GrammarMatch {
        let start = pieces[0].0;
        let mut m = GrammarMatch::new(
            start,
            pieces[pieces.len() - 1].0 + 1 - start,
            vec![entry(PointId::ToSuru)],
            MatchKind::Slots,
        );
        m.pieces = pieces.to_vec();
        m
    }

    #[test]
    fn a_wo_with_its_own_verb_is_no_slot() {
        let other = |s: &str| with_words(s, |text| wo_of_another_verb(text, &slot(&[(1, 1)])));
        assert!(other("本を食べる"));
        assert!(!other("本を中心とする"));
        assert!(!other("本は食べる"));
    }

    #[test]
    fn a_ga_after_a_predicate_joins_clauses() {
        let joins = |s: &str, ga: usize| {
            with_words(s, |text| joins_clauses(text, &slot(&[(1, 1), (ga, 1)])))
        };
        assert!(joins("本は高いが", 4));
        assert!(!joins("本は彼女が", 4));
    }
}
