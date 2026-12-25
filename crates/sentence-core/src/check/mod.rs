//! The production review's answer check, on the breakdown: does a typed
//! sentence use the card's point?
//!
//! The breakdown finds a point where it stands: a particle as its own
//! word (the は of 彼はもう…, which [`grammar_core::GrammarDict::check_answer`]'s plain
//! search reads as part of はも), not inside another (方 of 方法 isn't
//! 方 "way of doing"), a verb form on a verb (not a command form in
//! 話しかける). It misses a few points the plain search finds, so that
//! search still accepts an answer for a point of three chars or more
//! that is a pattern rather than a verb form, where it rarely errs; and
//! for any point it finds within a phrase JMdict lists whole (暇なとき,
//! 楽しみに待つ), which the breakdown keeps as one word, or within a
//! longer point the breakdown shows instead (こと of ことです).

mod answer;

use grammar_core::{AnswerCheck, GrammarEntry, PointId, Related, Verdict, Vocabulary};

use crate::text::Text;
use crate::{Analyzer, GrammarMatch, clause};
use answer::Answer;

/// The shortest pattern, in chars (less its `〜`), the plain search alone
/// accepts.
const PLAIN_MIN_CHARS: usize = 3;

/// The shortest match named as another point the answer uses (the
/// popup's rule: は, に, を aren't named).
const OTHER_MIN_CHARS: usize = 2;

impl Analyzer<'_> {
    /// Checks a typed production answer for the point `id`: accepted when
    /// it uses the point, misused when it does against the point's
    /// `second_half`, close when it uses one of the point's `related`
    /// instead, other when it uses other points.
    pub fn check_answer(&self, id: PointId, answer: &str, vocab: &impl Vocabulary) -> Verdict {
        let Some(entry) = self.dict.by_id(id) else {
            return Verdict::SelfGraded;
        };
        if entry.check == AnswerCheck::SelfGraded {
            return Verdict::SelfGraded;
        }
        let text: String = answer.chars().filter(|c| !c.is_whitespace()).collect();
        let breakdown = self.analyze(&text);
        if entry.second_half.is_some()
            && let Some(misused) = clause::misused(
                &entry,
                &Text::new(&text, &breakdown.words),
                &breakdown.grammar,
            )
        {
            return misused;
        }
        let answer = Answer::new(self.dict, &text, &breakdown);
        if answer.uses(&entry, vocab) {
            return Verdict::Accepted;
        }
        if let Some(r) = entry.related.iter().find(|r| {
            self.dict
                .by_id(r.id)
                .is_some_and(|e| answer.uses(&e, vocab))
        }) {
            return Verdict::Close { related: r.clone() };
        }
        let found = others(&breakdown.grammar, entry.id);
        if found.is_empty() {
            Verdict::NotFound
        } else {
            Verdict::Other { found }
        }
    }
}

/// The points of `found` other than `id`, once each, as the popup names
/// them: [`OTHER_MIN_CHARS`] or more.
fn others(found: &[GrammarMatch], id: PointId) -> Vec<Related> {
    let mut others: Vec<Related> = Vec::new();
    for m in found.iter().filter(|m| m.len >= OTHER_MIN_CHARS) {
        for e in &m.entries {
            if e.id != id && !others.iter().any(|o| o.id == e.id) {
                others.push(Related {
                    id: e.id,
                    pattern: e.pattern.clone(),
                });
            }
        }
    }
    others
}

/// Whether [`grammar_core::GrammarDict::check_answer`]'s plain search is trusted alone
/// for `e`: a pattern of [`PLAIN_MIN_CHARS`] or more, not a verb form,
/// and for a slot pattern not a template its forms spell out whole
/// (に〜ない: 泣くに泣けない, 笑うに笑えない).
fn plain_trusted(e: &GrammarEntry) -> bool {
    e.check == AnswerCheck::Forms
        && e.pattern.replace('〜', "").chars().count() >= PLAIN_MIN_CHARS
        && !(has_slot(e) && !e.forms.is_empty() && e.forms.iter().all(|f| !f.contains('〜')))
}

/// Whether `e`'s pattern has a slot inside (に〜ない, たり〜たり), not
/// only at its ends.
fn has_slot(e: &GrammarEntry) -> bool {
    e.pattern.trim_matches('〜').contains('〜')
}

/// Whether `pieces` appear in `text` in order, as written.
fn in_order(text: &[char], pieces: &[Vec<char>]) -> bool {
    let mut from = 0;
    pieces.iter().all(|piece| {
        let n = piece.len();
        match (from..=text.len().saturating_sub(n))
            .find(|&p| text.get(p..p + n) == Some(&piece[..]))
        {
            Some(p) => {
                from = p + n;
                true
            }
            None => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MatchKind;
    use crate::tests::entry;

    fn pieces(t: &[&str]) -> Vec<Vec<char>> {
        t.iter().map(|p| p.chars().collect()).collect()
    }

    #[test]
    fn pieces_appear_in_order() {
        let text: Vec<char> = "本しか食べない".chars().collect();
        assert!(in_order(&text, &pieces(&["しか", "ない"])));
        assert!(!in_order(&text, &pieces(&["ない", "しか"])));
        assert!(!in_order(&text, &pieces(&["しか", "ある"])));
        // A piece used once: ない twice needs two.
        assert!(!in_order(&text, &pieces(&["ない", "ない"])));
        assert!(in_order(&text, &[]));
    }

    #[test]
    fn a_slot_is_inside_the_pattern() {
        assert!(has_slot(&entry(PointId::ShikaNai)));
        assert!(!has_slot(&entry(PointId::TeMoIi)));
    }

    #[test]
    fn the_plain_search_is_trusted_for_long_patterns() {
        // てもいい: four chars, a pattern; を: one.
        assert!(plain_trusted(&entry(PointId::TeMoIi)));
        assert!(!plain_trusted(&entry(PointId::WoParticle)));
    }

    #[test]
    fn other_points_are_named_once_and_not_short() {
        let m = |start, len, ids: &[PointId]| {
            GrammarMatch::new(
                start,
                len,
                ids.iter().map(|&i| entry(i)).collect(),
                MatchKind::Text,
            )
        };
        let found = [
            m(0, 1, &[PointId::WoParticle]),
            m(1, 2, &[PointId::Mou]),
            m(3, 2, &[PointId::Mou]),
            m(5, 4, &[PointId::TeMoIi]),
        ];
        let ids: Vec<PointId> = others(&found, PointId::TeMoIi)
            .iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(ids, [PointId::Mou]);
        assert!(others(&found[..1], PointId::Mou).is_empty());
    }
}
