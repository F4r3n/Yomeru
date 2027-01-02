//! The に a verb or an adjective after it takes, where a longer point or an
//! adverb looks like it holds it.

use crate::*;

/// Whether what starts at `at` begins with one of `spellings`.
fn starts_any(text: &Text<'_>, at: usize, spellings: &[&str]) -> bool {
    spellings.iter().any(|t| text.starts_at(at, t))
}

/// Whether the 〜に from `start` to `end` is a noun and the に a verb or an
/// adjective takes (罪に問われる, 困難に打ち勝つ), though JMdict lists the noun
/// as a な adjective too, not its adverb (簡単に).
pub(super) fn noun_with_ni(text: &Text<'_>, start: usize, end: usize) -> bool {
    /// Nouns whatever follows.
    const NOUNS: [&str; 10] = [
        "罪",
        "人柄",
        "疑問",
        "不足",
        "不平",
        "困難",
        "危険",
        "ソフト",
        "大",
        "黄",
    ];
    /// Nouns only before one of `TAKES_NI`: 反対に is "on the contrary" too.
    const EITHER: [&str; 9] = [
        "反対", "真実", "怠惰", "平和", "偶然", "幸運", "親切", "勤勉", "雄弁",
    ];
    const TAKES_NI: [&str; 10] = [
        "直面",
        "基づ",
        "起因",
        "貢献",
        "頼",
        "恵まれ",
        "対し",
        "感謝",
        "かかっている",
        "感銘",
    ];
    let Some(noun) = text.slice(start, end).and_then(|t| t.strip_suffix('に')) else {
        return false;
    };
    let taken = |at| starts_any(text, at, &TAKES_NI);
    // An adverb may come between: 親切にいくら感謝しても, 雄弁に深い感銘を.
    NOUNS.contains(&noun)
        || (EITHER.contains(&noun)
            && (taken(end) || text.word_starting(end).is_some_and(|w| taken(w.end()))))
}

/// Whether the のに from `start` to `end` is の and the に the next word
/// takes, past a は: 慣れているのに気づく, 到着したのには驚いた, where ことに could
/// stand too, not "although" or "in order to".
pub(super) fn noni_is_no_ni(text: &Text<'_>, start: usize, end: usize) -> bool {
    /// After any clause.
    const ALWAYS: [&str; 7] = [
        "気づ",
        "気付",
        "驚",
        "おどろ",
        "びっくり",
        "違いな",
        "ちがいな",
    ];
    /// Not after an adjective or a past verb, where のに is "although":
    /// 見るのに興味をもつ, but 面白いのに興味がない.
    const AFTER_PRESENT: [&str; 14] = [
        "慣れ",
        "飽き",
        "耐え",
        "夢中",
        "熱中",
        "興味",
        "いらいら",
        "反対",
        "賛成",
        "感心",
        "我慢がな",
        "我慢でき",
        "がまんがな",
        "がまんでき",
    ];
    /// 気がついた, 腹を立てた: what was noticed or resented, past or not.
    const PHRASES: [&str; 4] = ["気がつ", "気が付", "腹を立て", "腹が立"];
    let at = end + usize::from(text.starts_at(end, "は"));
    starts_any(text, at, &ALWAYS)
        || starts_any(text, at, &PHRASES)
        || (starts_any(text, at, &AFTER_PRESENT)
            && text
                .word_ending(start)
                .is_some_and(|w| w.class != Class::Adjective && !w.reasons.contains(Reason::Past)))
}

/// Whether the それに from `start` to `end` is "besides": it opens a clause
/// or goes on a list (卵、それにパン). Not inside a clause (今回はそれに先駆ける)
/// nor before what takes its に (それに対する, それにふさわしい).
pub(super) fn soreni_is_besides(text: &Text<'_>, start: usize, end: usize) -> bool {
    const TAKES_NI: [&str; 18] = [
        "対",
        "関",
        "従",
        "向か",
        "向け",
        "ふさわし",
        "相応し",
        "よる",
        "よっ",
        "より",
        "加え",
        "比べ",
        "応じ",
        "応え",
        "答え",
        "基づ",
        "伴",
        "気づ",
    ];
    /// Words that only look like the particle は or も.
    const NO_PARTICLE: [&str; 4] = ["もう", "もっと", "はるか", "はっきり"];
    let opens = start.checked_sub(1).is_none_or(|p| {
        text.stop(p, false) || text.chars.get(p).is_some_and(|c| c.is_whitespace())
    });
    let particle = starts_any(text, end, &["は", "も"]) && !starts_any(text, end, &NO_PARTICLE);
    opens && !particle && !starts_any(text, end, &TAKES_NI)
}
