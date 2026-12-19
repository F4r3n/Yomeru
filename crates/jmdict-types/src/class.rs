//! Word classes: JMdict's part-of-speech tags, coarsely, as the segmenter
//! and the grammar matching read them.

use crate::{ArchivedPartOfSpeech, PartOfSpeech};

/// What a word is to its neighbours: the part of speech, coarsely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    Particle,
    Noun,
    NaAdjective,
    Verb,
    Adjective,
    /// Auxiliaries and the copula: だ, です, らしい, そうだ.
    Auxiliary,
    Adverb,
    Prefix,
    /// Suffixes and counters: さん, 的, 個.
    Suffix,
    /// この, その, 大きな.
    Prenominal,
    Conjunction,
    Interjection,
    Expression,
    /// No dictionary word: a name in katakana, a rare kanji.
    Unknown,
}

impl Class {
    /// Every class, in order.
    pub const ALL: [Class; 14] = [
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
}

/// A set of [`Class`]es, one bit each: an entry's, stored with it in
/// `jmdict.bin` ([`crate::WordEntry::classes`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ClassSet(u16);

impl ClassSet {
    pub const EMPTY: Self = Self(0);

    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u16 {
        self.0
    }

    pub const fn contains(self, c: Class) -> bool {
        self.0 & (1 << c as u16) != 0
    }

    pub fn insert(&mut self, c: Class) {
        self.0 |= 1 << c as u16;
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The classes held, in [`Class`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Class> {
        Class::ALL.into_iter().filter(move |&c| self.contains(c))
    }
}

impl FromIterator<Class> for ClassSet {
    fn from_iter<I: IntoIterator<Item = Class>>(iter: I) -> Self {
        let mut set = Self::EMPTY;
        for c in iter {
            set.insert(c);
        }
        set
    }
}

impl std::fmt::Debug for ClassSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// `class()` on a tag, owned or archived: one mapping for both.
macro_rules! tag_class {
    ($tag:ident) => {
        impl $tag {
            /// The class a word with this tag is, if the tag names one
            /// (`vt`, `vi` don't).
            pub fn class(&self) -> Option<Class> {
                use $tag as P;
                Some(match self {
                    P::Particle => Class::Particle,
                    P::Conjunction => Class::Conjunction,
                    P::Interjection => Class::Interjection,
                    P::Noun
                    | P::NounAdverbial
                    | P::NounTemporal
                    | P::NounProper
                    | P::Pronoun
                    | P::Numeric
                    | P::AdjectiveNo => Class::Noun,
                    P::AdjectiveNa => Class::NaAdjective,
                    P::Adjective | P::AdjectiveFormal => Class::Adjective,
                    P::Auxiliary | P::AuxiliaryAdjective | P::AuxiliaryVerb | P::Copula => {
                        Class::Auxiliary
                    }
                    P::Adverb | P::AdverbTo | P::AdjectiveT => Class::Adverb,
                    P::Prefix | P::NounPrefix => Class::Prefix,
                    P::Suffix | P::NounSuffix | P::Counter => Class::Suffix,
                    P::AdjectivePrenominal => Class::Prenominal,
                    P::Expression => Class::Expression,
                    P::VerbIchidan
                    | P::VerbIchidanS
                    | P::VerbGodanBu
                    | P::VerbGodanGu
                    | P::VerbGodanKu
                    | P::VerbGodanKuS
                    | P::VerbGodanMu
                    | P::VerbGodanNu
                    | P::VerbGodanRu
                    | P::VerbGodanRuIrr
                    | P::VerbGodanSu
                    | P::VerbGodanTsu
                    | P::VerbGodanU
                    | P::VerbGodanUS
                    | P::VerbGodanUru
                    | P::VerbGodanAru
                    | P::VerbSuru
                    | P::VerbSuruS
                    | P::VerbSuruC
                    | P::VerbKuru
                    | P::VerbNu
                    | P::VerbRu
                    | P::VerbUnclassified => Class::Verb,
                    P::VerbTransitive | P::VerbIntransitive | P::Unknown => return None,
                })
            }
        }
    };
}

tag_class!(PartOfSpeech);
tag_class!(ArchivedPartOfSpeech);
