//! Points speech leaves without the particle or the pause that marks them.

use crate::*;

/// Verbs whose だって before them is だ + って, what someone knows or heard.
const LEARNING: [&str; 5] = ["分かる", "わかる", "知る", "聞く", "言う"];

/// The な adjectives that say it of doing something: 歌うの好き.
const LIKING: [&str; 9] = [
    "好き",
    "大好き",
    "嫌い",
    "大嫌い",
    "嫌",
    "いや",
    "上手",
    "下手",
    "苦手",
];

impl Analyzer<'_> {
    /// - の between a verb or adjective and another, its を or が dropped,
    ///   makes a noun: 買うの忘れた, 走るの速い, 赤いの買った;
    /// - だって after a noun a が names, with a verb of knowing or hearing
    ///   after it, is だ + って: 私がカナダ人だって分かった (not 子供だって
    ///   分かる "even a child").
    pub(crate) fn dropped_particles(&self, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
        for (i, w) in words.iter().enumerate() {
            let (Some(before), Some(next)) = (
                i.checked_sub(1).and_then(|p| words.get(p)),
                words.get(i + 1),
            ) else {
                continue;
            };
            let joined = before.start + before.len == w.start && w.start + w.len == next.start;
            if !joined
                || grammar
                    .iter()
                    .any(|m| m.start < next.start && w.start < m.end())
            {
                continue;
            }
            let mut show = |start: usize, len: usize, id: PointId| {
                if let Some(e) = self.dict.by_id(id) {
                    grammar.push(GrammarMatch::new(start, len, vec![e], MatchKind::Text));
                }
            };
            match w.base.as_str() {
                "の" if predicate(before)
                    && (predicate(next) || LIKING.contains(&next.base.as_str())) =>
                {
                    show(w.start, w.len, PointId::NoNominalizer);
                }
                "だって"
                    if LEARNING.contains(&next.base.as_str())
                        && words.get(..=i).is_some_and(named_by_ga) =>
                {
                    show(w.start, 1, PointId::Desu);
                    show(w.start + 1, 2, PointId::Tte);
                }
                _ => {}
            }
        }
    }
}

/// Whether a が names the noun phrase before the last of `words`: 私が
/// カナダ人|だって, with only that phrase between them.
fn named_by_ga(words: &[Word]) -> bool {
    let mut after: Option<&Word> = None;
    for w in words.iter().rev() {
        if after.is_some_and(|a| w.start + w.len != a.start) {
            return false;
        }
        let phrase = match w.class {
            Class::Noun | Class::NaAdjective | Class::Suffix | Class::Prefix | Class::Unknown => {
                true
            }
            Class::Adjective | Class::Adverb | Class::Prenominal => true,
            Class::Particle if w.base == "が" => return true,
            Class::Particle => ["の", "な"].contains(&w.base.as_str()),
            _ => false,
        };
        // だって itself, the last word, is a particle.
        if after.is_some() && !phrase {
            return false;
        }
        after = Some(w);
    }
    false
}

/// A verb or an adjective, not the copula's ではない (のではない).
fn predicate(w: &Word) -> bool {
    let copula = ["では", "でも", "でない", "である", "でござる"];
    matches!(w.class, Class::Verb | Class::Adjective)
        && !copula.iter().any(|c| w.base.starts_with(c))
}

/// Whether `w` is しまった "oh no!", a sentence of its own, not しまう's past.
pub(crate) fn oh_no(text: &Text<'_>, w: &Word) -> bool {
    let end = w.start + w.len;
    let pause = |p: usize| {
        !text
            .chars
            .get(p)
            .copied()
            .is_some_and(char::is_alphanumeric)
    };
    text.word(w) == "しまった" && (w.start == 0 || pause(w.start - 1)) && pause(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::with_words;

    #[test]
    fn ga_names_only_the_phrase_right_after_it() {
        // Up to the last word, as だって would be.
        let named = |s: &str| with_words(s, |_, words| named_by_ga(words));
        assert!(named("彼女が本は"));
        assert!(named("彼女が東京の本は"));
        assert!(!named("本は"));
        // The が of another clause.
        assert!(!named("雨が降った本は"));
        assert!(!named("彼女が、本は"));
    }
}
