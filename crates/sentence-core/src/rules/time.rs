//! The time words written alike (頃, 間, 後), told apart by what they
//! follow.

use crate::*;

/// Words of a time: 頃 after them is ごろ "around".
const TIMES: [&str; 18] = [
    "春", "夏", "秋", "冬", "朝", "昼", "夜", "夕方", "今", "何時", "来週", "先週", "来月", "先月",
    "来年", "去年", "今年", "週末",
];

impl Analyzer<'_> {
    /// The time words written alike, told apart by what they follow:
    /// - 頃 after a time or an amount is ごろ "around" (三時頃), else ころ
    ///   "the time when" (若い頃, その頃);
    /// - 間 after an amount is the counter かん (数ヶ月間), not "for";
    /// - 後 after an amount or an event noun is 〜後 "after" (三日後に,
    ///   到着後, 数日後), not あと "X more", which goes before a number.
    pub(crate) fn time_words(&self, text: &Text<'_>, grammar: &mut Vec<GrammarMatch>) {
        let go_after = self.dict.by_id(PointId::GoAfter);
        for m in grammar.iter_mut() {
            // Borrows the match's points: a branch that changes them is the
            // last thing done to the match.
            let only = |id: PointId| matches!(m.entries.as_slice(), [e] if e.id == id);
            let spelled = text.slice(m.start, m.end()).unwrap_or_default();
            if m.has(PointId::Goro) && m.has(PointId::Koro) {
                let keep = if time(text, m.start) {
                    PointId::Goro
                } else {
                    PointId::Koro
                };
                m.entries.retain(|e| e.id == keep);
            } else if only(PointId::Aida) && counted(text, m.start) {
                m.entries.clear();
            } else if m.has(PointId::GoAfter) && m.has(PointId::AtoQuantity) {
                m.entries.retain(|e| e.id == PointId::GoAfter);
            } else if only(PointId::TaAtoDe)
                && spelled.starts_with('後')
                && after_noun_or_amount(text, m.start)
                && let Some(e) = &go_after
            {
                m.entries = vec![e.clone()];
                m.len = 1;
                m.pieces = vec![(m.start, 1)];
            } else if only(PointId::AtoQuantity)
                && amount(text, m.start)
                && let Some(e) = &go_after
            {
                // 数日後: only あと's spelling fit, but after an amount.
                m.entries = vec![e.clone()];
            }
        }
        grammar.retain(|m| !m.entries.is_empty());
        // 頃 ending a word the dictionary has whole (子供の頃).
        if let Some(koro) = self.dict.by_id(PointId::Koro) {
            for w in text.words.iter().filter(|w| w.len > 1) {
                let at = w.end() - 1;
                if text.chars.get(at) == Some(&'頃')
                    && !time(text, at)
                    && !grammar.iter().any(|m| m.start <= at && at < m.end())
                {
                    grammar.push(GrammarMatch::new(
                        at,
                        1,
                        vec![koro.clone()],
                        MatchKind::Text,
                    ));
                }
            }
        }
    }
}

/// Whether an amount ends at `at` (三日, 数ヶ月, 15).
fn amount(text: &Text<'_>, at: usize) -> bool {
    text.word_ending(at)
        .is_some_and(|w| text.word(w).chars().next().is_some_and(numeral))
        || (at > 0 && text.chars.get(at - 1).is_some_and(|c| c.is_numeric()))
}

/// Whether a time or an amount ends at `at` (三時, 来週).
fn time(text: &Text<'_>, at: usize) -> bool {
    amount(text, at)
        || text.word_ending(at).is_some_and(|w| {
            let t = text.word(w);
            TIMES.contains(&t) || t.ends_with(['時', '日', '月', '年', '週', '分'])
        })
}

/// 15日間: whether 間 at `at` follows a counted time, the length.
fn counted(text: &Text<'_>, at: usize) -> bool {
    amount(text, at)
        || text.word_ending(at).is_some_and(|w| {
            w.start > 0 && text.chars.get(w.start - 1).is_some_and(|c| numeral(*c))
        })
}

/// Whether 後 at `at` is 〜後 "after": after an amount or right after a
/// noun (卒業後に), not after の (授業の後で) or a particle (さもないと後で).
fn after_noun_or_amount(text: &Text<'_>, at: usize) -> bool {
    amount(text, at)
        || (at > 0
            && text
                .chars
                .get(at - 1)
                .is_some_and(|&c| japanese_utils::is_kanji(c) || japanese_utils::is_katakana(c)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::with_words;

    #[test]
    fn an_amount_is_a_numeral_word_or_digits() {
        with_words("何頃", |text| assert!(amount(text, 1)));
        with_words("15頃", |text| assert!(amount(text, 2)));
        with_words("本頃", |text| assert!(!amount(text, 1)));
        assert!(numeral('三') && numeral('５') && !numeral('本'));
    }

    #[test]
    fn a_time_is_an_amount_or_a_time_word() {
        with_words("時頃", |text| assert!(time(text, 1)));
        with_words("本頃", |text| assert!(!time(text, 1)));
        with_words("15頃", |text| assert!(time(text, 2)));
    }

    #[test]
    fn go_follows_a_noun_or_an_amount() {
        with_words("学校後", |text| {
            assert!(after_noun_or_amount(text, 2));
        });
        with_words("本の後", |text| {
            assert!(!after_noun_or_amount(text, 2));
        });
        with_words("後", |text| {
            assert!(!after_noun_or_amount(text, 0));
        });
    }

    #[test]
    fn aida_after_a_counted_time_is_its_length() {
        with_words("15分間", |text| assert!(counted(text, 3)));
        with_words("本の間", |text| assert!(!counted(text, 2)));
    }
}
