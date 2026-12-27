//! An example with its grammar point blanked, for training: the answer
//! typed in the blank, put back in the sentence and read against it.

use super::{Example, Gaps, GrammarEntry, Misuse, Span, Verdict, plain};
use crate::platform::SentenceWord;

/// An example cut at its mark: `before` + `mark` + `after`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blank {
    pub before: String,
    pub mark: String,
    pub after: String,
}

/// What a typed answer is worth in training.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlankVerdict {
    /// The sentence's own words, or another answer known to be right.
    Right,
    /// The point is there, in other words than the sentence's.
    RightPoint,
    /// The point is there, in a whole sentence that lacks some of the
    /// reference's words or gives them other particles: a rewording or a
    /// mistake, for the user to say.
    Differs(Gaps),
    /// The point is there, but not in the form the English asks for: a free
    /// retry.
    Slip(Slip),
    /// The point is there, with this left by a typing slip (もあ for も): a
    /// free retry.
    Stray(String),
    /// The point is there, in a sentence it can't be in; the pattern to
    /// use there instead, if any. A free retry.
    Misused(Misuse, Option<String>),
    /// The word the blank hides with the point is the matter: a free retry.
    Word(WordSlip),
    /// A related point (its pattern): a free retry.
    Close(String),
    /// Not the point; the patterns of the ones used instead, if any.
    Wrong(Vec<String>),
    /// Nothing can check it: the user judges.
    Unchecked,
}

/// How an answer's form differs from the sentence's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slip {
    /// です where the sentence is negative (じゃない).
    NeedsNegative,
    /// The other way round.
    NotNegative,
    /// べきだ where the sentence is past (べきだった).
    NeedsPast,
    /// The other way round.
    NotPast,
}

/// What is wrong with the word before the point ([`BlankWord`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordSlip {
    /// Only the point was typed (すぎた for 飲みすぎた), or another word.
    Missing,
    /// Not in the form the point goes after (飲むすぎた).
    Form,
}

/// The word an example's point changes the form of, hidden with it: 飲み of
/// 昨日は飲み{すぎた}, the blank being 昨日は＿＿ (飲む).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlankWord {
    /// Its dictionary form, shown.
    pub base: String,
    /// As the sentence has it.
    pub stem: String,
    /// The blank that hides it too.
    pub blank: Blank,
}

impl BlankWord {
    /// `None` when the point leaves the word before it as it is.
    pub fn of(example: &Example) -> Option<Self> {
        let narrow = Blank::of(example)?;
        let stem = grammar_core::stem_before(&example.word, &narrow.before)?;
        Some(Self {
            base: example.word.clone(),
            stem: stem.to_owned(),
            blank: Blank {
                before: narrow.before.strip_suffix(stem)?.to_owned(),
                mark: format!("{stem}{}", narrow.mark),
                after: narrow.after,
            },
        })
    }

    /// The word's stem in kana (のみ), given the words of `base`: an answer
    /// may be typed without its kanji.
    fn kana_stem(&self, words: &[SentenceWord]) -> String {
        words.iter().fold(self.stem.clone(), |stem, w| {
            let (kanji, kana) = (w.entry.headword(), w.entry.primary_reading());
            if kanji == "来る" {
                // こない, こられる, こよう; くれば; きた.
                let next = stem.split_once('来').map_or("", |(_, rest)| rest);
                let mark = self.blank.mark.strip_prefix(&self.stem).unwrap_or_default();
                let sound = match next.chars().chain(mark.chars()).next() {
                    Some('な' | 'ら' | 'さ' | 'ず' | 'ざ' | 'ぬ' | 'よ' | 'へ') => "こ",
                    Some('れ') => "く",
                    _ => "き",
                };
                return stem.replacen('来', sound, 1);
            }
            let same = kanji
                .chars()
                .rev()
                .zip(kana.chars().rev())
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len_utf8())
                .sum::<usize>();
            match (
                kanji.get(..kanji.len() - same),
                kana.get(..kana.len() - same),
            ) {
                (Some(k), Some(r)) if !k.is_empty() => stem.replacen(k, r, 1),
                _ => stem,
            }
        })
    }

    /// What `fitted` has after the word in its right form, given the words
    /// of `base`: すぎた of 飲みすぎた or のみすぎた.
    pub fn rest<'a>(&self, fitted: &'a str, words: &[SentenceWord]) -> Option<&'a str> {
        fitted
            .strip_prefix(self.stem.as_str())
            .or_else(|| fitted.strip_prefix(self.kana_stem(words).as_str()))
    }

    /// What `fitted` has after the word left in its dictionary form: すぎる
    /// of 高いすぎる. `None` when the sentence has that form too, the point
    /// holding its end (帰{ることがある}).
    pub fn after_base<'a>(&self, fitted: &'a str, words: &[SentenceWord]) -> Option<&'a str> {
        if self.blank.mark.starts_with(self.base.as_str()) {
            return None;
        }
        let kana: String = words.iter().map(|w| w.entry.primary_reading()).collect();
        fitted.strip_prefix(self.base.as_str()).or_else(|| {
            fitted
                .strip_prefix(kana.as_str())
                .filter(|_| !kana.is_empty())
        })
    }

    /// Whether the point goes after the dictionary form as well: べき of
    /// すべき, するべき.
    pub fn takes_base(&self) -> bool {
        self.blank
            .mark
            .strip_prefix(self.stem.as_str())
            .is_some_and(|mark| mark.starts_with('べ'))
    }

    /// Whether `fitted` starts with the word in any form (飲むすぎた).
    pub fn has_word(&self, fitted: &str, words: &[SentenceWord]) -> bool {
        let root = |s: &str| {
            let mut chars = s.chars();
            chars.next_back();
            chars.as_str().to_owned()
        };
        let kana: String = words.iter().map(|w| w.entry.primary_reading()).collect();
        [root(&self.base), root(&kana)]
            .iter()
            .any(|r| !r.is_empty() && fitted.starts_with(r.as_str()))
    }

    /// Whether `fitted` ends with the sentence's own words for the point.
    pub fn ends_with_point(&self, fitted: &str) -> bool {
        self.blank
            .mark
            .strip_prefix(self.stem.as_str())
            .is_some_and(|mark| fitted.ends_with(squeeze(mark).as_str()))
    }
}

/// Whether `text` holds a negative ending.
fn negative(text: &str) -> bool {
    ["ない", "なく", "なかっ", "なけれ", "ません"]
        .iter()
        .any(|n| text.contains(n))
}

fn past(text: &str) -> bool {
    text.ends_with('た')
}

/// The form `fitted` has and `mark` hasn't, or the other way round, in an
/// answer that has the point. A point whose own pattern is negative
/// (かもしれない, short かも) or past (たことがある's た) says nothing of
/// the sentence's form, so it is left alone.
pub fn form_slip(pattern: &str, mark: &str, fitted: &str) -> Option<Slip> {
    if !negative(pattern) {
        match (negative(mark), negative(fitted)) {
            (true, false) => return Some(Slip::NeedsNegative),
            (false, true) => return Some(Slip::NotNegative),
            _ => {}
        }
    }
    if !pattern.contains('た') {
        match (past(mark), past(fitted)) {
            (true, false) => return Some(Slip::NeedsPast),
            (false, true) => return Some(Slip::NotPast),
            _ => {}
        }
    }
    None
}

/// Overlap with the sentence that is dropped only when at least this long:
/// a single repeated kana can be the answer's own.
const MIN_OVERLAP: usize = 2;

fn squeeze(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '。' | '．'))
        .collect()
}

impl Blank {
    /// `None` when the example marks nothing.
    pub fn of(example: &Example) -> Option<Self> {
        let at = example
            .ja
            .iter()
            .position(|s| matches!(s, Span::Highlight { .. }))?;
        let (before, rest) = example.ja.split_at(at);
        let (mark, after) = rest.split_first()?;
        Some(Self {
            before: plain(before),
            mark: mark.text().to_owned(),
            after: plain(after),
        })
    }

    /// The sentence with `answer` in the blank.
    pub fn fill(&self, answer: &str) -> String {
        format!("{}{answer}{}", self.before, self.after)
    }

    /// `answer` as the blank takes it: without the words around the blank
    /// when they were typed too (見ながら歩く for 見＿＿歩く), up to the
    /// whole sentence.
    pub fn fit(&self, answer: &str) -> String {
        let typed = squeeze(answer);
        let mark = squeeze(&self.mark);
        if typed == mark {
            return self.mark.clone();
        }
        let before: Vec<char> = squeeze(&self.before).chars().collect();
        let after: Vec<char> = squeeze(&self.after).chars().collect();
        let chars: Vec<char> = typed.chars().collect();
        // "wa" for は: romaji writes the sound.
        if crate::romaji::sound(&typed) == crate::romaji::sound(&mark) {
            return self.mark.clone();
        }
        // The longest run of the answer that repeats the text beside the blank.
        let head = (1..=chars.len().min(before.len()))
            .rev()
            .find(|&n| before.ends_with(chars.get(..n).unwrap_or_default()))
            .unwrap_or(0);
        let tail = (1..=chars.len().min(after.len()))
            .rev()
            .find(|&n| after.starts_with(chars.get(chars.len() - n..).unwrap_or_default()))
            .unwrap_or(0);
        let cut = |head: usize, tail: usize| -> Option<String> {
            let end = chars.len().checked_sub(tail)?;
            let kept = chars.get(head..end)?;
            (!kept.is_empty()).then(|| kept.iter().collect())
        };
        // Any cut that gives the sentence's own words is the one meant.
        for (h, t) in [(head, 0), (0, tail), (head, tail)] {
            if cut(h, t).as_deref() == Some(mark.as_str()) {
                return self.mark.clone();
            }
        }
        let long = |n: usize| if n >= MIN_OVERLAP { n } else { 0 };
        cut(long(head), long(tail)).unwrap_or(typed)
    }

    /// The kana typed in excess when `fitted` is the sentence's own words
    /// and one more (もあ for も). Not one that can be meant: a particle
    /// (にも for も, のは for の) or a polite お; the same kana twice (をを) can't.
    pub fn extra_kana(&self, fitted: &str) -> Option<String> {
        const BEFORE: &str = "にでとへをがはものおご";
        const AFTER: &str = "はもよねかさなのとにでがを";
        let (typed, mark) = (squeeze(fitted), squeeze(&self.mark));
        let one = |rest: &str, beside: Option<char>, meant: &str| {
            let mut chars = rest.chars();
            let c = chars.next()?;
            let meant = meant.contains(c) && beside != Some(c);
            (chars.next().is_none() && japanese_utils::is_hiragana(c) && !meant)
                .then(|| c.to_string())
        };
        typed
            .strip_prefix(mark.as_str())
            .and_then(|rest| one(rest, mark.chars().last(), AFTER))
            .or_else(|| {
                typed
                    .strip_suffix(mark.as_str())
                    .and_then(|rest| one(rest, mark.chars().next(), BEFORE))
            })
    }

    /// Whether the filled sentence is the example's or one of its `also`.
    pub fn matches(&self, fitted: &str, example: &Example) -> bool {
        let filled = squeeze(&self.fill(fitted));
        filled == squeeze(&plain(&example.ja)) || example.also.iter().any(|a| squeeze(a) == filled)
    }

    /// The word the blank hides whole, in its dictionary form (来る for
    /// ここに＿＿。, 来い): for a point that is a word's form, the sentence
    /// alone doesn't say which word to put in that form. `None` for the
    /// other points, whose words are the answer.
    pub fn base_word(&self, point: &GrammarEntry, words: &[SentenceWord]) -> Option<String> {
        if point.check == super::AnswerCheck::Forms && point.reads.is_empty() {
            return None;
        }
        let start = self.before.chars().count();
        let w = words.iter().find(|w| w.start == start)?;
        let base = if self.mark.chars().any(japanese_utils::is_kanji) {
            w.entry.headword()
        } else {
            w.entry.primary_reading()
        };
        (base != self.mark).then(|| base.to_owned())
    }
}

/// The verdict on a filled sentence (`filled`), given the check's verdict on
/// the sentence with nothing in the blank (`empty`): what is found without
/// the answer isn't the answer's (the は of 彼は in 彼は本＿＿読む).
pub fn blank_verdict(filled: Verdict, empty: &Verdict) -> BlankVerdict {
    match (filled, empty) {
        (Verdict::Misused { .. }, Verdict::Misused { .. }) => BlankVerdict::Wrong(Vec::new()),
        (Verdict::Misused { why, instead }, _) => {
            BlankVerdict::Misused(why, instead.map(|r| r.pattern))
        }
        (Verdict::SelfGraded, _) => BlankVerdict::Unchecked,
        (Verdict::Accepted, Verdict::Accepted) => BlankVerdict::Wrong(Vec::new()),
        (Verdict::Accepted, _) => BlankVerdict::RightPoint,
        (Verdict::Close { related }, Verdict::Close { related: r }) if related.id == r.id => {
            BlankVerdict::Wrong(Vec::new())
        }
        (Verdict::Close { related }, _) => BlankVerdict::Close(related.pattern),
        (Verdict::Other { found }, empty) => {
            let there = match empty {
                Verdict::Other { found } => found.as_slice(),
                _ => &[],
            };
            BlankVerdict::Wrong(
                found
                    .into_iter()
                    .filter(|f| !there.iter().any(|t| t.id == f.id))
                    .map(|f| f.pattern)
                    .collect(),
            )
        }
        (Verdict::NotFound, _) => BlankVerdict::Wrong(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammar_core::types::parse_marked;
    use grammar_core::{PointId, Related};

    fn example(ja: &str) -> Example {
        Example {
            ja: parse_marked(ja).unwrap(),
            ..Example::default()
        }
    }

    #[test]
    fn the_blank_is_the_mark() {
        let b = Blank::of(&example("スマホを見{ながら}歩く。")).unwrap();
        assert_eq!(
            (b.before.as_str(), b.mark.as_str(), b.after.as_str()),
            ("スマホを見", "ながら", "歩く。")
        );
        assert_eq!(b.fill("つつ"), "スマホを見つつ歩く。");
        // At either end of the sentence.
        let b = Blank::of(&example("{いわゆる}紳士だ")).unwrap();
        assert_eq!(b.before, "");
        assert!(Blank::of(&Example::default()).is_none());
    }

    #[test]
    fn words_around_the_blank_may_be_typed_too() {
        let b = Blank::of(&example("スマホを見{ながら}歩く。")).unwrap();
        for a in [
            "ながら",
            " ながら。",
            "見ながら",
            "ながら歩く",
            "スマホを見ながら歩く",
        ] {
            assert_eq!(b.fit(a), "ながら", "{a}");
        }
        assert_eq!(b.fit("スマホを見つつ歩く"), "つつ");
        assert_eq!(b.fit("つつ"), "つつ");
        // は typed as it sounds.
        let wa = Blank::of(&example("私{は}学生です。")).unwrap();
        assert_eq!(wa.fit("わ"), "は");
        // Only the sentence's own text: nothing to cut down to.
        assert_eq!(b.fit("歩く"), "歩く");
        assert_eq!(b.fit(""), "");
        // One repeated kana is the answer's own.
        let b = Blank::of(&example("本に{関して}話す。")).unwrap();
        assert_eq!(b.fit("につき"), "につき");
    }

    #[test]
    fn the_word_the_point_changes_is_hidden_too() {
        let word = |ja: &str, word: &str| {
            BlankWord::of(&Example {
                word: word.into(),
                ..example(ja)
            })
        };
        let entry = |kanji: &str, kana: &str| SentenceWord {
            start: 0,
            len: kanji.chars().count(),
            reasons: None,
            entry: jmdict_types::WordEntry {
                classes: 0,
                kanji_forms: vec![jmdict_types::KanjiElement::from_text(kanji)],
                reading_forms: vec![jmdict_types::ReadingElement::from_reading(kana)],
                sequence: 0,
                senses: vec![],
            },
        };
        let w = word("昨日は飲み{すぎた}。", "飲む").unwrap();
        assert_eq!(
            (w.blank.before.as_str(), w.blank.mark.as_str()),
            ("昨日は", "飲みすぎた")
        );
        let nomu = [entry("飲む", "のむ")];
        for (typed, rest) in [
            ("飲みすぎた", Some("すぎた")),
            ("のみすぎました", Some("すぎました")),
            ("すぎた", None),
            ("飲むすぎた", None),
            ("食べすぎた", None),
        ] {
            assert_eq!(w.rest(typed, &nomu), rest, "{typed}");
        }
        assert!(w.has_word("飲むすぎた", &nomu) && w.has_word("のむすぎた", &nomu));
        assert!(!w.has_word("すぎた", &nomu));
        assert!(w.ends_with_point("飲むすぎた") && !w.ends_with_point("飲んだ"));

        let w = word("これは高{すぎる}。", "高い").unwrap();
        let takai = [entry("高い", "たかい")];
        assert_eq!(w.after_base("高いすぎる", &takai), Some("すぎる"));
        assert_eq!(w.after_base("たかいすぎる", &takai), Some("すぎる"));
        assert_eq!(w.after_base("高すぎる", &takai), None);
        assert!(!w.takes_base());
        let w = word("時々歩いて帰{ることがある}。", "帰る").unwrap();
        assert_eq!(w.after_base("帰ることがあります", &[]), None);
        let w = word("すぐにす{べき}だ。", "する").unwrap();
        assert_eq!(w.after_base("するべき", &[]), Some("べき"));
        assert!(w.takes_base());

        let kuru = [entry("来る", "くる")];
        let w = word("明日は来{なくてもいい}。", "来る").unwrap();
        assert_eq!(w.rest("こなくてもいい", &kuru), Some("なくてもいい"));
        let w = word("日本に来{てから}", "来る").unwrap();
        assert_eq!(w.rest("きてから", &kuru), Some("てから"));

        assert_eq!(word("駅{から}歩く", ""), None);
    }

    #[test]
    fn a_kana_too_many_is_seen_unless_it_can_be_meant() {
        let b = Blank::of(&example("去年は京都に{も}行きました。")).unwrap();
        for (typed, extra) in [
            ("もあ", Some("あ")),
            ("けも", Some("け")),
            ("も", None),
            ("でも", None),
            ("もも", Some("も")),
            ("もね", None),
            ("もあい", None),
            ("は", None),
        ] {
            assert_eq!(b.extra_kana(typed).as_deref(), extra, "{typed}");
        }
    }

    #[test]
    fn a_right_point_in_the_wrong_form_is_a_slip() {
        let slip = form_slip;
        assert_eq!(slip("です", "じゃない", "です"), Some(Slip::NeedsNegative));
        assert_eq!(
            slip("です", "だ", "ではありません"),
            Some(Slip::NotNegative)
        );
        assert_eq!(
            slip("べきだ", "べきだった", "べきだ"),
            Some(Slip::NeedsPast)
        );
        assert_eq!(
            slip("べきだ", "べきです", "べきでした"),
            Some(Slip::NotPast)
        );
        assert_eq!(slip("です", "だ", "です"), None);
        assert_eq!(slip("かもしれない", "かもしれない", "かも"), None);
    }

    #[test]
    fn another_known_answer_matches() {
        let e = Example {
            also: vec!["スマホを見つつ歩く。".into()],
            ..example("スマホを見{ながら}歩く。")
        };
        let b = Blank::of(&e).unwrap();
        assert!(b.matches("ながら", &e));
        assert!(b.matches("つつ", &e));
        assert!(!b.matches("まま", &e));
    }

    #[test]
    fn what_the_sentence_already_has_is_not_the_answers() {
        let r = |id, pattern: &str| Related {
            id,
            pattern: pattern.into(),
        };
        let (a, b) = (r(PointId::ToShite, "として"), r(PointId::Kakeru, "かける"));
        use BlankVerdict as B;
        assert_eq!(
            blank_verdict(Verdict::Accepted, &Verdict::NotFound),
            B::RightPoint
        );
        assert_eq!(
            blank_verdict(Verdict::Accepted, &Verdict::Accepted),
            B::Wrong(vec![])
        );
        let close = |r: &Related| Verdict::Close { related: r.clone() };
        assert_eq!(
            blank_verdict(close(&a), &Verdict::NotFound),
            B::Close("として".into())
        );
        assert_eq!(blank_verdict(close(&a), &close(&a)), B::Wrong(vec![]));
        assert_eq!(
            blank_verdict(close(&a), &close(&b)),
            B::Close("として".into())
        );
        assert_eq!(
            blank_verdict(
                Verdict::Other {
                    found: vec![a.clone(), b.clone()]
                },
                &Verdict::Other { found: vec![a] }
            ),
            B::Wrong(vec!["かける".into()])
        );
        assert_eq!(
            blank_verdict(Verdict::SelfGraded, &Verdict::SelfGraded),
            B::Unchecked
        );
    }
}
