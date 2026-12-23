//! A typed answer as the check reads it: its breakdown, and where the
//! plain search is trusted on it.

use grammar_core::{After, GrammarDict, GrammarEntry, PointId, Verdict, Vocabulary};
use jmdict_core::segment::{self, Class, Word};

use super::{has_slot, in_order, plain_trusted};
use crate::text::kana_letter;
use crate::{Breakdown, MatchKind, said_inside};

/// What holds a key the plain search is trusted for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Holder<'w> {
    /// A phrase kept as one word, with its dictionary form (行きつ戻りつ
    /// of 行きつ戻りつして).
    Phrase(&'w str),
    /// A longer point the breakdown found; `on_edges` for a text point,
    /// which lies on word edges.
    Point { on_edges: bool },
    /// A word, for an affix or a point with `inside_glosses`.
    Word,
}

/// The chars from `start` a holder covers.
#[derive(Clone, Copy, Debug)]
pub(super) struct Holding<'w> {
    pub(super) start: usize,
    pub(super) len: usize,
    pub(super) holder: Holder<'w>,
}

impl Holding<'_> {
    fn end(&self) -> usize {
        self.start + self.len
    }
}

/// A typed answer, its breakdown and what holds keys in it.
pub(super) struct Answer<'a> {
    dict: &'a GrammarDict,
    text: &'a str,
    chars: Vec<char>,
    words: &'a [Word],
    breakdown: &'a Breakdown,
    /// Phrases and the points found but slots.
    holders: Vec<Holding<'a>>,
    /// Words of two chars or more, for the points found inside words.
    affix_holders: Vec<Holding<'a>>,
}

impl<'a> Answer<'a> {
    pub(super) fn new(dict: &'a GrammarDict, text: &'a str, breakdown: &'a Breakdown) -> Self {
        let words = &breakdown.words;
        let phrases = words
            .iter()
            .filter(|w| {
                w.len >= 2
                    && w.entry
                        .is_some_and(|e| segment::classes(e).contains(Class::Expression))
            })
            .map(|w| Holding {
                start: w.start,
                len: w.len,
                holder: Holder::Phrase(w.base.as_str()),
            });
        let points = breakdown
            .grammar
            .iter()
            .filter(|m| m.kind != MatchKind::Slots)
            .map(|m| Holding {
                start: m.start,
                len: m.len,
                holder: Holder::Point {
                    on_edges: m.kind == MatchKind::Text,
                },
            });
        let affix_holders = words
            .iter()
            .filter(|w| w.len >= 2)
            .map(|w| Holding {
                start: w.start,
                len: w.len,
                holder: Holder::Word,
            })
            .collect();
        Self {
            dict,
            text,
            chars: text.chars().collect(),
            words,
            breakdown,
            holders: phrases.chain(points).collect(),
            affix_holders,
        }
    }

    /// Whether the answer uses `e`: the breakdown finds it, or the plain
    /// search does where it is trusted.
    pub(super) fn uses(&self, e: &GrammarEntry, vocab: &impl Vocabulary) -> bool {
        if self.breakdown.grammar.iter().any(|m| m.has(e.id)) {
            return true;
        }
        // Only past the breakdown: the checks below are the slow part.
        let trusted = (plain_trusted(e)
            && if has_slot(e) {
                self.slot_starts(e)
            } else {
                self.on_edges(e)
            })
            || self.held(e);
        trusted && self.dict.check_answer(e.id, self.text, vocab) == Verdict::Accepted
    }

    /// Whether a word starts or ends at `p`.
    fn edge(&self, p: usize) -> bool {
        self.word_at(p).is_some_and(|w| w.start == p)
            || p.checked_sub(1)
                .and_then(|q| self.word_at(q))
                .is_some_and(|w| w.end() == p)
    }

    /// A one-char word starts at `p` (を of ことを, に of 上に).
    fn lone(&self, p: usize) -> bool {
        self.word_at(p).is_some_and(|w| w.start == p && w.len == 1)
    }

    /// The word holding `p`.
    fn word_at(&self, p: usize) -> Option<&'a Word> {
        // In order, so the last one starting by `p`.
        let i = self.words.partition_point(|w| w.start <= p);
        self.words.get(i.checked_sub(1)?).filter(|w| p < w.end())
    }

    /// Whether `piece` is spelled at `p`.
    fn spelled_at(&self, p: usize, piece: &[char]) -> bool {
        self.chars.get(p..p + piece.len()) == Some(piece)
    }

    /// Where the plain search is trusted for any point: a key of `e`
    /// without a slot inside a phrase, a longer point, or for a suffix or
    /// prefix point or one with `inside_glosses` a word (型 of 新型, ら of
    /// 彼ら); see [`Answer::trusts`].
    ///
    /// Never なあ or the な adjective's な, a piece of many points (なので,
    /// みたいな): the breakdown finds the real ones.
    fn held(&self, e: &GrammarEntry) -> bool {
        if [PointId::Naa, PointId::NaAdjective].contains(&e.id) {
            return false;
        }
        let affix = e.suffix || e.prefix;
        // Without a flag only in a noun: きる "completely" isn't the end of
        // 起きる "to get up".
        let affix_holders = self.affix_holders.iter().filter(|h| {
            affix
                || (!e.inside_glosses.is_empty()
                    && self
                        .word_at(h.start)
                        .is_some_and(|w| w.class == Class::Noun))
        });
        e.keys().filter(|k| !k.contains('〜')).any(|k| {
            let key: Vec<char> = k.chars().collect();
            let n = key.len();
            self.holders.iter().chain(affix_holders.clone()).any(|&h| {
                h.len > n
                    && (h.start..=h.end() - n)
                        .any(|p| self.spelled_at(p, &key) && self.trusts(h, p, e, k))
            })
        })
    }

    /// Whether the key `key` of `e` at `p`, inside `h`, is trusted:
    /// - in a phrase (暇なとき, 楽しみに待つ), not at its start unless the
    ///   key ends it or is its dictionary form (では of ではない, どう of
    ///   どうしても, それ of それに; 行きつ戻りつ of 行きつ戻りつして), and a
    ///   one-char key only at its end (と of になると, not か of
    ///   かもしれない), for a point not after an amount (number-wa's は of
    ///   には);
    /// - in a longer point's text (こと of ことです), on its words' edges,
    ///   or a conjugation's (ずに of れずに), for a key of two chars or
    ///   more; one char only as a kana word of its own (を of ことを, に of
    ///   上に; 中 of 中を is a noun) and for a point with no `after`
    ///   (number-wa's は of ことは, a piece);
    /// - at a word's edge ([`Answer::at_affix_edge`]: げ of 悲しげ, not of
    ///   曲げない), where the word's glosses allow it.
    pub(super) fn trusts(&self, h: Holding<'_>, p: usize, e: &GrammarEntry, key: &str) -> bool {
        let n = key.chars().count();
        match h.holder {
            Holder::Phrase(base) if n >= 2 => p > h.start || p + n == h.end() || key == base,
            Holder::Phrase(_) => p + n == h.end() && !e.after.contains(&After::Amount),
            Holder::Point { on_edges } if n >= 2 => !on_edges || (self.edge(p) && self.edge(p + n)),
            Holder::Point { .. } => {
                self.lone(p) && e.after.is_empty() && key.chars().all(kana_letter)
            }
            Holder::Word => self.at_affix_edge(h, p, e, n) && self.word_says(h, e),
        }
    }

    /// Whether the word `h` is one `e` may be read inside ([`said_inside`]):
    /// as the breakdown reads it, or as another word spelled so (薄め
    /// "rather light", read as the stem of 薄める "to dilute").
    fn word_says(&self, h: Holding<'_>, e: &GrammarEntry) -> bool {
        self.word_at(h.start)
            .and_then(|w| w.entry)
            .is_none_or(|entry| said_inside(e, entry))
            || self.chars.get(h.start..h.end()).is_some_and(|t| {
                jmdict_core::lookup(&t.iter().collect::<String>())
                    .iter()
                    .any(|entry| said_inside(e, entry))
            })
    }

    /// Whether the `n` chars at `p` stand where `e` does in the word `h`: a
    /// prefix opening it, else ending it (ら of 彼ら, 目 of 三回目). A suffix
    /// may also come before に (早めに), する (現実離れした) or, both in
    /// kanji, a further noun (大型車).
    fn at_affix_edge(&self, h: Holding<'_>, p: usize, e: &GrammarEntry, n: usize) -> bool {
        if e.prefix {
            return p == h.start;
        }
        let kanji = |c: &char| japanese_utils::is_kanji(*c);
        p > h.start
            && match self.chars.get(p + n..h.end()) {
                None | Some([]) => true,
                Some(_) if !e.suffix => false,
                Some(['に', ..]) => true,
                Some(['し' | 'す' | 'さ', ..]) => n >= 2,
                Some([next, ..]) => kanji(next) && self.chars.get(p + n - 1).is_some_and(kanji),
            }
    }

    /// A slot pattern (に〜ない) is trusted only when its first piece
    /// ends a point the breakdown found (のは of のは〜だ, も of も〜ば〜も)
    /// or lies in a phrase: alone the plain search spans a clause
    /// (に of 子供たちに … ない of 当てはまらない).
    fn slot_starts(&self, e: &GrammarEntry) -> bool {
        e.keys().filter(|k| k.contains('〜')).any(|k| {
            let pieces: Vec<Vec<char>> = k
                .split('〜')
                .filter(|p| !p.is_empty())
                .map(|p| p.chars().collect())
                .collect();
            let Some(first) = pieces.first() else {
                return false;
            };
            let n = first.len();
            self.breakdown
                .grammar
                .iter()
                .any(|m| m.len >= n && self.spelled_at(m.end() - n, first))
                || self.holders.iter().any(|h| {
                    matches!(h.holder, Holder::Phrase(_))
                        && ((h.start..=h.end().saturating_sub(n))
                            .any(|p| self.spelled_at(p, first) && (n >= 2 || p + n == h.end()))
                            || self
                                .chars
                                .get(h.start..h.end())
                                .is_some_and(|t| in_order(t, &pieces)))
                })
        })
    }

    /// Where the plain search alone finds a pattern, the breakdown must
    /// agree on its edges: some span of `e`'s keys isn't
    /// [cut short](Answer::cut_short), [ends well](Answer::ends_well)
    /// and [begins well](Answer::begins_well).
    fn on_edges(&self, e: &GrammarEntry) -> bool {
        self.dict.key_spans(e, self.text).iter().any(|&(s, end)| {
            !self.cut_short(s, end) && self.ends_well(s, end) && self.begins_well(s, e)
        })
    }

    /// Whether a longer point the breakdown found from the same char
    /// holds `start..end` (もので of ものではない under もの, として of
    /// としている under とする, つもりで of つもりです).
    fn cut_short(&self, start: usize, end: usize) -> bool {
        self.breakdown
            .grammar
            .iter()
            .any(|m| m.kind == MatchKind::Text && m.start == start && end < m.end())
    }

    /// Whether `start..end` ends on a word edge, a char into the next word
    /// (だ of おかげだった, に of になった), two into a function word (です
    /// of ですが), or inside the word it starts (そうです of そうですね),
    /// not inside some other word (どう of どうしても, をもって of
    /// をもて遊ぶ).
    fn ends_well(&self, start: usize, end: usize) -> bool {
        self.edge(end)
            || self.word_at(end - 1).is_some_and(|w| {
                w.start == start
                    || end == w.start + 1
                    || (end == w.start + 2
                        && !matches!(w.class, Class::Verb | Class::Adjective | Class::Noun))
            })
    }

    /// Whether `e` begins well at `start`: on a word edge or after a stem
    /// (ていった of 忘れていった, そうだ of うれしそうだ), but not on the ん
    /// of a verb or adjective (んだ of 読んだ: the explanatory ん is a word
    /// of its own; なんだって, 狂わんばかり are not), and inside a word
    /// only where its `inside_glosses` allow (かける of 食べかける, not
    /// 話しかける).
    fn begins_well(&self, start: usize, e: &GrammarEntry) -> bool {
        self.edge(start)
            || self.word_at(start).is_some_and(|w| {
                (self.chars.get(start) != Some(&'ん')
                    || !matches!(w.class, Class::Verb | Class::Adjective))
                    && w.entry.is_none_or(|entry| said_inside(e, entry))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Analyzer;
    use crate::tests::{NoWords, entry};

    /// Runs `f` on the check's view of `text`.
    fn answer<T>(text: &str, f: impl FnOnce(&Answer<'_>) -> T) -> T {
        let dict = crate::tests::dict();
        let breakdown = Analyzer::new(dict).analyze(text);
        f(&Answer::new(dict, text, &breakdown))
    }

    fn holding(start: usize, len: usize, holder: Holder<'_>) -> Holding<'_> {
        Holding { start, len, holder }
    }

    #[test]
    fn edges_and_lone_words() {
        answer("本を食べる", |a| {
            assert!(a.edge(0) && a.edge(1) && a.edge(2) && a.edge(5));
            assert!(!a.edge(3));
            assert!(a.lone(1) && !a.lone(2));
            assert_eq!(a.word_at(3).map(|w| w.base.as_str()), Some("食べる"));
            assert!(a.spelled_at(1, &['を']) && !a.spelled_at(4, &['る', 'る']));
        });
    }

    #[test]
    fn a_phrase_trusts_a_key_past_its_start_or_ending_it() {
        answer("雨が降る", |a| {
            let e = entry(PointId::WoParticle);
            let h = holding(0, 4, Holder::Phrase("雨が降る"));
            // A one-char key only at the phrase's end, and not for a
            // point after an amount.
            assert!(!a.trusts(h, 1, &e, "が"));
            assert!(a.trusts(h, 3, &e, "る"));
            assert!(!a.trusts(h, 3, &entry(PointId::NumberWa), "る"));
            // Two chars: anywhere past its start, or the whole base.
            assert!(a.trusts(h, 1, &e, "が降"));
            assert!(!a.trusts(h, 0, &e, "雨が"));
            assert!(a.trusts(h, 0, &e, "雨が降る"));
        });
    }

    #[test]
    fn a_point_trusts_a_short_key_only_as_a_kana_word() {
        answer("本を食べる", |a| {
            let wo = entry(PointId::WoParticle);
            let text = holding(0, 5, Holder::Point { on_edges: true });
            assert!(a.trusts(text, 1, &wo, "を"));
            assert!(!a.trusts(text, 0, &wo, "本"));
            // A longer key on word edges, or anywhere in a conjugation.
            assert!(a.trusts(text, 2, &wo, "食べる"));
            assert!(!a.trusts(text, 3, &wo, "べる"));
            let form = holding(0, 5, Holder::Point { on_edges: false });
            assert!(a.trusts(form, 3, &wo, "べる"));
            // In a word, only ending it.
            let word = holding(2, 3, Holder::Word);
            assert!(a.trusts(word, 3, &wo, "べる"));
            assert!(!a.trusts(word, 3, &wo, "べ"));
        });
    }

    #[test]
    fn an_affix_stands_at_its_words_edge() {
        answer("本を食べる", |a| {
            let word = holding(2, 3, Holder::Word);
            let (mut suffix, mut prefix) = (entry(PointId::WoParticle), entry(PointId::WoParticle));
            std::sync::Arc::make_mut(&mut suffix).suffix = true;
            std::sync::Arc::make_mut(&mut prefix).prefix = true;
            // る ends the word, べ is inside it, 食 opens it.
            assert!(a.at_affix_edge(word, 4, &suffix, 1));
            assert!(!a.at_affix_edge(word, 3, &suffix, 1));
            assert!(!a.at_affix_edge(word, 2, &suffix, 1));
            assert!(a.at_affix_edge(word, 2, &prefix, 1));
            assert!(!a.at_affix_edge(word, 4, &prefix, 1));
        });
    }

    #[test]
    fn a_span_ends_and_begins_on_the_breakdowns_edges() {
        answer("本を食べる", |a| {
            let e = entry(PointId::WoParticle);
            assert!(a.ends_well(0, 2) && a.begins_well(1, &e));
            // A char into the next word.
            assert!(a.ends_well(1, 3));
            // Inside 食べる, past its first char, from elsewhere.
            assert!(!a.ends_well(1, 4));
            assert!(!a.cut_short(1, 2));
        });
    }

    #[test]
    fn a_na_inside_a_longer_point_isnt_naa() {
        let naa = entry(PointId::Naa);
        // The な of なの, a point of its own.
        assert!(answer("きれいなの", |a| {
            a.breakdown.grammar.iter().any(|m| m.len == 2) && !a.uses(&naa, &NoWords)
        }));
        assert!(answer("高いな", |a| a.uses(&naa, &NoWords)));
    }

    #[test]
    fn the_breakdowns_own_point_is_used() {
        answer("本を食べる", |a| {
            assert!(a.uses(&entry(PointId::WoParticle), &NoWords));
            assert!(!a.uses(&entry(PointId::Mou), &NoWords));
        });
    }
}
