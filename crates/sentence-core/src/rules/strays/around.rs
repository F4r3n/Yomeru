//! What the stray rules read around a match: the words before and over a
//! position, and the matches that rule others out.

use super::takes_ni::noun_with_ni;
use crate::*;

/// The sentence, its words and the points found, as the stray rules read
/// them.
pub(super) struct Around<'a> {
    pub(super) text: &'a Text<'a>,
    pub(super) chars: &'a [char],
    pub(super) dict: &'a GrammarDict,
    /// Where ば〜ほど matches lie: their ほど isn't ほど〜ない's.
    ba_hodo: Vec<(usize, usize)>,
    /// Where the く and に adverbs lie: their に (自由に) isn't the
    /// particle.
    adverbs: Vec<(usize, usize)>,
    /// Where a さ noun ends (美しさ): its さ isn't the particle さ.
    sa_noun_ends: Vec<usize>,
}

/// A match the rules look at, with the text it spells and the word before
/// it.
pub(super) struct Spot<'a> {
    pub(super) start: usize,
    pub(super) len: usize,
    pub(super) end: usize,
    pub(super) spelled: &'a str,
    /// The text of the word ending at `start`, or "".
    pub(super) prev: &'a str,
}

impl<'a> Around<'a> {
    pub(super) fn new(text: &'a Text<'a>, dict: &'a GrammarDict, grammar: &[GrammarMatch]) -> Self {
        let spans = |id: PointId| {
            grammar
                .iter()
                .filter(|m| m.has(id))
                .map(|m| (m.start, m.end()))
                .collect()
        };
        let sa_noun_ends = grammar
            .iter()
            .filter(|m| m.has(PointId::SaNoun))
            .map(GrammarMatch::end)
            .collect();
        Self {
            text,
            chars: &text.chars,
            dict,
            ba_hodo: spans(PointId::BaHodo),
            adverbs: spans(PointId::KuAdverb)
                .into_iter()
                .filter(|&(s, e)| !noun_with_ni(text, s, e))
                .collect(),
            sa_noun_ends,
        }
    }

    pub(super) fn spot(&self, m: &GrammarMatch) -> Spot<'a> {
        Spot {
            start: m.start,
            len: m.len,
            end: m.end(),
            spelled: self.text.slice(m.start, m.end()).unwrap_or_default(),
            prev: self
                .text
                .word_ending(m.start)
                .map(|w| self.text.word(w))
                .unwrap_or_default(),
        }
    }

    pub(super) fn entry(&self, id: PointId) -> Option<Arc<GrammarEntry>> {
        self.dict.by_id(id)
    }

    /// Whether the char at `at` ends what comes before it: a sentence's
    /// end, punctuation, or a sentence-ending particle.
    pub(super) fn ends(&self, at: usize) -> bool {
        self.chars
            .get(at)
            .is_none_or(|c| "。、！？!?」』…ねなー〜っ".contains(*c))
    }

    pub(super) fn char_is(&self, at: usize, c: char) -> bool {
        self.chars.get(at) == Some(&c)
    }

    /// Whether the char before `at` is `c`.
    pub(super) fn after_char(&self, at: usize, c: char) -> bool {
        at > 0 && self.char_is(at - 1, c)
    }

    /// Whether the に at `at` is the one of 間に合う, 間に合わせる.
    pub(super) fn in_time(&self, at: usize) -> bool {
        self.text
            .word_around(at)
            .is_some_and(|w| w.base.starts_with("間に合"))
    }

    /// Whether `at` is inside a dictionary word that isn't conjugated.
    pub(super) fn inside_word(&self, at: usize) -> bool {
        self.text
            .word_around(at)
            .is_some_and(|w| w.reasons.is_empty() && w.entry.is_some())
    }

    /// XとYの間: whether `at` is the 間 of "between".
    pub(super) fn between(&self, at: usize) -> bool {
        self.after_char(at, 'の')
            && self
                .text
                .word_ending(at - 1)
                .is_some_and(|w| self.after_char(w.start, 'と'))
    }

    /// Whether `start..end` overlaps a ば〜ほど match.
    pub(super) fn in_ba_hodo(&self, start: usize, end: usize) -> bool {
        self.ba_hodo.iter().any(|&(s, e)| s < end && start < e)
    }

    /// Whether `start..end` is part of an adverb a point reads (自由に).
    pub(super) fn in_adverb(&self, start: usize, end: usize) -> bool {
        self.adverbs.iter().any(|&(s, e)| s <= start && end <= e)
    }

    /// Whether a negative comes from `at` to the clause's end.
    pub(super) fn negative_after(&self, at: usize) -> bool {
        let rest = clause_from(self.chars, at);
        ["ない", "ません", "なかった", "ず", "ぬ"]
            .iter()
            .any(|n| rest.contains(n))
    }

    pub(super) fn sa_noun_ends_at(&self, end: usize) -> bool {
        self.sa_noun_ends.contains(&end)
    }

    /// A point that stops inside an adverb (もし of こと|も|しばしば) or
    /// is half of a doubled adverb (すら of すらすら, とき of ときどき);
    /// short points only. Other words often hold grammar whole (予想以上,
    /// 取りたて), so a point may cross their edges.
    pub(super) fn crosses_adverb(&self, m: &GrammarMatch) -> bool {
        let end = m.end();
        let adverb =
            |w: &Word| w.entry.is_some() && w.reasons.is_empty() && w.class == Class::Adverb;
        m.kind == MatchKind::Text
            && m.len <= 3
            && !m
                .entries
                .iter()
                .any(|e| e.suffix || e.prefix || !e.inside_glosses.is_empty())
            && (self
                .text
                .word_around(end)
                .is_some_and(|w| m.start < w.start && adverb(w))
                || self.text.word_starting(m.start).is_some_and(|w| {
                    adverb(w)
                        && w.len % 2 == 0
                        && end == w.start + w.len / 2
                        && doubled(self.chars, w.start, end, w.end())
                }))
    }
}

/// Whether ない comes right at `at`: 何でも|ない "it's nothing".
pub(super) fn nothing_after(text: &Text<'_>, at: usize) -> bool {
    // Not 無 alone: 誰でも|無料.
    [
        "ない",
        "なかっ",
        "なく",
        "なけれ",
        "無い",
        "無かっ",
        "無く",
        "無けれ",
        "ありません",
    ]
    .iter()
    .any(|n| text.starts_at(at, n))
}

/// Whether `t` is a question word (何, 誰, どこ…).
pub(super) fn question(t: &str) -> bool {
    [
        "何",
        "誰",
        "だれ",
        "なん",
        "どこ",
        "何処",
        "いつ",
        "どれ",
        "どちら",
        "どっち",
        "なに",
    ]
    .contains(&t)
}

/// Whether `start..mid` comes again at `mid..end`, its first kana maybe voiced (ときどき).
fn doubled(chars: &[char], start: usize, mid: usize, end: usize) -> bool {
    const VOICED: &str = "がぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽ";
    const PLAIN: &str = "かきくけこさしすせそたちつてとはひふへほはひふへほ";
    let plain = |c: char| {
        VOICED
            .chars()
            .position(|v| v == c)
            .and_then(|i| PLAIN.chars().nth(i))
            .unwrap_or(c)
    };
    let (Some(a), Some(b)) = (chars.get(start..mid), chars.get(mid..end)) else {
        return false;
    };
    a.first().map(|&c| plain(c)) == b.first().map(|&c| plain(c)) && a.get(1..) == b.get(1..)
}

/// Runs `f` on the stray rules' view of `s`, with `grammar` found.
#[cfg(test)]
pub(super) fn around_with<T>(
    s: &str,
    grammar: &[GrammarMatch],
    f: impl FnOnce(&Around<'_>) -> T,
) -> T {
    let words = crate::tests::dict_words(s);
    let text = Text::new(s, &words);
    f(&Around::new(&text, crate::tests::dict(), grammar))
}

/// [`around_with`] with no points found.
#[cfg(test)]
pub(super) fn around<T>(s: &str, f: impl FnOnce(&Around<'_>) -> T) -> T {
    around_with(s, &[], f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::chars;

    #[test]
    fn a_negative_counts_up_to_the_clauses_end() {
        around("あまり食べない", |a| {
            assert!(a.negative_after(3) && !a.negative_after(7));
        });
        around("食べません", |a| assert!(a.negative_after(0)));
        around("知らず", |a| assert!(a.negative_after(0)));
        // Past the 、 is another clause.
        around("食べる、食べない", |a| {
            assert!(!a.negative_after(0))
        });
    }

    #[test]
    fn a_doubled_word_repeats_maybe_voiced() {
        assert!(doubled(&chars("ときどき"), 0, 2, 4));
        assert!(doubled(&chars("すらすら"), 0, 2, 4));
        assert!(doubled(&chars("ほぼ"), 0, 1, 2));
        assert!(!doubled(&chars("ときどう"), 0, 2, 4));
        assert!(!doubled(&chars("とき"), 0, 2, 4));
    }

    #[test]
    fn question_words_are_listed() {
        assert!(question("何") && question("どちら"));
        assert!(!question("本") && !question(""));
    }

    #[test]
    fn a_position_ends_at_punctuation_or_the_end() {
        around("本よ。", |a| {
            assert!(a.ends(2) && a.ends(3) && a.ends(9));
            assert!(!a.ends(0) && !a.ends(1));
        });
    }

    #[test]
    fn the_char_and_the_word_around_a_position() {
        around("本を食べる", |a| {
            assert!(a.after_char(1, '本') && !a.after_char(0, '本'));
        });
        // Inside 学校, a word as written; not inside a conjugated one.
        around("学校", |a| assert!(a.inside_word(1) && !a.inside_word(0)));
        around("食べた", |a| assert!(!a.inside_word(1)));
    }

    #[test]
    fn between_is_the_aida_of_x_to_y_no() {
        around("本と学校の間", |a| assert!(a.between(5)));
        around("学校の間", |a| assert!(!a.between(3)));
    }

    #[test]
    fn a_spot_reads_its_text_and_the_word_before() {
        around("本を食べる", |a| {
            let mo = crate::tests::dict().by_id(PointId::WoParticle).unwrap();
            let m = GrammarMatch::new(1, 1, vec![mo], MatchKind::Text);
            let spot = a.spot(&m);
            assert_eq!((spot.spelled, spot.prev, spot.end), ("を", "本", 2));
        });
    }

    #[test]
    fn a_short_point_doesnt_cross_into_an_adverb() {
        let point = |id| crate::tests::dict().by_id(id).unwrap();
        let toki = || GrammarMatch::new(0, 2, vec![point(PointId::Toki)], MatchKind::Text);
        // とき of ときどき: half of a doubled adverb.
        around("ときどき", |a| assert!(a.crosses_adverb(&toki())));
        around("ときの本", |a| assert!(!a.crosses_adverb(&toki())));
    }
}
