//! Asks the matcher reads as something else: ませんか that doesn't invite,
//! ないで that requests.

use crate::*;

/// Verbs nobody chooses to do, or of receiving: their ませんか doesn't
/// invite.
const NOT_CHOSEN: [&str; 14] = [
    "いただける",
    "頂ける",
    "もらえる",
    "貰える",
    "くれる",
    "くださる",
    "下さる",
    "ある",
    "いる",
    "できる",
    "わかる",
    "分かる",
    "見える",
    "聞こえる",
];

impl Analyzer<'_> {
    /// ませんか invites only to do something one chooses to: on a verb of
    /// receiving or a potential (いただけませんか, もらえませんか: a
    /// request) or one nobody chooses (ありませんか, わかりませんか: a
    /// question), it is ます's negative and a question か; so it is after
    /// ている (知っていませんか: "don't you know?").
    pub(crate) fn unask_invitations(
        &self,
        text: &Text<'_>,
        words: &[Word],
        grammar: &mut Vec<GrammarMatch>,
    ) {
        let entries = |ids: &[PointId]| -> Vec<Arc<GrammarEntry>> {
            ids.iter().filter_map(|&id| self.dict.by_id(id)).collect()
        };
        let mut added = Vec::new();
        for m in grammar.iter_mut() {
            if !m.has(PointId::MasenKa) || m.len != 4 || !masen_ka_asks(text, words, m.start) {
                continue;
            }
            m.entries.retain(|e| e.id != PointId::MasenKa);
            added.push(GrammarMatch::new(
                m.start,
                3,
                entries(&[PointId::Masu]),
                MatchKind::Text,
            ));
            added.push(GrammarMatch::new(
                m.start + 3,
                1,
                entries(&[PointId::KaParticle, PointId::QuestionKa]),
                MatchKind::Text,
            ));
        }
        grammar.retain(|m| !m.entries.is_empty());
        grammar.extend(added.into_iter().filter(|m| !m.entries.is_empty()));
    }

    /// ないで ending a sentence, or before ね, よ, くれ, is a request
    /// with ください left out (忘れないでね, 干渉しないでくれ), not
    /// "without doing".
    pub(crate) fn ask_not(&self, chars: &[char], grammar: &mut [GrammarMatch]) {
        let Some(ask) = self.dict.by_id(PointId::NaideKudasai) else {
            return;
        };
        for m in grammar.iter_mut() {
            if m.has(PointId::Naide) && m.len == 3 && request_ends(chars, m.end()) {
                m.entries = vec![ask.clone()];
            }
        }
    }
}

/// Whether the ませんか at `at` asks rather than invites: after ている
/// (知っていませんか) or a verb one doesn't choose (ありませんか) or a
/// potential (いただけませんか).
fn masen_ka_asks(text: &Text<'_>, words: &[Word], at: usize) -> bool {
    let state = at >= 2 && matches!(text.slice(at - 2, at), Some("てい" | "でい"));
    state
        || words
            .iter()
            .find(|w| w.start < at && at + 3 == w.start + w.len)
            .is_some_and(|w| {
                w.reasons.contains(Reason::Potential) || NOT_CHOSEN.contains(&w.base.as_str())
            })
}

/// Whether a request ends at `after`: the sentence ends there, or after
/// ね, よ or くれ.
fn request_ends(chars: &[char], after: usize) -> bool {
    let ends = |at: usize| chars.get(at).is_none_or(|c| "。！？!?」』…".contains(*c));
    let tail: String = chars.iter().skip(after).take(2).collect();
    ends(after)
        || (["ね", "よ"].iter().any(|t| tail.starts_with(t)) && ends(after + 1))
        || (tail == "くれ" && ends(after + 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn a_request_ends_the_sentence_maybe_after_ne_yo_kure() {
        for s in [
            "しないで",
            "しないで。",
            "しないでね",
            "しないでよ！",
            "しないでくれ",
        ] {
            assert!(request_ends(&chars(s), 4), "{s}");
        }
        for s in ["しないで食べる", "しないでね本", "しないでくれる"] {
            assert!(!request_ends(&chars(s), 4), "{s}");
        }
    }

    #[test]
    fn masen_ka_after_te_iru_or_aru_asks() {
        let asks = |s: &str, at: usize| {
            let words = crate::tests::dict_words(s);
            masen_ka_asks(&Text::new(s, &words), &words, at)
        };
        assert!(asks("知っていませんか", 4));
        assert!(asks("ありませんか", 2));
        assert!(!asks("食べませんか", 2));
    }
}
