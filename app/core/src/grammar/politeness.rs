//! Words of a production answer that say the same as a word of the sentence
//! it is compared with, in another tone: 購入した for 買った,
//! 召し上がる for 食べる. Only the words of `data/word-families.tsv`, written
//! by hand: a wrong synonym would teach a mistake, so any other word is left
//! without a comment. A help for the eye, never a grade.

use std::collections::BTreeSet;
use std::ops::Range;

use jmdict_types::{PartOfSpeech as P, WordEntry};

use crate::platform::SentenceWord;

/// A word of a family. An entry can be in several: いただく is the humble
/// "eat" and "receive".
struct Member {
    entry: u32,
    family: u8,
    /// The entry is a noun, and the word is it with する: 購入する, not the
    /// 購入 of 購入の目的.
    with_suru: bool,
    tone: Tone,
}

// FAMILIES, sorted by entry.
include!(concat!(env!("OUT_DIR"), "/word_families.rs"));

/// How a word differs from others of the same meaning. A です or ます isn't
/// part of it: that is the sentence's ([`super::register`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tone {
    pub register: WordRegister,
    pub respect: Respect,
    /// Mostly men say it: 俺, 食う.
    pub masculine: bool,
}

/// How a word sounds, least formal first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordRegister {
    Rough,
    Casual,
    Neutral,
    Formal,
}

/// Whom a word raises or lowers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Respect {
    Plain,
    /// For someone respected, or their family: never oneself.
    Honorific,
    /// For what the speaker or their side does.
    Humble,
}

/// Two words of one family, of different tones, that stand in the same place
/// of two sentences.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordPair {
    pub answer: PairWord,
    pub reference: PairWord,
    /// Both are conjugated alike, politeness aside. False when a server
    /// too old to say sent the words.
    pub same_form: bool,
}

impl WordPair {
    /// Whether the answer's word is as good as the reference's: conjugated
    /// alike, and only a step more or less formal. Another respect changes
    /// who is meant, and a rough word how one comes across.
    pub fn is_close(&self) -> bool {
        let (a, r) = (self.answer.tone, self.reference.tone);
        let step = (a.register as u8).abs_diff(r.register as u8) <= 1;
        let rough = a.register == WordRegister::Rough || r.register == WordRegister::Rough;
        self.same_form && step && !rough && a.respect == r.respect && a.masculine == r.masculine
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairWord {
    /// Where it is in its sentence, in chars.
    pub at: Range<usize>,
    /// The dictionary form, in kana when the sentence writes it so.
    pub word: String,
    pub tone: Tone,
}

/// The words of `answer` that stand for a word of `reference` in another
/// tone, in order. `in_point` flags the reference's chars that are the
/// grammar point: a word that starts there is the point's, not vocabulary.
pub fn word_pairs(
    answer: &str,
    answer_words: &[SentenceWord],
    reference: &str,
    reference_words: &[SentenceWord],
    in_point: &[bool],
) -> Vec<WordPair> {
    let mut pairs = Vec::new();
    for (a, r) in gaps(answer_words, reference_words) {
        let content = |w: &&SentenceWord| !is_function_word(&w.entry);
        // One word for another: with more on one side, which stands for
        // which is a guess.
        if a.iter().filter(content).count() != r.iter().filter(content).count() {
            continue;
        }
        pairs.extend(
            a.iter()
                .filter(content)
                .zip(r.iter().filter(content))
                .filter(|(_, r)| !in_point.get(r.start).copied().unwrap_or(false))
                .filter_map(|(a, r)| pair(answer, a, reference, r)),
        );
    }
    pairs
}

/// The runs of words between those both sentences have, lined up on their
/// longest common run of entries.
fn gaps<'a>(
    a: &'a [SentenceWord],
    b: &'a [SentenceWord],
) -> Vec<(&'a [SentenceWord], &'a [SentenceWord])> {
    let same = |i: usize, j: usize| match (a.get(i), b.get(j)) {
        (Some(x), Some(y)) => x.entry.sequence == y.entry.sequence,
        _ => false,
    };
    // common[i][j]: the common run of a[i..] and b[j..].
    let mut common = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    let at = |t: &[Vec<u16>], i: usize, j: usize| {
        t.get(i).and_then(|row| row.get(j)).copied().unwrap_or(0)
    };
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let here = if same(i, j) {
                at(&common, i + 1, j + 1) + 1
            } else {
                at(&common, i + 1, j).max(at(&common, i, j + 1))
            };
            if let Some(c) = common.get_mut(i).and_then(|row| row.get_mut(j)) {
                *c = here;
            }
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (mut from_a, mut from_b) = (0, 0);
    let mut close = |from_a: usize, i: usize, from_b: usize, j: usize| {
        if from_a < i && from_b < j {
            out.push((
                a.get(from_a..i).unwrap_or_default(),
                b.get(from_b..j).unwrap_or_default(),
            ));
        }
    };
    while i < a.len() && j < b.len() {
        if same(i, j) {
            close(from_a, i, from_b, j);
            (i, j) = (i + 1, j + 1);
            (from_a, from_b) = (i, j);
        } else if at(&common, i + 1, j) >= at(&common, i, j + 1) {
            i += 1;
        } else {
            j += 1;
        }
    }
    close(from_a, a.len(), from_b, b.len());
    out
}

fn pair(answer: &str, a: &SentenceWord, reference: &str, r: &SentenceWord) -> Option<WordPair> {
    let (of_a, of_r) = members(a, r)?;
    let word = |text: &str, w: &SentenceWord, m: &Member| PairWord {
        at: w.start..w.start + w.len,
        word: dictionary_form(text, w) + if m.with_suru { "する" } else { "" },
        tone: m.tone,
    };
    Some(WordPair {
        answer: word(answer, a, of_a),
        reference: word(reference, r, of_r),
        same_form: same_form(a, r),
    })
}

/// What `a` and `b` are in the first family they share, unless their tones
/// are the same.
fn members(a: &SentenceWord, b: &SentenceWord) -> Option<(&'static Member, &'static Member)> {
    let of = |w: &SentenceWord| {
        let seq = w.entry.sequence;
        let suru = has_suru(w);
        let from = FAMILIES.partition_point(|m| m.entry < seq);
        FAMILIES
            .iter()
            .skip(from)
            .take_while(move |m| m.entry == seq)
            .filter(move |m| suru || !m.with_suru)
    };
    of(a)
        .find_map(|x| of(b).find(|y| y.family == x.family).map(|y| (x, y)))
        .filter(|(x, y)| x.tone != y.tone)
}

/// Whether a noun is used as a verb, with する (購入した). An older server
/// doesn't say: then no.
fn has_suru(w: &SentenceWord) -> bool {
    w.reasons
        .as_ref()
        .is_some_and(|r| r.iter().any(|r| r == "suru-stem"))
}

/// The entry's word, as [`super::hint_words`] writes it: kana for kana.
fn dictionary_form(text: &str, w: &SentenceWord) -> String {
    let kanji = text
        .chars()
        .skip(w.start)
        .take(w.len)
        .any(japanese_utils::is_kanji);
    if kanji {
        w.entry.headword().to_owned()
    } else {
        w.entry.primary_reading().to_owned()
    }
}

fn same_form(a: &SentenceWord, b: &SentenceWord) -> bool {
    let form = |w: &SentenceWord| -> Option<BTreeSet<String>> {
        // 勉強した is a noun with する: that isn't a difference of form.
        let aside = |r: &&String| !matches!(r.as_str(), "polite" | "suru-stem");
        Some(w.reasons.as_ref()?.iter().filter(aside).cloned().collect())
    };
    matches!((form(a), form(b)), (Some(x), Some(y)) if x == y)
}

/// Whether an entry is grammar rather than vocabulary: a particle, a copula.
fn is_function_word(e: &WordEntry) -> bool {
    e.senses.first().is_some_and(|s| {
        s.pos.iter().any(|p| {
            matches!(
                p,
                P::Particle | P::Copula | P::Auxiliary | P::AuxiliaryVerb | P::AuxiliaryAdjective
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmdict_types::{KanjiElement, ReadingElement, Sense};

    fn word(start: usize, len: usize, entry: (u32, &str, P), form: &[&str]) -> SentenceWord {
        let (sequence, written, pos) = entry;
        SentenceWord {
            start,
            len,
            reasons: Some(form.iter().map(|&f| f.to_owned()).collect()),
            entry: WordEntry {
                classes: 0,
                sequence,
                kanji_forms: vec![KanjiElement::from_text(written)],
                reading_forms: vec![ReadingElement::from_reading(written)],
                senses: vec![Sense {
                    pos: vec![pos],
                    ..Sense::default()
                }],
            },
        }
    }

    const BUY: (u32, &str, P) = (1473740, "買う", P::VerbGodanU);
    const PURCHASE: (u32, &str, P) = (1282440, "購入", P::Noun);

    fn book(verb: SentenceWord) -> [SentenceWord; 3] {
        [
            word(0, 1, (1522150, "本", P::Noun), &[]),
            word(1, 1, (2029010, "を", P::Particle), &[]),
            verb,
        ]
    }

    /// 本を購入しました for 本を買った.
    fn bought(answer_form: &[&str], in_point: &[bool]) -> Vec<WordPair> {
        word_pairs(
            "本を購入しました",
            &book(word(2, 6, PURCHASE, answer_form)),
            "本を買った",
            &book(word(2, 3, BUY, &["past"])),
            in_point,
        )
    }

    #[test]
    fn a_step_of_politeness_is_close() {
        let found = bought(&["past", "polite", "suru-stem"], &[]);
        assert_eq!(found.len(), 1);
        let p = &found[0];
        assert!(p.is_close());
        assert_eq!(p.answer.tone, tone(WordRegister::Formal, Respect::Plain));
        assert_eq!(
            p.reference.tone,
            tone(WordRegister::Neutral, Respect::Plain)
        );
        assert_eq!((p.answer.at.clone(), p.reference.at.clone()), (2..8, 2..5));
    }

    #[test]
    fn another_conjugation_or_an_unknown_one_is_not_close() {
        assert!(!bought(&["polite", "suru-stem"], &[])[0].is_close());
        let mut old = book(word(2, 3, (1369940, "尋ねる", P::VerbIchidan), &[]));
        old[2].reasons = None;
        let reference = book(word(2, 2, (1591110, "聞く", P::VerbGodanKu), &[]));
        let found = word_pairs("本を尋ねる", &old, "本を聞く", &reference, &[]);
        assert!(!found[0].is_close());
    }

    #[test]
    fn a_noun_is_a_verb_only_with_suru() {
        let found = bought(&["past", "suru-stem"], &[]);
        assert_eq!(found[0].answer.word, "購入する");
        // 本の購入 for 買う: a noun, not the verb.
        assert!(bought(&[], &[]).is_empty());
    }

    fn tone(register: WordRegister, respect: Respect) -> Tone {
        Tone {
            register,
            respect,
            masculine: false,
        }
    }

    #[test]
    fn only_a_step_of_register_is_close() {
        use Respect::{Honorific, Humble, Plain};
        use WordRegister::{Casual, Formal, Neutral, Rough};
        let close = |a: Tone, r: Tone| {
            let word = |tone| PairWord {
                at: 0..1,
                word: String::new(),
                tone,
            };
            WordPair {
                answer: word(a),
                reference: word(r),
                same_form: true,
            }
            .is_close()
        };
        assert!(close(tone(Casual, Plain), tone(Neutral, Plain)));
        assert!(close(tone(Formal, Plain), tone(Neutral, Plain)));
        // 奥様, 奥さん.
        assert!(close(tone(Formal, Honorific), tone(Neutral, Honorific)));
        assert!(!close(tone(Casual, Plain), tone(Formal, Plain)));
        assert!(!close(tone(Rough, Plain), tone(Casual, Plain)));
        assert!(!close(tone(Neutral, Honorific), tone(Neutral, Plain)));
        assert!(!close(tone(Neutral, Honorific), tone(Neutral, Humble)));
        // 僕, 私.
        let boku = Tone {
            masculine: true,
            ..tone(Neutral, Plain)
        };
        assert!(!close(boku, tone(Neutral, Plain)));
    }

    #[test]
    fn a_word_of_several_families_is_read_beside_the_other() {
        let itadaku = word(0, 4, (1587290, "頂く", P::VerbGodanKu), &[]);
        let taberu = word(0, 3, (1358280, "食べる", P::VerbIchidan), &[]);
        let morau = word(0, 3, (1535910, "貰う", P::VerbGodanU), &[]);
        let tones = |a, b| members(a, b).map(|(x, y)| (x.tone, y.tone));
        let neutral = |respect| tone(WordRegister::Neutral, respect);
        let humble = Some((neutral(Respect::Humble), neutral(Respect::Plain)));
        assert_eq!(tones(&itadaku, &taberu), humble);
        assert_eq!(tones(&itadaku, &morau), humble);
        assert_eq!(tones(&taberu, &morau), None);
        assert_eq!(tones(&taberu, &taberu), None);
    }

    #[test]
    fn the_points_own_words_are_no_vocabulary() {
        let from = |at: usize| (0..5).map(|i| i >= at).collect::<Vec<_>>();
        assert!(bought(&["past", "suru-stem"], &from(2)).is_empty());
        // 買っ{た}: only the ending is the point's.
        assert_eq!(bought(&["past", "suru-stem"], &from(4)).len(), 1);
    }

    #[test]
    fn an_unlisted_word_or_two_for_one_is_left_alone() {
        let buy = book(word(2, 3, BUY, &["past"]));
        let read = book(word(2, 3, (1456360, "読む", P::VerbGodanMu), &["past"]));
        assert!(word_pairs("本を読んだ", &read, "本を買った", &buy, &[]).is_empty());
        assert!(word_pairs("本を買った", &buy, "本を買った", &buy, &[]).is_empty());
        let two = [
            word(0, 1, (1522150, "本", P::Noun), &[]),
            word(1, 1, (2029010, "を", P::Particle), &[]),
            word(2, 2, (1415870, "沢山", P::Adverb), &[]),
            word(4, 4, PURCHASE, &["past", "suru-stem"]),
        ];
        assert!(word_pairs("本を沢山購入した", &two, "本を買った", &buy, &[]).is_empty());
    }
}
