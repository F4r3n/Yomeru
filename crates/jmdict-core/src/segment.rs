//! The words of a sentence, as the cheapest path through every word that
//! could start at each char: a lattice, as MeCab builds, with costs set by
//! hand from what JMdict knows (part of speech, frequency tags, kana or
//! kanji) instead of trained on a corpus.
//!
//! Taking the longest word at each point reads がある as があ|る and はい
//! where は|い was meant; weighing whole paths prefers two common words over
//! a rare one and a leftover kana. `tests/segmentation.rs` scores it against
//! the Tanaka corpus.

use deinflect::Reasons;
use jmdict_types::ArchivedWordEntry;

use crate::dictionary::FstWalk;

mod candidates;
mod costs;
mod decode;
mod entries;
pub mod learned;
mod nodes;
mod numbers;
mod split;
mod verbs;

pub use costs::Costs;
pub use entries::{classes, na_adjective_first, takes_suru, transitive};
pub use split::{split_expression, split_no_compound, split_phrase};
pub use verbs::masu_stem_verbs;

use candidates::*;
use decode::*;
use entries::*;
use nodes::*;
use numbers::*;
use split::*;
use verbs::*;

/// The longest word tried, in chars.
const MAX_WORD_CHARS: usize = 20;

pub use jmdict_types::{Class, ClassSet};

const CLASSES: [Class; 14] = [
    Class::Particle,
    Class::Noun,
    Class::NaAdjective,
    Class::Verb,
    Class::Adjective,
    Class::Auxiliary,
    Class::Adverb,
    Class::Prefix,
    Class::Suffix,
    Class::Prenominal,
    Class::Conjunction,
    Class::Interjection,
    Class::Expression,
    Class::Unknown,
];

/// A lattice state: the class of the word just read, or the start of a
/// clause (the sentence's start, or past punctuation).
const START: usize = CLASSES.len();
/// Past a number written in digits (3月): counters follow as after a noun.
const AFTER_NUMBER: usize = CLASSES.len() + 1;
const STATES: usize = CLASSES.len() + 2;

/// One word of a sentence.
#[derive(Clone)]
pub struct Word {
    /// Position and length in chars.
    pub start: usize,
    pub len: usize,
    /// The entry read here; `None` for text no word covers.
    pub entry: Option<&'static ArchivedWordEntry>,
    /// The dictionary form looked up: 食べる for 食べさせられた.
    pub base: String,
    /// How the text is conjugated from `base`: causative, passive, past.
    pub reasons: Reasons,
    pub class: Class,
    /// Chars the text shares with `base` before its conjugated ending: 2
    /// for 食べ|させられた, 1 for 飲|みたい. `len` when not conjugated.
    pub stem: usize,
    /// Chars before where grammar attaches: the stem, and for a godan verb
    /// its row kana too (飲み|たい), for a noun with する its し
    /// (勉強し|ました). `len` when not conjugated.
    pub attach: usize,
    /// An expression JMdict lists whole that is a phrase of words, kanji
    /// and particle (と言う, 雨が降る): [`split_phrase`] gives its words.
    pub phrase: bool,
}

impl Word {
    /// An unconjugated word, written as `base`.
    fn whole(
        start: usize,
        len: usize,
        base: String,
        entry: Option<&'static Entry>,
        class: Class,
    ) -> Self {
        Self {
            start,
            len,
            entry,
            base,
            reasons: Reasons::EMPTY,
            class,
            stem: len,
            attach: len,
            phrase: false,
        }
    }

    /// The char after its last.
    pub fn end(&self) -> usize {
        self.start + self.len
    }
}

/// A dictionary entry as the lattice reads it.
pub type Entry = ArchivedWordEntry;

fn state(c: Class) -> usize {
    CLASSES.iter().position(|&k| k == c).unwrap_or(START)
}

/// The state a char no word holds leaves: past digits, a counter may
/// follow as after a noun.
fn gap_state(c: char) -> usize {
    if c.is_ascii_digit() || ('０'..='９').contains(&c) {
        AFTER_NUMBER
    } else {
        START
    }
}

/// The run of chars a word can hold from the start of `rest`.
fn word_run(rest: &[char]) -> &[char] {
    let len = rest.iter().take_while(|&&c| wordy(c)).count();
    rest.get(..len).unwrap_or_default()
}

/// A char a word can hold. Punctuation, digits and Latin letters end words.
fn wordy(c: char) -> bool {
    japanese_utils::is_kanji(c)
        || japanese_utils::is_kana(c)
        || matches!(c, '々' | '〆' | 'ヵ' | 'ヶ')
}

/// The words of `sentence`, in order. Text outside words (punctuation,
/// Latin letters, a number no word takes in: 2人 is one, 100 of 100人 isn't)
/// isn't listed; Japanese text no dictionary word covers is, with no entry.
///
/// Where words split is the learned model's ([`learned`]); what each word
/// is, the hand costs' ([`segment_with`]).
pub fn segment(sentence: &str) -> Vec<Word> {
    // Feature `train`: the model at `SEG_MODEL` instead, to score one.
    #[cfg(feature = "train")]
    if let Some(model) = learned::env_model() {
        return model.segment(sentence);
    }
    learned::builtin().segment(sentence)
}

/// A word the lattice weighs at a char ([`candidates_at`]).
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct Candidate {
    /// In chars.
    pub len: usize,
    pub class: Class,
    /// Its node cost, without the connections.
    pub cost: i32,
    /// Its entry's headword, or the form read when it has none.
    pub headword: String,
}

/// The candidates the lattice weighs at char `at` of `sentence`: for
/// tuning the costs.
#[doc(hidden)]
pub fn candidates_at(sentence: &str, at: usize, costs: &Costs) -> Vec<Candidate> {
    let chars: Vec<char> = sentence.chars().collect();
    let rest = chars.get(at..).unwrap_or_default();
    let run = word_run(rest);
    if run.is_empty() {
        return Vec::new();
    }
    let mut walk = FstWalk::default();
    let mut deinflector = deinflect::Deinflector::default();
    let mut found = candidates(costs, run, &mut walk, &mut deinflector);
    mid_imperative(costs, &mut found, rest);
    found
        .into_iter()
        .map(|n| {
            let headword = n
                .entry
                .map_or_else(|| n.base.clone(), |e| e.headword().to_owned());
            Candidate {
                len: n.len,
                class: n.class,
                cost: n.cost,
                headword,
            }
        })
        .collect()
}

/// [`segment`] with other costs, for tuning them.
pub fn segment_with(sentence: &str, costs: &Costs) -> Vec<Word> {
    let chars: Vec<char> = sentence.chars().collect();
    let nodes = lattice_nodes(&chars, costs);
    hand_decode(&chars, &nodes, costs)
}

/// [`segment`] and [`segment_with`] at the default costs, from one
/// lattice: the candidates are most of the work, and the sentence
/// breakdown wants both readings.
pub fn segment_and_hand(sentence: &str) -> (Vec<Word>, Vec<Word>) {
    #[cfg(feature = "train")]
    if let Some(model) = learned::env_model() {
        return model.segment_and_hand(sentence, &Costs::default());
    }
    learned::builtin().segment_and_hand(sentence, &Costs::default())
}

/// How many candidates the lattice weighs over `sentence`: for timing
/// their generation alone.
#[doc(hidden)]
pub fn lattice_size(sentence: &str) -> usize {
    let chars: Vec<char> = sentence.chars().collect();
    lattice_nodes(&chars, &Costs::default())
        .iter()
        .map(Vec::len)
        .sum()
}

/// The test dictionary's first entry spelled `form`.
#[cfg(test)]
fn test_entry(form: &str) -> &'static ArchivedWordEntry {
    crate::tests::ensure_test_dict();
    crate::lookup(form)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no entry {form}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_leave_the_after_number_state() {
        assert_eq!(gap_state('3'), AFTER_NUMBER);
        assert_eq!(gap_state('３'), AFTER_NUMBER);
        assert_eq!((gap_state('、'), gap_state('a')), (START, START));
    }

    #[test]
    fn a_word_run_stops_at_punctuation_digits_and_latin() {
        let chars: Vec<char> = "本を々、3本abc".chars().collect();
        assert_eq!(word_run(&chars), ['本', 'を', '々']);
        assert!(word_run(chars.get(3..).unwrap()).is_empty());
        assert!(word_run(&[]).is_empty());
    }

    #[test]
    fn a_class_is_its_state() {
        assert_eq!(state(Class::Noun), 1);
        assert_eq!(state(Class::Unknown), CLASSES.len() - 1);
    }
}
