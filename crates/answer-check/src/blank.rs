//! An example with its grammar point blanked, for training: the answer
//! typed in the blank, put back in the sentence and read against it.

use super::{Example, Gaps, GrammarEntry, Misuse, Span, Verdict, plain};
use jmdict_types::WordEntry;
use yomeru_api::SentenceWord;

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

impl BlankVerdict {
    /// Whether the answer uses the point, whatever else is wrong with it.
    pub fn has_point(&self) -> bool {
        !matches!(self, Self::Wrong(_) | Self::Close(_) | Self::Unchecked)
    }

    /// Whether the question stays open for a free retry.
    pub fn asks_again(&self) -> bool {
        matches!(
            self,
            Self::Close(_) | Self::Slip(_) | Self::Stray(_) | Self::Misused(..) | Self::Word(_)
        )
    }

    /// Whether the same answer checked again is taken: the check can be
    /// mistaken there. Not the point alone, or another point.
    pub fn can_be_kept(&self) -> bool {
        self.asks_again() && !matches!(self, Self::Close(_) | Self::Word(WordSlip::Missing))
    }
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
    /// Only the point was typed (すぎた for 飲みすぎた).
    Missing,
    /// The point after another word (食べすぎた).
    Other,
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

    /// The dictionary form of each of `words`, the words of `base`, as `base`
    /// writes it: what to look up for [`Self::spellings`], since one
    /// spelling can be several words (入る: はいる, いる).
    pub fn base_forms(&self, words: &[SentenceWord]) -> Vec<String> {
        words
            .iter()
            .map(|w| {
                let surface = slice(&self.base, w.start, w.len);
                written_form(&w.entry, &surface).map_or(surface, |(form, _)| form)
            })
            .collect()
    }

    /// Every way to write the word: in kanji or kana, by each reading.
    /// `words` are those of `base`, and `entries` what each of
    /// [`Self::base_forms`] looks up.
    pub fn spellings(&self, words: &[SentenceWord], entries: &[Vec<WordEntry>]) -> Vec<Spelling> {
        let mut bases = vec![String::new()];
        let mut at = 0;
        for (i, w) in words.iter().enumerate() {
            let surface = slice(&self.base, w.start, w.len);
            let mut ways = vec![surface.clone()];
            for e in std::iter::once(&w.entry).chain(entries.get(i).into_iter().flatten()) {
                for way in rewritten(e, &surface) {
                    if !ways.contains(&way) {
                        ways.push(way);
                    }
                }
            }
            let between = slice(&self.base, at, w.start.saturating_sub(at));
            at = w.start + w.len;
            bases = bases
                .iter()
                .flat_map(|b| ways.iter().map(move |way| (b, way)))
                .map(|(b, way)| format!("{b}{between}{way}"))
                .take(MAX_SPELLINGS)
                .collect();
        }
        let rest = slice(&self.base, at, usize::MAX);
        let kuru = self.is_kuru(words);
        let mut out = vec![Spelling {
            base: self.base.clone(),
            stem: self.stem.clone(),
        }];
        for b in bases {
            for s in self.spelled(&format!("{b}{rest}"), kuru) {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        out
    }

    /// Whether the word ends in 来る, not 出来る nor つくる.
    fn is_kuru(&self, words: &[SentenceWord]) -> bool {
        ends_in_kuru(&self.base)
            || self.base.ends_with("くる")
                && words.last().is_some_and(|w| {
                    w.entry
                        .kanji_forms
                        .iter()
                        .any(|k| ends_in_kuru(k.text.as_str()))
                })
    }

    /// `base`, another way to write the word, with its stem.
    fn spelled(&self, base: &str, kuru: bool) -> Vec<Spelling> {
        if kuru {
            // 来 is き, こ or く by what follows, in either spelling.
            let stem: Vec<char> = self.stem.chars().collect();
            let at = self.base.chars().count().saturating_sub(2);
            let (Some(&c), Some(head)) = (
                stem.get(at),
                base.strip_suffix("来る")
                    .or_else(|| base.strip_suffix("くる")),
            ) else {
                return Vec::new();
            };
            let tail: String = stem.iter().skip(at + 1).collect();
            let sound = if c == '来' {
                kuru_sound(&format!("{tail}{}", self.point()))
            } else {
                c
            };
            return [("来る", '来'), ("くる", sound)]
                .map(|(end, c)| Spelling {
                    base: format!("{head}{end}"),
                    stem: format!("{head}{c}{tail}"),
                })
                .to_vec();
        }
        // いい's forms are よい's.
        if self.base == "いい" {
            return ["よ", "良"]
                .iter()
                .filter_map(|y| {
                    Some(Spelling {
                        base: format!("{y}い"),
                        stem: format!("{y}{}", self.stem.strip_prefix('よ')?),
                    })
                })
                .collect();
        }
        let shared = shared_bytes(&self.base, &self.stem);
        let (Some(ending), Some(own)) = (self.base.get(shared..), self.stem.get(shared..)) else {
            return Vec::new();
        };
        base.strip_suffix(ending)
            .map(|root| Spelling {
                base: base.to_owned(),
                stem: format!("{root}{own}"),
            })
            .into_iter()
            .collect()
    }

    /// The sentence's own words for the point, after the word: すぎた.
    pub fn point(&self) -> &str {
        self.blank
            .mark
            .strip_prefix(self.stem.as_str())
            .unwrap_or_default()
    }

    /// What `fitted` can have after the word in its right form, after the
    /// longest stem first: すぎた of 飲みすぎた or のみすぎた.
    pub fn rests<'a>(&self, fitted: &'a str, spellings: &[Spelling]) -> Vec<&'a str> {
        let mut out: Vec<&str> = spellings
            .iter()
            .filter_map(|s| fitted.strip_prefix(s.stem.as_str()))
            .collect();
        out.sort_by_key(|r| r.len());
        out.dedup();
        out
    }

    /// What `fitted` has after the word left in its dictionary form: すぎる
    /// of 高いすぎる. `None` when the sentence has that form too, the point
    /// holding its end (帰{ることがある}).
    pub fn after_base<'a>(&self, fitted: &'a str, spellings: &[Spelling]) -> Option<&'a str> {
        if self.blank.mark.starts_with(self.base.as_str()) {
            return None;
        }
        spellings
            .iter()
            .filter_map(|s| fitted.strip_prefix(s.base.as_str()))
            .min_by_key(|r| r.len())
    }

    /// Whether the point goes after the dictionary form as well: べき of
    /// すべき, するべき.
    pub fn takes_base(&self) -> bool {
        self.point().starts_with('べ')
    }

    /// Whether `fitted` starts with the word in any form (飲むすぎた).
    pub fn has_word(&self, fitted: &str, spellings: &[Spelling]) -> bool {
        let kuru = spellings.iter().any(|s| ends_in_kuru(&s.base));
        spellings.iter().any(|s| {
            // し, せ, さ of する and き, こ of くる share no start with it.
            let irregular = match s.base.strip_suffix("する") {
                Some(root) => Some((root, "すしさせ")),
                None if kuru => s.base.strip_suffix("くる").map(|root| (root, "くきこ")),
                None => None,
            };
            if let Some((root, starts)) = irregular {
                return fitted
                    .strip_prefix(root)
                    .is_some_and(|r| r.starts_with(|c| starts.contains(c)));
            }
            let mut root = s.base.chars();
            root.next_back();
            let root = root.as_str();
            !root.is_empty() && fitted.starts_with(root)
        })
    }

    /// Whether `fitted` is the point with no word before it: すぎた or
    /// すぎました, not 安すぎた.
    pub fn is_bare_point(&self, fitted: &str) -> bool {
        self.point().chars().next() == fitted.chars().next()
    }

    /// Whether `fitted` ends with the sentence's own words for the point.
    pub fn ends_with_point(&self, fitted: &str) -> bool {
        let point = squeeze(self.point());
        !point.is_empty() && fitted.ends_with(point.as_str())
    }
}

/// One way to write a [`BlankWord`]: 飲む and 飲み, or のむ and のみ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spelling {
    pub base: String,
    pub stem: String,
}

/// The most ways to write a word that are tried.
const MAX_SPELLINGS: usize = 64;

/// `len` chars of `s` from char `start`.
fn slice(s: &str, start: usize, len: usize) -> String {
    s.chars().skip(start).take(len).collect()
}

/// How many bytes `a` and `b` share from their start.
fn shared_bytes(a: &str, b: &str) -> usize {
    a.chars()
        .zip(b.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum()
}

/// The spelling of `entry` that `surface` is written with, and the bytes
/// they share: 起こす and 起こ for 起こされる.
fn written_form(entry: &WordEntry, surface: &str) -> Option<(String, usize)> {
    let kanji = entry.kanji_forms.iter().map(|k| k.text.as_str());
    let kana = entry.reading_forms.iter().map(|r| r.text.as_str());
    kanji
        .chain(kana)
        .map(|f| (f, shared_bytes(f, surface)))
        // All but the ending is there: 飲む in 飲める, not 飲み物.
        .filter(|(f, n)| *n > 0 && f.get(*n..).is_some_and(|end| end.chars().count() <= 1))
        .max_by_key(|(_, n)| *n)
        .map(|(f, n)| (f.to_owned(), n))
}

/// `surface`, conjugated from `entry` or with する after it, in the
/// entry's other spellings: おこされる for 起こされる.
fn rewritten(entry: &WordEntry, surface: &str) -> Vec<String> {
    let Some((form, shared)) = written_form(entry, surface) else {
        return Vec::new();
    };
    let (Some(ending), Some(tail)) = (form.get(shared..), surface.get(shared..)) else {
        return Vec::new();
    };
    let kuru = ends_in_kuru(&form) && !ending.is_empty();
    let kanji = entry.kanji_forms.iter().map(|k| k.text.as_str());
    let kana = entry.reading_forms.iter().map(|r| r.text.as_str());
    kanji
        .chain(kana)
        .filter_map(|f| f.strip_suffix(ending))
        .map(|root| match root.strip_suffix('く').filter(|_| kuru) {
            Some(head) => format!("{head}{}{tail}", kuru_sound(tail)),
            None => format!("{root}{tail}"),
        })
        .collect()
}

/// Whether `word` ends in 来る, the verb: not 出来る.
fn ends_in_kuru(word: &str) -> bool {
    word.ends_with("来る") && !word.ends_with("出来る")
}

/// How 来 sounds before `next`: こ of こない, く of くれば, or き.
fn kuru_sound(next: &str) -> char {
    const KO: [&str; 19] = [
        "ない", "なく", "なか", "なけ", "なき", "なあ", "られ", "れ", "させ", "さす", "ず", "ざ",
        "ぬ", "ん", "へん", "よう", "い", "まい", "ねば",
    ];
    // きようがない, きようによって: the stem and 様, not the volitional.
    let manner = ["ようがな", "ようがあ", "ようによ"];
    if next.starts_with("れば") {
        'く'
    } else if manner.iter().any(|m| next.starts_with(m)) {
        'き'
    } else if KO.iter().any(|k| next.starts_with(k)) {
        'こ'
    } else {
        'き'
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
        if japanese_utils::romaji::sound(&typed) == japanese_utils::romaji::sound(&mark) {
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
            BlankVerdict::Misused(why, instead.map(|r| r.name().to_owned()))
        }
        (Verdict::SelfGraded, _) => BlankVerdict::Unchecked,
        (Verdict::Accepted, Verdict::Accepted) => BlankVerdict::Wrong(Vec::new()),
        (Verdict::Accepted, _) => BlankVerdict::RightPoint,
        (Verdict::Close { related }, Verdict::Close { related: r }) if related.id == r.id => {
            BlankVerdict::Wrong(Vec::new())
        }
        (Verdict::Close { related }, _) => BlankVerdict::Close(related.name().to_owned()),
        (Verdict::Other { found }, empty) => {
            let there = match empty {
                Verdict::Other { found } => found.as_slice(),
                _ => &[],
            };
            BlankVerdict::Wrong(
                found
                    .into_iter()
                    .filter(|f| !there.iter().any(|t| t.id == f.id))
                    .map(|f| f.name().to_owned())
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
        let entry = |kanji: &[&str], kana: &str| jmdict_types::WordEntry {
            classes: 0,
            kanji_forms: kanji
                .iter()
                .map(|k| jmdict_types::KanjiElement::from_text(*k))
                .collect(),
            reading_forms: vec![jmdict_types::ReadingElement::from_reading(kana)],
            sequence: 0,
            senses: vec![],
        };
        // The spellings of the word, itself the one word of its base.
        let ways = |w: &BlankWord, e: jmdict_types::WordEntry, more: Vec<_>| {
            let word = SentenceWord {
                start: 0,
                len: w.base.chars().count(),
                reasons: None,
                entry: e,
            };
            w.spellings(&[word], &[more])
        };
        let w = word("昨日は飲み{すぎた}。", "飲む").unwrap();
        assert_eq!(
            (w.blank.before.as_str(), w.blank.mark.as_str()),
            ("昨日は", "飲みすぎた")
        );
        let nomu = ways(&w, entry(&["飲む"], "のむ"), vec![]);
        for (typed, rest) in [
            ("飲みすぎた", Some("すぎた")),
            ("のみすぎました", Some("すぎました")),
            ("すぎた", None),
            ("飲むすぎた", None),
            ("食べすぎた", None),
        ] {
            assert_eq!(w.rests(typed, &nomu).first().copied(), rest, "{typed}");
        }
        assert!(w.has_word("飲むすぎた", &nomu) && w.has_word("のむすぎた", &nomu));
        assert!(!w.has_word("すぎた", &nomu));
        assert!(w.is_bare_point("すぎました") && !w.is_bare_point("食べすぎた"));
        assert!(w.ends_with_point("飲むすぎた") && !w.ends_with_point("飲んだ"));

        let w = word("これは高{すぎる}。", "高い").unwrap();
        let takai = ways(&w, entry(&["高い"], "たかい"), vec![]);
        assert_eq!(w.after_base("高いすぎる", &takai), Some("すぎる"));
        assert_eq!(w.after_base("たかいすぎる", &takai), Some("すぎる"));
        assert_eq!(w.after_base("高すぎる", &takai), None);
        assert!(!w.takes_base());
        let w = word("時々歩いて帰{ることがある}。", "帰る").unwrap();
        assert_eq!(w.after_base("帰ることがあります", &[]), None);
        let w = word("すぐにす{べき}だ。", "する").unwrap();
        let suru = ways(&w, entry(&["為る"], "する"), vec![]);
        assert_eq!(w.after_base("するべき", &suru), Some("べき"));
        assert!(w.takes_base());

        // する is no part of the noun's entry.
        let w = word("先生に相談し{たほうがいい}。", "相談する").unwrap();
        let soudan = ways(&w, entry(&["相談"], "そうだん"), vec![]);
        assert_eq!(w.rests("そうだんしたほうがいい", &soudan), ["たほうがいい"]);
        assert_eq!(w.after_base("そうだんしたほうがいい", &soudan), None);
        // Another word written the same, and another spelling.
        let w = word("入っ{てはいけません}。", "入る").unwrap();
        let hairu = entry(&["入る", "這入る"], "はいる");
        let hairu = ways(&w, entry(&["入る"], "いる"), vec![hairu]);
        assert_eq!(w.rests("はいってはいけません", &hairu), ["てはいけません"]);
        let w = word("ベンチにすわら{ないで下さい}。", "すわる").unwrap();
        let suwaru = ways(&w, entry(&["座る", "坐る"], "すわる"), vec![]);
        assert_eq!(w.rests("座らないで下さい", &suwaru), ["ないで下さい"]);
        // Conjugated before the point's own change.
        let w = word("子供に起こされ{そうだ}。", "起こされる").unwrap();
        let okosu = ways(&w, entry(&["起こす"], "おこす"), vec![]);
        assert_eq!(w.rests("おこされそうだ", &okosu), ["そうだ"]);

        for (ja, base, right, wrong) in [
            (
                "明日は来{なくてもいい}。",
                "来る",
                "こなくてもいい",
                "きなくてもいい",
            ),
            ("日本に来{てから}", "来る", "きてから", "こてから"),
            (
                "ここに来{さえすればいい}",
                "来る",
                "きさえすればいい",
                "こさえすればいい",
            ),
            (
                "何か持ってくれ{ばよかった}",
                "持ってくる",
                "持って来ればよかった",
                "持ってきばよかった",
            ),
        ] {
            let w = word(ja, base).unwrap();
            let kana = base.replace('持', "も").replace('来', "く");
            let kuru = ways(&w, entry(&[&base.replace("くる", "来る")], &kana), vec![]);
            assert_eq!(w.rests(right, &kuru), [w.point()], "{right}");
            assert!(w.rests(wrong, &kuru).is_empty(), "{wrong}");
            assert!(w.has_word(wrong, &kuru), "{wrong}");
        }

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
            title: String::new(),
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
