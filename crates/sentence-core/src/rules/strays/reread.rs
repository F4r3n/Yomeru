//! Matches the words around them read as another point: each rule here
//! gives the match its reading and is the last done to it.

use super::around::{Around, Spot, question};
use crate::*;

impl Around<'_> {
    /// と right after a closing quote mark, with no point there yet.
    pub(super) fn quote_marks(&self, grammar: &[GrammarMatch]) -> Vec<GrammarMatch> {
        let mut added = Vec::new();
        for (i, c) in self.chars.iter().enumerate() {
            if ['」', '』'].contains(c)
                && self.char_is(i + 1, 'と')
                && !grammar.iter().any(|m| m.start == i + 1)
                && let Some(e) = self.entry(PointId::ToQuote)
            {
                added.push(GrammarMatch::new(i + 1, 1, vec![e], MatchKind::Text));
            }
        }
        added
    }

    /// Gives `m` the reading the words around it call for, adding the
    /// points it splits into to `added`; whether a rule did.
    pub(super) fn reread(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        self.quoted(m)
            || self.some_ka(m, spot)
            || self.verbs_temo(m, spot)
            || self.nouns_no_desu(m, spot, added)
            || self.trying(m, spot)
            || self.ni_suru(m, spot)
            || self.te_yo(m, spot, added)
            || self.ni_verb(m, spot, added)
    }

    /// 「…」と: the quote's と, of the homographs.
    fn quoted(&self, m: &mut GrammarMatch) -> bool {
        if m.len == 1
            && (self.after_char(m.start, '」') || self.after_char(m.start, '』'))
            && let Some(e) = m.entries.iter().find(|e| e.id == PointId::ToQuote).cloned()
        {
            m.entries = vec![e];
            return true;
        }
        false
    }

    /// か after a question word is "some-" (何枚か, どちらか).
    fn some_ka(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        if !(m.has(PointId::KaParticle) && spot.spelled == "か" && spot.start > 0) {
            return false;
        }
        let counter = spot.prev.starts_with('何') && spot.prev.chars().count() > 1;
        let id = if counter {
            PointId::NanCounterKa
        } else if question(spot.prev) {
            PointId::KaMoQuestionWords
        } else {
            return false;
        };
        self.set(m, id)
    }

    /// 悩んでも, 選んでも, 言わないでも: a verb's ても (voiced after ん).
    fn verbs_temo(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::Demo)
            && spot.spelled == "でも"
            && spot
                .start
                .checked_sub(1)
                .and_then(|p| self.text.word_at(p))
                .is_some_and(|w| w.class == Class::Verb)
            && self.set(m, PointId::Temo)
    }

    /// 茶魔のです: a noun's の and です (んです needs な after a noun).
    fn nouns_no_desu(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        if m.has(PointId::NDesu)
            && spot.spelled.starts_with('の')
            && self.text.word_ending(spot.start).is_some_and(|w| {
                w.reasons.is_empty()
                    && !matches!(
                        w.class,
                        Class::Verb | Class::Adjective | Class::NaAdjective | Class::Auxiliary
                    )
            })
            && let (Some(no), Some(desu)) =
                (self.entry(PointId::NoParticle), self.entry(PointId::Desu))
        {
            added.push(GrammarMatch::new(
                m.start + 1,
                m.len - 1,
                vec![desu],
                MatchKind::Text,
            ));
            m.len = 1;
            m.pieces = vec![(m.start, 1)];
            m.entries = vec![no];
            return true;
        }
        false
    }

    /// 得ようと努力した: trying to, not "even if" (that ようと is
    /// followed by 、, も or まい). An adjective's かろうと never tries.
    fn trying(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::YouGa)
            && spot.spelled.ends_with('と')
            && !spot.spelled.ends_with("かろうと")
            && !self
                .chars
                .get(spot.end)
                .is_some_and(|c| "、もま".contains(*c))
            && !matches!(
                self.text.slice(spot.end, spot.end + 3),
                Some("しまい" | "すまい")
            )
            && self.set(m, PointId::YouToSuru)
    }

    /// にして that isn't "only at" (40にして人生は…), "in an instant" or
    /// "both" (before 、) is にする's (席にしてください).
    fn ni_suru(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        // Not inside a word (一緒|に), nor ending the sentence (１にして。).
        let only_at = self.text.word_around(spot.start).is_none()
            && amount_before(self.text, spot.start)
            && !self.ends(spot.end);
        m.has(PointId::NiShite)
            && spot.spelled == "にして"
            && !self.char_is(spot.end, '、')
            && !only_at
            && !["一瞬", "瞬時", "一夜", "一日"].contains(&spot.prev)
            && self.set(m, PointId::NiSuru)
    }

    /// てよ of a request (聞いてよ) is the て-form and よ, not a command
    /// of ている.
    fn te_yo(&self, m: &mut GrammarMatch, spot: &Spot<'_>, added: &mut Vec<GrammarMatch>) -> bool {
        if !((m.has(PointId::CommandForm) || m.has(PointId::TeIru))
            && (spot.spelled.ends_with("てよ") || spot.spelled.ends_with("でよ"))
            && self.ends(spot.end))
        {
            return false;
        }
        if let Some(e) = self.entry(PointId::TeKudasai) {
            added.push(GrammarMatch::new(spot.end - 2, 1, vec![e], MatchKind::Text));
        }
        m.entries.clear();
        true
    }

    /// に応じた ending the sentence: the verb, after the particle に.
    fn ni_verb(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        if !(spot.spelled.starts_with('に')
            && spot.spelled.ends_with('た')
            && ends_sentence(self.chars, spot.end)
            && m.entries
                .iter()
                .all(|e| e.id.as_str().starts_with("ni-") && e.pattern.ends_with('て')))
        {
            return false;
        }
        if let Some(e) = self.entry(PointId::NiParticle) {
            added.push(GrammarMatch::new(spot.start, 1, vec![e], MatchKind::Text));
        }
        m.entries.clear();
        true
    }

    /// Gives `m` the point `id` alone; whether the dictionary has it.
    fn set(&self, m: &mut GrammarMatch, id: PointId) -> bool {
        let Some(e) = self.entry(id) else {
            return false;
        };
        m.entries = vec![e];
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::around::around;
    use super::*;
    use crate::tests::entry;

    fn ids(m: &GrammarMatch) -> Vec<PointId> {
        m.entries.iter().map(|e| e.id).collect()
    }

    #[test]
    fn a_to_after_a_closing_quote_mark_quotes() {
        around("「本」と言う", |a| {
            let added = a.quote_marks(&[]);
            assert_eq!(added.len(), 1);
            assert_eq!(
                (added[0].start, ids(&added[0])),
                (3, vec![PointId::ToQuote])
            );
            // Already a point there.
            let there = GrammarMatch::new(3, 1, vec![entry(PointId::ToQuote)], MatchKind::Text);
            assert!(a.quote_marks(&[there]).is_empty());
        });
        around("本と言う", |a| assert!(a.quote_marks(&[]).is_empty()));
    }

    #[test]
    fn of_the_homographs_after_a_quote_mark_only_the_quote_stays() {
        around("「本」と言う", |a| {
            let mut m = GrammarMatch::new(
                3,
                1,
                vec![entry(PointId::ToConditional), entry(PointId::ToQuote)],
                MatchKind::Text,
            );
            let spot = a.spot(&m);
            assert!(a.reread(&mut m, &spot, &mut Vec::new()));
            assert_eq!(ids(&m), [PointId::ToQuote]);
        });
    }

    #[test]
    fn a_to_without_a_quote_mark_keeps_its_homographs() {
        around("本と言う", |a| {
            let mut m = GrammarMatch::new(
                1,
                1,
                vec![entry(PointId::ToConditional), entry(PointId::ToQuote)],
                MatchKind::Text,
            );
            let spot = a.spot(&m);
            assert!(!a.reread(&mut m, &spot, &mut Vec::new()));
            assert_eq!(ids(&m), [PointId::ToConditional, PointId::ToQuote]);
        });
    }

    #[test]
    fn setting_a_point_the_dictionary_lacks_changes_nothing() {
        around("本", |a| {
            let mut m = GrammarMatch::new(0, 1, vec![entry(PointId::Mou)], MatchKind::Text);
            // The fixture has no ても.
            assert!(!a.set(&mut m, PointId::Temo));
            assert_eq!(ids(&m), [PointId::Mou]);
            assert!(a.set(&mut m, PointId::MoParticle));
            assert_eq!(ids(&m), [PointId::MoParticle]);
        });
    }
}
