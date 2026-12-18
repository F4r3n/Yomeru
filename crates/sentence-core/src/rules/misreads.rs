//! Readings of a text point the words around it rule out.

use crate::*;

/// Readings of a point the words around it rule out:
/// - the particle に of an adverb a point already reads (自由|に),
/// - ように "so that" after a past verb (言ったように "as") or どの, この
///   (どのように "how"),
/// - あまり〜ない with no negative after it in the clause (喜びのあまり,
///   あんまりご無沙汰して: "too much"). Not every 〜ない point: なかなか
///   面白い, いいえ、少しも stand without one,
/// - と "and"/"with" where the と quotes (ケンと呼ぶ),
/// - かも, 何も or あれ inside a longer word (あたかも, 何もかも,
///   あれば).
pub(crate) fn drop_misreads(text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
    let adverbs: Vec<(usize, usize)> = grammar
        .iter()
        .filter(|m| m.has(PointId::KuAdverb))
        .map(|m| (m.start, m.len))
        .collect();
    for m in grammar.iter_mut() {
        if m.kind != MatchKind::Text {
            continue;
        }
        let head = head_before(&text.chars, words, m.start);
        let end = m.end();
        let matched = text.slice(m.start, end).unwrap_or_default();
        // Where a と quotes, it isn't "and" or "with" too.
        if m.entries.iter().any(|e| e.quote) {
            m.entries.retain(|e| e.quote);
        }
        m.entries.retain(|e| match e.id {
            PointId::NiParticle => !adverbs.iter().any(|&(s, l)| s <= m.start && end <= s + l),
            PointId::YouNiPurpose => !as_or_how(&head),
            PointId::AmariNai => matched.contains("ない") || negative_after(&text.chars, end),
            PointId::Kamoshirenai | PointId::KaMoQuestionWords => !words.iter().any(|w| {
                let w_end = w.start + w.len;
                (w.start < m.start && m.start < w_end) || (w.start < end && end < w_end)
            }),
            // あれ of あれば, a verb's form; not その of そのよう.
            PointId::KoSoADo => !words
                .iter()
                .any(|w| !w.reasons.is_empty() && w.start <= m.start && end <= w.start + w.len),
            _ => true,
        });
    }
    grammar.retain(|m| !m.entries.is_empty());
}

/// Whether ように after `head` is "as" (言ったように) or "how" (どのように):
/// a past verb or a の prenominal.
fn as_or_how(head: &Head<'_>) -> bool {
    match head {
        Head::Word { word: w, .. } => {
            w.reasons.contains(Reason::Past)
                || (w.class == Class::Prenominal && w.base.ends_with('の'))
        }
        _ => false,
    }
}

/// Whether a negative comes from `from` to the clause's end.
fn negative_after(chars: &[char], from: usize) -> bool {
    let rest: String = chars
        .iter()
        .skip(from)
        .take_while(|c| !"、。，．！？!?".contains(**c))
        .collect();
    ["ない", "ません", "なかった", "ず", "ぬ"]
        .iter()
        .any(|n| rest.contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn a_negative_counts_up_to_the_clauses_end() {
        assert!(negative_after(&chars("あまり食べない"), 3));
        assert!(negative_after(&chars("食べません"), 0));
        assert!(negative_after(&chars("知らず"), 0));
        // Past the 、 is another clause.
        assert!(!negative_after(&chars("食べる、食べない"), 0));
        assert!(!negative_after(&chars("食べない"), 3));
    }

    #[test]
    fn you_ni_after_a_past_verb_is_as() {
        let after = |s: &str| {
            let words = crate::tests::dict_words(s);
            as_or_how(&head_before(&chars(s), &words, 3))
        };
        assert!(after("食べたように"));
        assert!(!after("食べるように"));
        assert!(!as_or_how(&Head::Nothing));
    }
}
