//! Whether a と quotes: a verb of saying, thinking or naming follows it.

use crate::*;
use std::borrow::Cow;

/// The verbs a quote's と goes with.
const VERBS: [&str; 40] = [
    "言う",
    "いう",
    "云う",
    "思う",
    "おもう",
    "考える",
    "答える",
    "叫ぶ",
    "書く",
    "聞く",
    "信じる",
    "感じる",
    "述べる",
    "伝える",
    "申す",
    "申し上げる",
    "呼ぶ",
    "誓う",
    "約束する",
    "尋ねる",
    "説明する",
    "報告する",
    "主張する",
    "言い張る",
    // A report's verbs (と報じた, と判断した).
    "報じる",
    "判断する",
    "概算する",
    "発表する",
    "指摘する",
    "強調する",
    "批判する",
    "推定する",
    "予想する",
    "予測する",
    "推測する",
    "確定する",
    "決定する",
    "確認する",
    "否定する",
    "語る",
];

/// Beyond [`VERBS`], a verb whose first sense says, thinks, judges,
/// expects or finds out (と見込まれている, と断言した, とわかった):
/// and not "with" (新品と交換, 友達と相談) or "when" (押すと開く).
const SAYING: [&str; 50] = [
    "to say",
    "to think",
    "to consider",
    "to believe",
    "to expect",
    "to anticipate",
    "to count on",
    "estimat",
    "assert",
    "declar",
    "judg",
    "conclu",
    "report",
    "announc",
    "to state",
    "statement",
    "to claim",
    "suppos",
    "assum",
    "presum",
    "to guess",
    "suspect",
    "understand",
    "realiz",
    "predict",
    "to call",
    "explain",
    "explanation",
    "comment",
    "to insist",
    "to admit",
    "to deny",
    "conjectur",
    "infer",
    "convict",
    "confiden",
    "to hope",
    "to doubt",
    "criticiz",
    "blame",
    "condemn",
    "persua",
    "indicat",
    "to be aware",
    "to find out",
    "worry",
    // The nouns of する verbs: 期待, 供述.
    "expectation",
    "anticipation",
    "testimony",
    "deposition",
];

/// ものと交換する, ものと違う: "with", not a quote.
const WITH: [&str; 12] = [
    "exchange", "replac", "swap", "compar", "differ", "similar", "resembl", "mix", "combin",
    "match", "marry", "consult",
];

/// Whether the と ending at `end` quotes: a verb of saying, thinking or
/// naming follows it (いいと言う, ケンと呼ぶ, 言われる too: the base is
/// 言う), maybe past adverbs, a 、 and the subject (としばしば言われる,
/// と、私はふと思った). `talk` counts 話す,
/// which may be "with" (友達と話す).
pub(crate) fn quotes_at(chars: &[char], words: &[Word], end: usize, talk: bool) -> bool {
    if end == 0 || chars.get(end - 1) != Some(&'と') {
        return false;
    }
    let quote = Quote::new(chars, words, end, talk);
    quote.reported() || quote.verb_ahead()
}

/// A と ending at `end`, and what comes before it.
struct Quote<'a> {
    chars: &'a [char],
    words: &'a [Word],
    end: usize,
    /// 話す quotes.
    talk: bool,
    /// After a verb, adjective or もの: と can't be "with".
    after_predicate: bool,
    /// ものと見ている, ものと受け止めた: "take it that", any verb quotes.
    after_mono: bool,
}

impl<'a> Quote<'a> {
    fn new(chars: &'a [char], words: &'a [Word], end: usize, talk: bool) -> Self {
        // After a verb or adjective, と can't be "with": 話す quotes too
        // (悪かったと話し), and so does any する verb or 見る right after it
        // (起こったと報道されている, あると見ていた): a report's verbs are too
        // many to list.
        let after_mono = end >= 3 && chars.get(end - 3..end - 1) == Some(&['も', 'の'][..]);
        let after_predicate = after_mono
            || words.iter().any(|w| {
                w.start + w.len + 1 == end
                    && matches!(w.class, Class::Verb | Class::Adjective | Class::Auxiliary)
            });
        Self {
            chars,
            words,
            end,
            talk: talk || after_predicate,
            after_predicate,
            after_mono,
        }
    }

    /// とのこと, との認識 after a predicate; 」などと.
    fn reported(&self) -> bool {
        let end = self.end;
        (self.after_predicate && self.chars.get(end) == Some(&'の'))
            || (end >= 4 && self.chars.get(end - 4..end - 1) == Some(&['」', 'な', 'ど'][..]))
    }

    /// The verb may come past adverbs, a 、 and the subject:
    /// としばしば言われる, と、私はふと思った.
    fn verb_ahead(&self) -> bool {
        // とは思わない: は between the quote and its verb, which is right
        // after it. Else とは defines (幸せとは自分が感じるものだ).
        if self.chars.get(self.end) == Some(&'は') {
            return self.verb_at(self.end + 1);
        }
        let mut at = self.end;
        for _ in 0..5 {
            if self.verb_at(at) {
                return true;
            }
            let Some(next) = self.past(at) else {
                return false;
            };
            at = next;
        }
        self.verb_at(at)
    }

    /// Where the words between the と and its verb go on after `at`: a 、,
    /// とも's も, an adverb, the subject and its particle, or where it was said.
    fn past(&self, at: usize) -> Option<usize> {
        if self.chars.get(at) == Some(&'、') {
            return Some(at + 1);
        }
        // とも報告した: "also" between the quote and its verb.
        if at == self.end && self.chars.get(at) == Some(&'も') {
            return Some(at + 1);
        }
        let w = self.words.iter().find(|w| w.start == at && w.len > 0)?;
        let mut at = at;
        let mut next = self.words.iter().find(|n| n.start == at + w.len);
        // テレビ朝日などは報じた: など between the subject and は.
        if let Some(n) = next
            && n.class == Class::Particle
            && n.base == "など"
            && let Some(after) = self.words.iter().find(|a| a.start == n.start + n.len)
            && after.class == Class::Particle
            && ["は", "が", "も"].contains(&after.base.as_str())
        {
            at += n.len;
            next = Some(after);
        }
        let subject = matches!(w.class, Class::Noun | Class::Unknown)
            && next.is_some_and(|n| {
                n.class == Class::Particle && ["は", "が", "も"].contains(&n.base.as_str())
            });
        // Where it was said: と本記事で主張する (a noun's run, then で).
        let place = matches!(w.class, Class::Noun | Class::Unknown | Class::Prefix)
            && next.is_some_and(|n| {
                matches!(n.class, Class::Noun | Class::Unknown)
                    || (n.class == Class::Particle && n.base == "で")
            });
        if matches!(w.class, Class::Adverb | Class::Prenominal)
            || (place && next.is_some_and(|n| n.class != Class::Particle))
        {
            Some(at + w.len)
        } else if place || subject {
            Some(at + w.len + next.map_or(0, |n| n.len))
        } else {
            None
        }
    }

    /// Whether a verb the と goes with starts at `at`.
    fn verb_at(&self, at: usize) -> bool {
        self.words
            .iter()
            .any(|w| w.start == at && self.quoting(w, at))
            || self.stem_at(at)
    }

    /// Whether `w`, at `at`, is a verb the と goes with.
    fn quoting(&self, w: &Word, at: usize) -> bool {
        let base = suru_base(w);
        let verb = w.class == Class::Verb || w.reasons.contains(Reason::SuruStem);
        VERBS.contains(&base.as_ref())
            || (self.talk && base == "話す")
            || (at == self.end && verb && self.any_verb_quotes(w))
            || ((at == self.end || self.chars.get(self.end) == Some(&'も')) && verb && says(w))
    }

    /// Right after the と, a verb that quotes for what the と follows: a
    /// する verb or 見る after a predicate, any verb after もの but "with"
    /// ones; 見られる "taken to be" after anything.
    fn any_verb_quotes(&self, w: &Word) -> bool {
        (self.after_predicate
            && (w.reasons.contains(Reason::SuruStem) || w.base == "見る" || self.after_mono)
            && !(self.after_mono && with(w)))
            // 乗員と見られる "taken to be": 見る's passive.
            || (["見る", "みる"].contains(&w.base.as_str()) && w.reasons.contains(Reason::Passive))
    }

    /// A verb's stem ending its clause: と考え、, と思い、.
    fn stem_at(&self, at: usize) -> bool {
        self.words.iter().any(|w| {
            w.start == at
                && (["考え", "思い", "述べ"].contains(&w.base.as_str())
                    || (self.talk && w.base == "話し"))
                && self.chars.get(at + w.len) == Some(&'、')
        })
    }
}

/// The word's base, with する after a noun read as a する verb's stem:
/// 主張している reads as the noun 主張 and its する.
fn suru_base(w: &Word) -> Cow<'_, str> {
    if w.reasons.contains(Reason::SuruStem) && !w.base.ends_with("する") {
        Cow::Owned(format!("{}する", w.base))
    } else {
        Cow::Borrowed(&w.base)
    }
}

/// Whether the first sense of `w` says or thinks, and isn't "regard (as)"
/// (人格者とみなす: there と is the particle).
fn says(w: &Word) -> bool {
    w.entry.is_some_and(|e| {
        e.senses.iter().take(1).any(|sense| {
            // One pass: a gloss saying it, and none "regard (as)".
            let (mut saying, mut as_) = (false, false);
            for g in sense.glosses.iter() {
                let g = g.text.as_str().to_lowercase();
                as_ |= g.contains("(as)") || g.contains("(to be)");
                saying |= SAYING.iter().any(|k| g.contains(k));
            }
            saying && !as_
        })
    })
}

/// Whether the first gloss of `w` is a "with" verb (交換する, 違う).
fn with(w: &Word) -> bool {
    w.entry.is_some_and(|e| first_gloss_has(e, &WITH))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the と ending at `end` in `sentence` quotes.
    fn quotes(sentence: &str, end: usize, talk: bool) -> bool {
        let words = crate::tests::dict_words(sentence);
        let chars: Vec<char> = sentence.chars().collect();
        quotes_at(&chars, &words, end, talk)
    }

    #[test]
    fn a_to_before_a_verb_of_saying_quotes() {
        assert!(quotes("本と言う", 2, false));
        assert!(quotes("本と思う", 2, false));
        // Past a 、 and the subject: と、彼女は思う.
        assert!(quotes("本と、彼女は思う", 2, false));
        // とは思う, right before the verb only.
        assert!(quotes("本とは思う", 2, false));
        assert!(!quotes("本とは彼女が思う", 2, false));
        // とも思う: "also".
        assert!(quotes("本とも思う", 2, false));
    }

    #[test]
    fn a_to_before_another_verb_doesnt_quote() {
        assert!(!quotes("本と食べる", 2, false));
        assert!(!quotes("本と行く", 2, false));
        // No と there, or nothing before it.
        assert!(!quotes("本を言う", 2, false));
        assert!(!quotes("と言う", 0, false));
    }

    #[test]
    fn a_report_after_a_predicate_quotes() {
        // とのこと after a verb.
        assert!(quotes("食べるとの本", 4, false));
        assert!(!quotes("本との本", 2, false));
        // 」などと.
        assert!(quotes("」などと本", 4, false));
    }

    #[test]
    fn a_suru_nouns_base_takes_suru() {
        let words = crate::tests::dict_words("交換する");
        let swap = words.iter().find(|w| w.base.starts_with("交換")).unwrap();
        assert_eq!(suru_base(swap), "交換する");
        let eat = crate::tests::dict_words("食べる");
        assert_eq!(suru_base(&eat[0]), "食べる");
    }

    #[test]
    fn saying_and_with_read_the_first_gloss() {
        let think = crate::tests::dict_words("思う");
        assert!(says(&think[0]) && !with(&think[0]));
        let swap = crate::tests::dict_words("交換");
        assert!(with(&swap[0]) && !says(&swap[0]));
    }
}
