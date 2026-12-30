//! The features the learned weights are on: of a word of the lattice, of a
//! pair of neighbours, of the sentence's end. The shipped weights are keyed
//! by [`Feat::key`]: a change to a key, or to what it is made of, needs them
//! trained again.

// The indices are of the features' own tables.
#![allow(clippy::indexing_slicing)]

use std::collections::HashMap;

use deinflect::Reason;

use super::{AFTER_NUMBER, CLASSES, Class, Node, START, state};

/// Hashes a `u64` feature key as itself: [`key`] already mixes its bits,
/// and the decoder looks a weight up for every pair of neighbours.
#[derive(Default, Clone, Copy)]
pub(super) struct KeyHasher(u64);

impl std::hash::Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        // Only `u64` keys are hashed; fold anything else in all the same.
        for &b in bytes {
            self.0 = mix(self.0, u64::from(b));
        }
    }

    fn write_u64(&mut self, k: u64) {
        self.0 = k;
    }
}

pub(super) type Weights = HashMap<u64, f64, std::hash::BuildHasherDefault<KeyHasher>>;

const T_CLASS: u64 = 1;
const T_SCRIPT: u64 = 2;
const T_LEN: u64 = 3;
const T_CONJ: u64 = 4;
const T_FREQ: u64 = 5;
const T_FLAG: u64 = 6;
const T_LEX: u64 = 7;
const T_PAIR: u64 = 8;
const T_PAIR_LEFT_LEX: u64 = 9;
const T_PAIR_RIGHT_LEX: u64 = 10;
const T_PAIR_LEX: u64 = 11;
const T_END: u64 = 12;
const T_END_LEX: u64 = 13;

/// splitmix64 of `a` combined with `b`.
pub(super) fn mix(a: u64, b: u64) -> u64 {
    let mut z = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn key(tag: u64, parts: &[u64]) -> u64 {
    parts.iter().fold(mix(tag, 0x5EED), |h, &p| mix(h, p))
}

fn hash_str(s: &str) -> u64 {
    // FNV-1a.
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The script of a surface. The numbers are part of the feature keys:
/// changing one needs the weights trained again.
#[derive(Clone, Copy)]
#[repr(u64)]
pub(super) enum Script {
    /// Hiragana, or both kana.
    Kana = 0,
    Katakana = 1,
    Kanji = 2,
    Mixed = 3,
}

impl Script {
    fn name(self) -> &'static str {
        match self {
            Self::Kana => "kana",
            Self::Katakana => "katakana",
            Self::Kanji => "kanji",
            Self::Mixed => "mixed",
        }
    }
}

fn script(chars: &[char]) -> Script {
    if chars
        .iter()
        .all(|&c| japanese_utils::is_katakana(c) || c == 'ー')
    {
        Script::Katakana
    } else if chars.iter().all(|&c| japanese_utils::is_kana(c)) {
        Script::Kana
    } else if chars.iter().all(|&c| japanese_utils::is_kanji(c)) {
        Script::Kanji
    } else {
        Script::Mixed
    }
}

fn freq_band(f: i32) -> u64 {
    match f {
        i32::MIN..=0 => 0,
        1..=299 => 1,
        300..=599 => 2,
        600..=999 => 3,
        _ => 4,
    }
}

/// Whether a node is a word of its own to the features (Kudo's lexicalised
/// words): a function word, or an expression written in kana. (Leaving the
/// expressions out made no difference to the split and lost 1.3 points
/// of right entries.)
fn lexical(node: &Node, surface: &[char]) -> bool {
    // Not a ます-stem: ではあり|得ない isn't ではある, which the corpus
    // keeps whole.
    if node.reasons.contains(Reason::MasuStem) {
        return false;
    }
    match node.class {
        Class::Particle
        | Class::Auxiliary
        | Class::Suffix
        | Class::Prefix
        | Class::Conjunction
        | Class::Interjection => node.entry.is_some(),
        Class::Expression => surface.iter().all(|&c| japanese_utils::is_kana(c)),
        _ => false,
    }
}

/// A node with what the features need, worked out once.
pub(super) struct Info {
    pub(super) start: usize,
    pub(super) idx: usize,
    pub(super) class: usize,
    /// The state it leaves (a する noun with する is a verb).
    pub(super) next_state: usize,
    /// Its function word's key, if it is one: its own last feature, and
    /// what its pairs read.
    pub(super) lex: Option<u64>,
    script: Script,
    /// Its length, up to 4.
    len: u64,
    conjugated: bool,
    freq: u64,
    /// Bit `i` set when the node has flag `FLAGS[i]`.
    flags: u8,
    /// Hand cost (without connections).
    pub(super) base: f64,
}

const FLAGS: [&str; 7] = [
    "phrase",
    "particle_head",
    "kana_head",
    "kanji_expression",
    "unknown",
    "imperative",
    "masu_stem",
];

fn flags(node: &Node) -> [bool; 7] {
    [
        node.phrase,
        node.particle_head,
        node.kana_head,
        node.kanji_expression,
        node.entry.is_none(),
        node.reasons.contains(Reason::Imperative),
        node.reasons.contains(Reason::MasuStem),
    ]
}

/// A feature, by what its key is made of: decoding reads its key, training
/// also its name. A function word goes by its `T_LEX` key.
#[derive(Clone, Copy)]
pub(super) enum Feat {
    Class(usize),
    Script(usize, Script),
    Len(usize, u64),
    Conj(usize, bool),
    Freq(usize, u64),
    Flag(usize),
    Word(u64),
    Pair(usize, usize),
    PairLeftLex(u64, usize),
    PairRightLex(usize, u64),
    PairLex(u64, u64),
    End(usize),
    EndLex(u64),
}

impl Feat {
    pub(super) fn key(self) -> u64 {
        let s = |s: usize| s as u64;
        match self {
            Self::Class(c) => key(T_CLASS, &[s(c)]),
            Self::Script(c, v) => key(T_SCRIPT, &[s(c), v as u64]),
            Self::Len(c, v) => key(T_LEN, &[s(c), v]),
            Self::Conj(c, v) => key(T_CONJ, &[s(c), u64::from(v)]),
            Self::Freq(c, v) => key(T_FREQ, &[s(c), v]),
            Self::Flag(i) => key(T_FLAG, &[s(i)]),
            Self::Word(l) => l,
            Self::Pair(p, c) => key(T_PAIR, &[s(p), s(c)]),
            Self::PairLeftLex(l, c) => key(T_PAIR_LEFT_LEX, &[l, s(c)]),
            Self::PairRightLex(p, r) => key(T_PAIR_RIGHT_LEX, &[s(p), r]),
            Self::PairLex(l, r) => key(T_PAIR_LEX, &[l, r]),
            Self::End(p) => key(T_END, &[s(p)]),
            Self::EndLex(l) => key(T_END_LEX, &[l]),
        }
    }

    /// Its name for the report; `word` names a function word by its key.
    pub(super) fn name(self, word: impl Fn(u64) -> String) -> String {
        match self {
            Self::Class(c) => format!("class {}", state_name(c)),
            Self::Script(c, v) => format!("{} script {}", state_name(c), v.name()),
            Self::Len(c, v) => format!("{} len {v}", state_name(c)),
            Self::Conj(c, v) => format!("{} conjugated {v}", state_name(c)),
            Self::Freq(c, v) => format!("{} freq band {v}", state_name(c)),
            Self::Flag(i) => format!("flag {}", FLAGS[i]),
            Self::Word(l) => format!("word {}", word(l)),
            Self::Pair(p, c) => format!("{} → {}", state_name(p), state_name(c)),
            Self::PairLeftLex(l, c) => format!("{} → {}", word(l), state_name(c)),
            Self::PairRightLex(p, r) => format!("{} → {}", state_name(p), word(r)),
            Self::PairLex(l, r) => format!("{} → {}", word(l), word(r)),
            Self::End(p) => format!("{} → END", state_name(p)),
            Self::EndLex(l) => format!("{} → END", word(l)),
        }
    }
}

impl Info {
    /// Its own features, in the order their weights are summed: the sum
    /// must not change with how they are kept.
    pub(super) fn features(&self) -> impl Iterator<Item = Feat> + '_ {
        let c = self.class;
        let flags = (0..FLAGS.len())
            .filter(|&i| self.flags & (1 << i) != 0)
            .map(Feat::Flag);
        [
            Feat::Class(c),
            Feat::Script(c, self.script),
            Feat::Len(c, self.len),
            Feat::Conj(c, self.conjugated),
            Feat::Freq(c, self.freq),
        ]
        .into_iter()
        .chain(flags)
        .chain(self.lex.map(Feat::Word))
    }
}

pub(super) fn info(chars: &[char], start: usize, idx: usize, node: &Node) -> Info {
    let surface = chars.get(start..start + node.len).unwrap_or_default();
    let class = state(node.class);
    let flags = flags(node)
        .into_iter()
        .enumerate()
        .filter(|&(_, on)| on)
        .fold(0u8, |bits, (i, _)| bits | 1 << i);
    let lex = lexical(node, surface).then(|| key(T_LEX, &[class as u64, hash_str(&node.base)]));
    let next_state = if node.reasons.contains(Reason::SuruStem) {
        state(Class::Verb)
    } else {
        class
    };
    Info {
        start,
        idx,
        class,
        next_state,
        lex,
        script: script(surface),
        len: node.len.min(4) as u64,
        conjugated: !node.reasons.is_empty(),
        freq: freq_band(node.freq),
        flags,
        base: f64::from(node.cost),
    }
}

fn state_name(s: usize) -> String {
    match CLASSES.get(s) {
        Some(c) => format!("{c:?}"),
        None if s == START => "START".to_owned(),
        None if s == AFTER_NUMBER => "NUMBER".to_owned(),
        None => "?".to_owned(),
    }
}

/// What the previous step leaves: a state, and the function word read if
/// it was one.
#[derive(Clone, Copy)]
pub(super) struct Prev {
    pub(super) state: usize,
    pub(super) lex: Option<u64>,
}

pub(super) fn pair_features(prev: Prev, cur: &Info, mut f: impl FnMut(Feat)) {
    f(Feat::Pair(prev.state, cur.class));
    if let Some(l) = prev.lex {
        f(Feat::PairLeftLex(l, cur.class));
    }
    if let Some(r) = cur.lex {
        f(Feat::PairRightLex(prev.state, r));
        if let Some(l) = prev.lex {
            f(Feat::PairLex(l, r));
        }
    }
}

pub(super) fn same_prev(a: Prev, b: Prev) -> bool {
    a.state == b.state && a.lex == b.lex
}

pub(super) fn end_features(prev: Prev, mut f: impl FnMut(Feat)) {
    f(Feat::End(prev.state));
    if let Some(l) = prev.lex {
        f(Feat::EndLex(l));
    }
}
