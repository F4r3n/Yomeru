//! Words that are a grammar point in one use and a plain word in another:
//! 一杯 "full" or "one cup", ものだ "that's how it is" or "is a thing".

use super::*;

impl PatternStart<'_> {
    /// Whether the 一杯 or いっぱい here, ending at `end`, is "one cup", "a
    /// drink" (お茶を一杯, ここで一杯どう), not "full, a lot". Kana is the
    /// usual spelling of "full", but for もういっぱい "one more". 一杯 is
    /// "full" only:
    /// - before だ, です or に, or ending the clause after で: 人で一杯だ,
    ///   席は一杯に;
    /// - after が (星が一杯), but for a drink one wants (ビールが一杯飲みたい);
    /// - after a part of the body, 力 or 精 (腹一杯).
    pub(super) fn one_cup(&self, matched: &str) -> bool {
        const FILLED: [&str; 9] = ["腹", "なか", "口", "胸", "頭", "目", "力", "精", "心"];
        let (text, start) = (self.text, self.pos);
        // いっぱい or 一杯, without the だ, に or の of the longer forms.
        let kanji = matched.starts_with('一');
        let end = start + if kanji { 2 } else { 4 };
        let next = |words: &[&str]| words.iter().any(|w| text.starts_at(end, w));
        let before = |words: &[&str]| words.iter().any(|w| text.before_is(start, w));
        let is = next(&["だ", "で", "に", "じゃ"]) && !next(&["だけ"]);
        if !kanji {
            return before(&["もう"]) && !is && !text.stop(end, true);
        }
        let full = is
            || (before(&["で"]) && (next(&["の"]) || text.stop(end, true)))
            || (before(&["が"]) && !next(&["飲", "のみ", "のめ", "欲し", "ほし"]))
            || before(&FILLED);
        !full
    }

    /// Whether the もの of the ものだ, たものだ or ものではない here is a thing
    /// and its だ plain "is" (私のものだ, これは彼が作ったものです), not how things
    /// are, what one should do or used to do:
    /// - after の, ような or による: ものだ goes on a verb or an adjective;
    /// - when this or that is what the sentence is about (その地震は恐ろしい
    ///   ものでした): how things are is said of a kind, not of one;
    /// - in the past negative, which forbids nothing (満足のいくものではなかった).
    ///
    /// Not the last two with a word of time or habit: あの頃はよく泳いだものだ.
    pub(super) fn a_thing(&self, matched: &str) -> bool {
        let (text, start) = (self.text, self.pos);
        let plain = matched.ends_with("なかった") || about_this(text, start);
        self.mono_of_noun() || (plain && !habit(text, start))
    }

    /// Whether the もの here is a thing for what it comes after: 私の, 夢の
    /// ような, 不注意による.
    pub(super) fn mono_of_noun(&self) -> bool {
        ["の", "ような", "様な", "みたいな", "による"]
            .iter()
            .any(|w| self.text.before_is(self.pos, w))
    }
}

/// Whether a clause before `end` has this or that, or a noun with この, その or
/// あの, as its topic: これは, この社は, それこそ. Not これらは, things of a kind.
fn about_this(text: &Text<'_>, end: usize) -> bool {
    let words = text.words_in(0, end);
    words.iter().enumerate().any(|(i, w)| {
        let rest = || words.iter().skip(i + 1);
        let particle = match text.word(w) {
            "これ" | "それ" | "あれ" => rest().next(),
            // この|社|は, この|チーム|の|勝利|は.
            "この" | "その" | "あの" => rest().find(|n| {
                text.word(n) != "の"
                    && !matches!(n.class, Class::Noun | Class::Suffix | Class::Unknown)
            }),
            _ => None,
        };
        particle.is_some_and(|p| ["は", "も", "こそ"].contains(&text.word(p)))
    })
}

/// Whether a word before `end` sets a time or a habit: よく, 毎日, 昔, あの頃.
/// Not 時計, nor one date (去年).
fn habit(text: &Text<'_>, end: usize) -> bool {
    const HABITS: [&str; 7] = ["よく", "昔", "むかし", "いつも", "かつて", "以前", "若い"];
    const TIMES: [&str; 6] = ["頃", "ころ", "時", "とき", "当時", "時代"];
    text.words_in(0, end).iter().any(|w| {
        let word = text.word(w);
        HABITS.contains(&word) || word.starts_with('毎') || TIMES.iter().any(|t| word.ends_with(t))
    })
}
