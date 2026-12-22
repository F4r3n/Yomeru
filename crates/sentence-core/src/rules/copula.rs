//! Readings of the copula the matcher can't tell by spelling.

use crate::*;

impl Analyzer<'_> {
    /// Readings of the copula the matcher can't tell by spelling:
    /// - そうです opening a sentence is そう + です "that's right", not
    ///   hearsay, which follows what was heard (雨だそうです);
    /// - で after a な adjective, before a comma, is its て form "is …,
    ///   and" (内気で、…), not the particle; after a noun too, when the
    ///   clause's topic (は, のは) is what it names (船体は約60mで、,
    ///   死亡したのは男性で、): no other particle on the way;
    /// - じゃない ending a sentence after an adjective or verb, or before
    ///   ？, is じゃないか "isn't it?" (格好いいじゃない), not "is not".
    pub(crate) fn copula(&self, text: &Text<'_>, words: &[Word], grammar: &mut [GrammarMatch]) {
        let (desu, join, isnt) = (
            self.dict.by_id(PointId::Desu),
            self.dict.by_id(PointId::TeFormSequence),
            self.dict.by_id(PointId::JaNaiKa),
        );
        for m in grammar.iter_mut() {
            let only = |id: PointId| m.entries.iter().all(|e| e.id == id);
            if only(PointId::SouDaHearsay)
                && matches!(head_before(&text.chars, words, m.start), Head::Nothing)
                && text.slice(m.start, m.end()) == Some("そうです")
                && let Some(e) = &desu
            {
                m.entries = vec![e.clone()];
                m.start += 2;
                m.len = 2;
                m.pieces = vec![(m.start, m.len)];
            } else if only(PointId::Desu)
                && text.slice(m.start, m.end()) == Some("じゃない")
                && isnt_it(text, words, m.start, m.end())
                && let Some(e) = &isnt
            {
                m.entries = vec![e.clone()];
            } else if only(PointId::DeParticle)
                && m.len == 1
                && joins(text, words, m.start)
                && let Some(e) = &join
            {
                m.entries = vec![e.clone()];
                m.kind = MatchKind::Conjugation;
            }
        }
    }
}

/// Whether じゃない at `start..end` asks "isn't it?": it ends the sentence,
/// before ？ or after an adjective or verb.
fn isnt_it(text: &Text<'_>, words: &[Word], start: usize, end: usize) -> bool {
    ends_sentence(&text.chars, end)
        && (text.chars.get(end).is_some_and(|c| "？?".contains(*c))
            || words.iter().any(|w| {
                w.start + w.len == start && matches!(w.class, Class::Adjective | Class::Verb)
            }))
}

/// Whether the で at `at` is the copula's て form: before a 、, after a な
/// adjective or a noun the clause's topic names; or between a な adjective
/// and another adjective.
fn joins(text: &Text<'_>, words: &[Word], at: usize) -> bool {
    let has = |w: &Word, class: Class| w.entry.is_some_and(|e| segment::classes(e).contains(class));
    // 素直で明るい, 静かできれい: the second no noun, or で may be "at".
    let na_before = words
        .iter()
        .any(|w| w.start + w.len == at && w.reasons.is_empty() && has(w, Class::NaAdjective));
    if na_before
        && words.iter().any(|w| {
            w.start == at + 1
                && w.base != "ない"
                && (w.class == Class::Adjective
                    || (has(w, Class::NaAdjective) && !has(w, Class::Noun)))
        })
    {
        return true;
    }
    text.chars.get(at + 1) == Some(&'、') && (na_before || topic_names(&text.chars, words, at))
}

/// Whether the noun phrase ending at `at` names its clause's topic: back
/// to the clause's start (or a 、), a は after a noun or の (船体は,
/// 死亡したのは) with only nouns, numbers, の and verbs or adjectives that
/// modify a noun between it and `at` (貧困層の住民が暮らす地域): no
/// particle that would take a verb of its own (を, に, で, へ, と, から).
fn topic_names(chars: &[char], words: &[Word], at: usize) -> bool {
    // 約60mで: digits and Latin letters the lattice leaves out.
    let bare = at > 0
        && chars
            .get(at - 1)
            .is_some_and(|c| c.is_numeric() || c.is_ascii_alphabetic() || "％%".contains(*c));
    match words.iter().rfind(|w| w.start + w.len == at) {
        Some(last) if !matches!(last.class, Class::Noun | Class::Suffix | Class::Unknown) => {
            return false;
        }
        None if !bare => return false,
        _ => {}
    }
    for w in words.iter().rev().filter(|w| w.start + w.len <= at) {
        if chars
            .get(w.start..w.start + w.len + 1)
            .is_some_and(|s| s.last() == Some(&'、'))
            && w.start + w.len < at
        {
            return false;
        }
        if w.class == Class::Particle {
            match w.base.as_str() {
                // 満床で: も marks the topic too.
                "は" | "も" => return true,
                // 25歳と52歳の男性で: と joining nouns.
                "の" | "が" | "と" => {}
                _ => return false,
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::with_words;

    #[test]
    fn a_noun_the_topic_names_takes_the_copulas_de() {
        let names =
            |s: &str, at: usize| with_words(s, |text, words| topic_names(&text.chars, words, at));
        assert!(names("彼女は学校で、", 5));
        assert!(names("彼女も学校で、", 5));
        // の and が between: 彼女は東京の学校で.
        assert!(names("彼女は東京の学校で、", 8));
        // No topic, or a particle that takes its own verb.
        assert!(!names("学校で、", 2));
        assert!(!names("彼女は本を学校で、", 7));
        // A 、 ends the clause.
        assert!(!names("彼女は、本、学校で", 7));
        // Not after a verb.
        assert!(!names("彼女は食べるで、", 6));
    }

    #[test]
    fn a_na_adjectives_de_joins_another_adjective() {
        let join = |s: &str, at: usize| with_words(s, |text, words| joins(text, words, at));
        assert!(join("静かで高い", 2));
        assert!(!join("学校で高い", 2));
        assert!(!join("静かで食べる", 2));
    }

    #[test]
    fn digits_end_a_noun_phrase() {
        assert!(with_words("彼女は60で、", |text, words| topic_names(
            &text.chars,
            words,
            5
        )));
    }

    #[test]
    fn a_na_adjectives_de_before_a_comma_joins() {
        with_words("静かで、", |text, words| assert!(joins(text, words, 2)));
        with_words("静かで本", |text, words| {
            assert!(!joins(text, words, 2))
        });
    }

    #[test]
    fn janai_ending_after_an_adjective_asks() {
        with_words("高いじゃない", |text, words| {
            assert!(isnt_it(text, words, 2, 6));
        });
        with_words("本じゃない？", |text, words| {
            assert!(isnt_it(text, words, 1, 5));
        });
        // After a noun, or not ending the sentence: "is not".
        with_words("本じゃない。", |text, words| {
            assert!(!isnt_it(text, words, 1, 5));
        });
        with_words("高いじゃない本", |text, words| {
            assert!(!isnt_it(text, words, 2, 6));
        });
    }
}
