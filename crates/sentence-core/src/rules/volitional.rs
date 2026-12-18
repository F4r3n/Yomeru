//! とする and と思う after a volitional: "try to", "won't", "intend to".

use crate::*;

impl Analyzer<'_> {
    /// とする after a volitional is ようとする "try to" (放そうとしなかった),
    /// or ようとしない "won't" when negative (聞こうとしない), which takes
    /// in the volitional's う; and と思う after one is ようと思う "intend
    /// to" (入ろうと思います). Neither とする "suppose" nor
    /// うと "whether or not" is there. And とする inside a word is that
    /// word's (ちょっとした, 必要とする).
    pub(crate) fn try_to(&self, text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
        let (try_to, wont, mean_to) = (
            self.dict.by_id(PointId::YouToSuru),
            self.dict.by_id(PointId::YouToShinai),
            self.dict.by_id(PointId::YouToOmou),
        );
        let mut taken = Vec::new();
        for m in grammar.iter_mut() {
            let think = m.has(PointId::ToOmou);
            if !think && !m.has(PointId::ToSuru) {
                continue;
            }
            // としない, としなかった: "won't".
            let negative = text
                .slice(m.start, m.end())
                .is_some_and(|t| t.starts_with("としな"));
            let read = if think {
                &mean_to
            } else if negative {
                &wont
            } else {
                &try_to
            };
            if after_volitional(text, words, m.start)
                && let Some(e) = read
            {
                m.entries = vec![e.clone()];
                m.start -= 1;
                m.len += 1;
                m.pieces = vec![(m.start, m.len)];
                taken.push((m.start, m.len));
            } else if !think && !text.word_start(m.start) {
                m.entries.retain(|e| e.id != PointId::ToSuru);
            }
        }
        grammar.retain(|m| {
            !m.entries.is_empty()
                && !(m.entries.iter().all(|e| e.id == PointId::YouGa)
                    && taken.iter().any(|&(s, l)| s <= m.start && m.end() <= s + l))
        });
    }
}

/// Whether a volitional ending in う ends at `at` (放そう|と).
fn after_volitional(text: &Text<'_>, words: &[Word], at: usize) -> bool {
    at > 0
        && text.chars.get(at - 1) == Some(&'う')
        && words
            .iter()
            .any(|w| w.start + w.len == at && w.reasons.contains(Reason::Volitional))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volitional_ends_in_u() {
        let s = "食べようと";
        let words = crate::tests::dict_words(s);
        let text = Text::new(s, &words);
        assert!(after_volitional(&text, &words, 4));
        assert!(!after_volitional(&text, &words, 3));
        assert!(!after_volitional(&text, &words, 0));
    }
}
