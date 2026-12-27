//! Words of a production answer with the basic meaning of a word of the
//! sentence it is compared with, in another tone: 購入した for 買った,
//! 召し上がる for 食べる. Only the words of `data/word-families.tsv`, written
//! by hand. The note describes the words ([`WordPair::note`]) and never says
//! that one can replace the other: a list can't know that of a sentence.

use std::ops::Range;

use jmdict_types::{Class, PartOfSpeech as P, WordEntry};

use super::compare::Diff;
use yomeru_api::SentenceWord;

/// A word of a family. An entry can be in several: いただく is the humble
/// "eat" and "receive".
struct Member {
    entry: u32,
    family: u8,
    /// Another reading of the entry with the same tone, or "": みんな of 皆.
    also: &'static str,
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
}

impl WordPair {
    /// What the tones of the two words are, where they differ: "購入する is
    /// formal. 買う is the everyday word."
    pub fn note(&self) -> String {
        [
            self.answer.describe(self.reference.tone),
            self.reference.describe(self.answer.tone),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairWord {
    /// Where it is in its sentence, in chars.
    pub at: Range<usize>,
    /// The dictionary form, in kana when the sentence writes it so.
    pub word: String,
    pub tone: Tone,
    /// A verb, する included: its respect is for who does it.
    pub verb: bool,
}

impl PairWord {
    /// A sentence on what this word has that a word of tone `other` hasn't,
    /// if anything.
    fn describe(&self, other: Tone) -> Option<String> {
        let Tone {
            register,
            respect,
            masculine,
        } = self.tone;
        let plain = respect == Respect::Plain && other.respect == Respect::Plain;
        let register = (register != other.register)
            .then_some(match register {
                WordRegister::Rough => Some("can sound rough or blunt"),
                WordRegister::Casual => Some("is casual"),
                WordRegister::Neutral => plain.then_some("is the everyday word"),
                WordRegister::Formal => Some("is formal"),
            })
            .flatten();
        let masculine = (masculine && !other.masculine).then_some("is mostly used by men");
        let respect = (respect != other.respect)
            .then_some(match (respect, self.verb) {
                (Respect::Plain, _) => None,
                (Respect::Honorific, true) => {
                    Some("is honorific: for what someone you respect does, never you")
                }
                (Respect::Honorific, false) => Some(
                    "is respectful: usually for other people, their family or things, \
                     or to address someone",
                ),
                (Respect::Humble, _) => Some("is humble: for what you or your side do"),
            })
            .flatten();
        let parts: Vec<&str> = [register, masculine, respect]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| format!("{} {}.", self.word, parts.join(" and ")))
    }
}

/// The most notes on one answer.
const MAX_NOTES: usize = 2;

/// What to say of the words of `answer` in another tone than those of the
/// `reference` it is compared with ([`word_pairs`]), `diff` being their
/// [`super::sentence_diff`]. A topic left out of that comparison is left out
/// here too: 僕は would get a note each time.
pub fn word_notes(
    answer: &str,
    answer_words: &[SentenceWord],
    reference: &str,
    reference_words: &[SentenceWord],
    in_point: &[bool],
    diff: &Diff,
) -> Vec<String> {
    let mut notes = Vec::new();
    for pair in word_pairs(
        answer,
        after_topic(answer_words, diff.a_optional.as_ref()),
        reference,
        after_topic(reference_words, diff.b_optional.as_ref()),
        in_point,
    ) {
        let note = pair.note();
        if !notes.contains(&note) {
            notes.push(note);
        }
    }
    notes.truncate(MAX_NOTES);
    notes
}

/// The words after a sentence's leading `topic`.
fn after_topic<'a>(words: &'a [SentenceWord], topic: Option<&Range<usize>>) -> &'a [SentenceWord] {
    let from = topic.map_or(0, |t| words.partition_point(|w| w.start < t.end));
    words.get(from..).unwrap_or_default()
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
    let word = |text: &str, w: &SentenceWord, m: &Member| {
        Some(PairWord {
            at: w.start..w.start + w.len,
            word: listed_form(text, w, m)?.to_owned() + if m.with_suru { "する" } else { "" },
            tone: m.tone,
            verb: m.with_suru || is_verb(&w.entry),
        })
    };
    Some(WordPair {
        answer: word(answer, a, of_a)?,
        reference: word(reference, r, of_r)?,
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

/// Whether `a` and `b` say the same in different tones (食べる, 召し上がる).
pub(super) fn same_family(a: &SentenceWord, b: &SentenceWord) -> bool {
    members(a, b).is_some()
}

/// Whether a noun is used as a verb, with する (購入した). An older server
/// doesn't say: then no.
pub(super) fn has_suru(w: &SentenceWord) -> bool {
    w.reasons
        .as_ref()
        .is_some_and(|r| r.iter().any(|r| r == "suru-stem"))
}

/// The dictionary form of `w` as `text` writes it, if it's one the list
/// speaks of. An entry can hold words of several tones: わたくしたち is in
/// 私たち's, おとっさん in お父さん's. So kana must be the entry's first reading
/// or the list's `also`, and the kana a form opens with must too (わたくし達).
fn listed_form<'a>(text: &str, w: &'a SentenceWord, m: &Member) -> Option<&'a str> {
    let written: String = text.chars().skip(w.start).take(w.len).collect();
    let first = w.entry.primary_reading();
    let forms = w.entry.kanji_forms.iter().map(|k| k.text.as_str());
    if written.chars().any(japanese_utils::is_kanji) {
        return forms
            .filter_map(|form| Some((written_as(&written, form)?, form)))
            // The longest, and the entry's first of those.
            .rev()
            .max_by_key(|&(len, _)| len)
            .map(|(_, form)| form)
            .filter(|form| {
                let opening: String = form
                    .chars()
                    .take_while(|&c| japanese_utils::is_kana(c))
                    .collect();
                hiragana(first).starts_with(&hiragana(&opening))
            });
    }
    let written = hiragana(&written);
    let is = |reading: &str| written_as(&written, &hiragana(reading)).is_some();
    // した, きた: no stem to compare.
    if is(first) || matches!(first, "する" | "くる") {
        return Some(first);
    }
    let also = |r: &&str| *r == m.also && is(r);
    w.entry
        .reading_forms
        .iter()
        .map(|r| r.text.as_str())
        .find(also)
}

/// How many chars of the dictionary form `form` the word `written` opens
/// with, when it is that form or a conjugation of it: all, or all but the last.
fn written_as(written: &str, form: &str) -> Option<usize> {
    let len = form.chars().count();
    if written.starts_with(form) {
        return Some(len);
    }
    let (last, _) = form.char_indices().next_back()?;
    (last > 0 && written.starts_with(form.get(..last)?)).then_some(len - 1)
}

fn hiragana(text: &str) -> String {
    text.chars()
        .map(japanese_utils::romaji::to_hiragana)
        .collect()
}

/// Whether an entry is first a verb.
pub(super) fn is_verb(e: &WordEntry) -> bool {
    e.senses
        .iter()
        .take(1)
        .flat_map(|s| s.pos.iter())
        .any(|p| p.class() == Some(Class::Verb))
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
    fn a_word_of_another_tone_is_found() {
        let found = bought(&["past", "polite", "suru-stem"], &[]);
        assert_eq!(found.len(), 1);
        let p = &found[0];
        assert_eq!(p.answer.tone, tone(WordRegister::Formal, Respect::Plain));
        assert_eq!(
            p.reference.tone,
            tone(WordRegister::Neutral, Respect::Plain)
        );
        assert_eq!((p.answer.at.clone(), p.reference.at.clone()), (2..8, 2..5));
        assert_eq!(p.note(), "購入する is formal. 買う is the everyday word.");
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
    fn the_note_says_only_what_differs() {
        use Respect::{Honorific, Humble, Plain};
        use WordRegister::{Casual, Formal, Neutral, Rough};
        let note = |a: (&str, Tone, bool), r: (&str, Tone, bool)| {
            let word = |(word, tone, verb): (&str, Tone, bool)| PairWord {
                at: 0..1,
                word: word.to_owned(),
                tone,
                verb,
            };
            WordPair {
                answer: word(a),
                reference: word(r),
            }
            .note()
        };
        let men = |t: Tone| Tone {
            masculine: true,
            ..t
        };
        let taberu = ("食べる", tone(Neutral, Plain), true);
        let meshiagaru = ("召し上がる", tone(Neutral, Honorific), true);
        let boku = ("僕", men(tone(Neutral, Plain)), false);
        let honorific = "召し上がる is honorific: for what someone you respect does, never you.";
        assert_eq!(note(meshiagaru, taberu), honorific);
        assert_eq!(note(taberu, meshiagaru), honorific);
        assert_eq!(
            note(("いただく", tone(Neutral, Humble), true), meshiagaru),
            format!("いただく is humble: for what you or your side do. {honorific}")
        );
        assert_eq!(
            note(("食う", men(tone(Rough, Plain)), true), taberu),
            "食う can sound rough or blunt and is mostly used by men. \
             食べる is the everyday word."
        );
        assert_eq!(
            note(boku, ("私", tone(Neutral, Plain), false)),
            "僕 is mostly used by men."
        );
        // Both are men's words, both respectful: only the register differs.
        assert_eq!(
            note(("俺", men(tone(Casual, Plain)), false), boku),
            "俺 is casual. 僕 is the everyday word."
        );
        assert_eq!(
            note(
                ("奥様", tone(Formal, Honorific), false),
                ("奥さん", tone(Neutral, Honorific), false)
            ),
            "奥様 is formal."
        );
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

    /// 私たち's entry, with the reading of another tone.
    fn we(start: usize, len: usize) -> SentenceWord {
        let mut w = word(start, len, (1311300, "私たち", P::Pronoun), &[]);
        w.entry
            .kanji_forms
            .push(KanjiElement::from_text("わたくし達"));
        w.entry.reading_forms = ["わたしたち", "わたくしたち"]
            .map(ReadingElement::from_reading)
            .into();
        w
    }

    #[test]
    fn a_form_of_another_tone_gets_no_note() {
        let ours = [word(0, 2, (1607050, "我々", P::Pronoun), &[])];
        let named = |text: &str| {
            let len = text.chars().count();
            word_pairs(text, &[we(0, len)], "我々", &ours, &[])
                .pop()
                .map(|p| p.answer.word)
        };
        assert_eq!(named("私たち").as_deref(), Some("私たち"));
        assert_eq!(named("わたしたち").as_deref(), Some("わたしたち"));
        assert_eq!(named("ワタシタチ").as_deref(), Some("わたしたち"));
        assert_eq!(named("わたくしたち"), None);
        assert_eq!(named("わたくし達"), None);
    }

    #[test]
    fn a_topic_that_can_go_hides_no_note() {
        let topic = [
            word(0, 1, (1521400, "僕", P::Pronoun), &[]),
            word(1, 1, (2028920, "は", P::Particle), &[]),
        ];
        let mut answer = topic.to_vec();
        answer.extend(
            book(word(2, 6, PURCHASE, &["past", "suru-stem"])).map(|mut w| {
                w.start += 2;
                w
            }),
        );
        let reference = book(word(2, 3, BUY, &["past"]));
        let (a, r) = ("僕は本を購入しました", "本を買った");
        let notes = |optional| {
            let d = super::super::sentence_diff(a, None, r, None, optional);
            word_notes(a, &answer, r, &reference, &[], &d)
        };
        assert_eq!(
            notes(true),
            ["購入する is formal. 買う is the everyday word."]
        );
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
