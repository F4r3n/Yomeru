//! Learning corrections to the lattice's costs from a segmented corpus:
//! an averaged structured perceptron (Collins 2002) over the word lattice,
//! as MeCab learns its costs with a CRF (Kudo, Yamamoto & Matsumoto 2004),
//! trained on partial annotation (Neubig, Nakata & Mori 2011): only the
//! boundaries the corpus is trusted on constrain a sentence.
//!
//! A path costs what [`super::segment_with`] gives it (node and connection
//! costs) plus learned weights on features of its words and of each pair of
//! neighbours. Every weight starts at 0, so training starts from the
//! hand-tuned lattice and only moves where the corpus disagrees with it.
//! Function words (particles, auxiliaries, affixes, conjunctions, kana
//! expressions) are features of their own, Kudo's lexicalisation; other
//! words go by class.
//!
//! The decoding is over nodes, not over (position, class) as in
//! [`super::segment_with`]: a pair feature needs the previous word itself.
//!
//! [`super::segment`] reads with the weights in `data/segment-weights.bin`
//! ([`builtin`]), trained by `tests/segmentation.rs`'s `train_segmenter`
//! (feature `train`, which also brings the training itself).

// Positions and indices all come from the lattice built on the same chars:
// an out-of-range one is a bug in it.
#![allow(clippy::indexing_slicing)]
// Feature names, for the training report only.
#![cfg_attr(not(feature = "train"), allow(dead_code))]

use std::collections::HashMap;
use std::fmt::Write as _;

use deinflect::Reason;

use super::{
    AFTER_NUMBER, CLASSES, Class, Costs, Node, START, Word, hand_decode, lattice_nodes, state,
    word_of, wordy,
};

/// Hashes a `u64` feature key as itself: [`key`] already mixes its bits,
/// and the decoder looks a weight up for every pair of neighbours.
#[derive(Default, Clone, Copy)]
pub struct KeyHasher(u64);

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

type Weights = HashMap<u64, f64, std::hash::BuildHasherDefault<KeyHasher>>;

/// What the corpus says of the boundary before char `p` of a sentence.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Boundary {
    /// Not annotated, or a matter of convention: either way.
    Free,
    /// A word must start (or end) here.
    Required,
    /// Inside a word: none may start or end here.
    Forbidden,
}

/// One training sentence: its text and a [`Boundary`] per char position
/// (`chars + 1` of them).
pub struct Example {
    pub sentence: String,
    pub bounds: Vec<Boundary>,
}

/// The learned weights.
#[derive(Default)]
pub struct Model {
    w: Weights,
    /// Feature names, for the report.
    names: HashMap<u64, String>,
}

/// Training settings.
pub struct Settings {
    pub epochs: usize,
    /// Cost units a weight moves per update.
    pub step: f64,
}

/// Training progress after an epoch.
pub struct Epoch {
    pub epoch: usize,
    /// Sentences whose best path broke a constraint (updates made).
    pub wrong: usize,
    /// Sentences with no path meeting their constraints (skipped).
    pub unreachable: usize,
    pub seen: usize,
}

// ── Features ─────────────────────────────────────────────────────────────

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
fn mix(a: u64, b: u64) -> u64 {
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

/// The script of a surface: 0 kana only, 1 katakana only, 2 kanji only, 3
/// mixed.
fn script(chars: &[char]) -> u64 {
    if chars
        .iter()
        .all(|&c| japanese_utils::is_katakana(c) || c == 'ー')
    {
        1
    } else if chars.iter().all(|&c| japanese_utils::is_kana(c)) {
        0
    } else if chars.iter().all(|&c| japanese_utils::is_kanji(c)) {
        2
    } else {
        3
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
struct Info {
    start: usize,
    idx: usize,
    class: usize,
    /// The state it leaves (a する noun with する is a verb).
    next_state: usize,
    lex: Option<u64>,
    /// Its own features.
    unigram: Vec<u64>,
    /// Hand cost (without connections).
    base: f64,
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

fn info(chars: &[char], start: usize, idx: usize, node: &Node) -> Info {
    let surface = chars.get(start..start + node.len).unwrap_or_default();
    let class = state(node.class);
    let c = class as u64;
    // Five keys, a flag's each, and the lexical one: sized once.
    let mut unigram = Vec::with_capacity(5 + FLAGS.len() + 1);
    unigram.extend([
        key(T_CLASS, &[c]),
        key(T_SCRIPT, &[c, script(surface)]),
        key(T_LEN, &[c, node.len.min(4) as u64]),
        key(T_CONJ, &[c, u64::from(!node.reasons.is_empty())]),
        key(T_FREQ, &[c, freq_band(node.freq)]),
    ]);
    for (i, on) in flags(node).into_iter().enumerate() {
        if on {
            unigram.push(key(T_FLAG, &[i as u64]));
        }
    }
    let lex = lexical(node, surface).then(|| key(T_LEX, &[c, hash_str(&node.base)]));
    unigram.extend(lex);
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
        unigram,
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

fn lex_name(node: &Node) -> String {
    format!("{}:{:?}", node.base, node.class)
}

/// The names of a node's unigram features, as [`info`] makes them.
fn unigram_names(chars: &[char], start: usize, node: &Node) -> Vec<(u64, String)> {
    let surface = chars.get(start..start + node.len).unwrap_or_default();
    let class = state(node.class);
    let c = class as u64;
    let cn = state_name(class);
    let mut out = vec![
        (key(T_CLASS, &[c]), format!("class {cn}")),
        (
            key(T_SCRIPT, &[c, script(surface)]),
            format!(
                "{cn} script {}",
                ["kana", "katakana", "kanji", "mixed"][script(surface) as usize]
            ),
        ),
        (
            key(T_LEN, &[c, node.len.min(4) as u64]),
            format!("{cn} len {}", node.len.min(4)),
        ),
        (
            key(T_CONJ, &[c, u64::from(!node.reasons.is_empty())]),
            format!("{cn} conjugated {}", !node.reasons.is_empty()),
        ),
        (
            key(T_FREQ, &[c, freq_band(node.freq)]),
            format!("{cn} freq band {}", freq_band(node.freq)),
        ),
    ];
    for (i, on) in flags(node).into_iter().enumerate() {
        if on {
            out.push((key(T_FLAG, &[i as u64]), format!("flag {}", FLAGS[i])));
        }
    }
    if lexical(node, surface) {
        out.push((
            key(T_LEX, &[c, hash_str(&node.base)]),
            format!("word {}", lex_name(node)),
        ));
    }
    out
}

/// What the previous step leaves: a state, and the function word read if
/// it was one.
#[derive(Clone, Copy)]
struct Prev {
    state: usize,
    lex: Option<u64>,
}

fn pair_keys(prev: Prev, cur: &Info, out: &mut Vec<u64>) {
    let (p, c) = (prev.state as u64, cur.class as u64);
    out.push(key(T_PAIR, &[p, c]));
    if let Some(l) = prev.lex {
        out.push(key(T_PAIR_LEFT_LEX, &[l, c]));
    }
    if let Some(r) = cur.lex {
        out.push(key(T_PAIR_RIGHT_LEX, &[p, r]));
        if let Some(l) = prev.lex {
            out.push(key(T_PAIR_LEX, &[l, r]));
        }
    }
}

fn same_prev(a: Prev, b: Prev) -> bool {
    a.state == b.state && a.lex == b.lex
}

fn end_keys(prev: Prev, out: &mut Vec<u64>) {
    out.push(key(T_END, &[prev.state as u64]));
    if let Some(l) = prev.lex {
        out.push(key(T_END_LEX, &[l]));
    }
}

/// Orders two ways by cost, then, as [`super::segment_with`] breaks ties,
/// by the state they leave: the lowest wins. Equal ways keep their order.
fn tie_break(a: (f64, Prev), b: (f64, Prev)) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.state.cmp(&b.1.state))
}

// ── Lattice ──────────────────────────────────────────────────────────────

/// One way into a position: a node ending there, a step over a char no
/// word holds, or the sentence's start.
#[derive(Clone, Copy)]
enum Step {
    Begin,
    /// A char no word holds, at `pos - 1`.
    Gap,
    /// The `i`th entry of `Lattice::infos`.
    Node(usize),
}

#[derive(Clone, Copy)]
struct Best {
    cost: f64,
    step: Step,
    /// The best way into the step's start (position, index in `ways`).
    from: Option<(usize, usize)>,
    prev: Prev,
}

struct Lattice {
    chars: Vec<char>,
    nodes: Vec<Vec<Node>>,
    infos: Vec<Info>,
    /// The infos starting at each char.
    by_start: Vec<Vec<usize>>,
}

impl Lattice {
    fn new(sentence: &str, costs: &Costs) -> Self {
        let chars: Vec<char> = sentence.chars().collect();
        let nodes = lattice_nodes(&chars, costs);
        Self::from_nodes(chars, nodes)
    }

    /// The lattice over `nodes`, the candidates at each char of `chars`.
    fn from_nodes(chars: Vec<char>, nodes: Vec<Vec<Node>>) -> Self {
        let mut infos = Vec::with_capacity(nodes.iter().map(Vec::len).sum());
        let mut by_start = vec![Vec::new(); chars.len()];
        for (start, here) in nodes.iter().enumerate() {
            if let Some(list) = by_start.get_mut(start) {
                *list = (infos.len()..infos.len() + here.len()).collect();
            }
            infos.extend(
                here.iter()
                    .enumerate()
                    .map(|(idx, node)| info(&chars, start, idx, node)),
            );
        }
        Self {
            chars,
            nodes,
            infos,
            by_start,
        }
    }

    fn node(&self, i: &Info) -> &Node {
        &self.nodes[i.start][i.idx]
    }

    /// Whether `i` meets `bounds`: no word edge where one is forbidden, no
    /// required boundary inside it.
    fn allowed(i: &Info, len: usize, bounds: &[Boundary]) -> bool {
        let at = |p: usize| bounds.get(p).copied().unwrap_or(Boundary::Free);
        at(i.start) != Boundary::Forbidden
            && at(i.start + len) != Boundary::Forbidden
            && (i.start + 1..i.start + len).all(|p| at(p) != Boundary::Required)
    }

    /// The cheapest path under `model`, meeting `bounds` if given: the
    /// infos read, in order. `None` if no path meets them.
    fn decode(
        &self,
        model: &Model,
        costs: &Costs,
        bounds: Option<&[Boundary]>,
    ) -> Option<Vec<usize>> {
        let n = self.chars.len();
        // The ways into each position: one per node ending there (its
        // best way in), so a pair feature sees the previous word itself.
        let mut ways: Vec<Vec<Best>> = vec![Vec::new(); n + 1];
        ways[0].push(Best {
            cost: 0.0,
            step: Step::Begin,
            from: None,
            prev: Prev {
                state: START,
                lex: None,
            },
        });
        let mut keys = Vec::new();
        // The hand costs' pass has no weights: skip building the keys.
        let learned = !model.w.is_empty();
        let uni: Vec<f64> = self
            .infos
            .iter()
            .map(|i| {
                let w = if learned {
                    i.unigram.iter().map(|k| model.weight(*k)).sum()
                } else {
                    0.0
                };
                i.base + w
            })
            .collect();
        for at in 0..n {
            if ways[at].is_empty() {
                continue;
            }
            let c = self.chars[at];
            if !wordy(c) {
                let (bi, best) = ways[at]
                    .iter()
                    .enumerate()
                    .min_by(|a, b| tie_break((a.1.cost, a.1.prev), (b.1.cost, b.1.prev)))
                    .map(|(i, b)| (i, *b))?;
                let next = if c.is_ascii_digit() || ('０'..='９').contains(&c) {
                    AFTER_NUMBER
                } else {
                    START
                };
                ways[at + 1].push(Best {
                    cost: best.cost,
                    step: Step::Gap,
                    from: Some((at, bi)),
                    prev: Prev {
                        state: next,
                        lex: None,
                    },
                });
                continue;
            }
            for &ii in &self.by_start[at] {
                let info = &self.infos[ii];
                let node = self.node(info);
                if bounds.is_some_and(|b| !Self::allowed(info, node.len, b)) {
                    continue;
                }
                let mut best: Option<Best> = None;
                for (wi, way) in ways[at].iter().enumerate() {
                    let hand_prev = if way.prev.state == AFTER_NUMBER {
                        state(Class::Noun)
                    } else {
                        way.prev.state
                    };
                    let pair = if learned {
                        keys.clear();
                        pair_keys(way.prev, info, &mut keys);
                        keys.iter().map(|k| model.weight(*k)).sum()
                    } else {
                        0.0
                    };
                    let cost =
                        way.cost + f64::from(costs.connection(hand_prev, node)) + uni[ii] + pair;
                    if best.is_none_or(|b| {
                        // The previous state of `b`'s way: ties go to the
                        // lowest, as in `segment_with`.
                        let b_prev = ways[at][b.from.map_or(0, |f| f.1)].prev;
                        tie_break((cost, way.prev), (b.cost, b_prev)).is_lt()
                    }) {
                        best = Some(Best {
                            cost,
                            step: Step::Node(ii),
                            from: Some((at, wi)),
                            prev: Prev {
                                state: info.next_state,
                                lex: info.lex,
                            },
                        });
                    }
                }
                if let Some(b) = best {
                    // What follows sees a way only through its `Prev`: of
                    // two with the same, only the cheaper can be on the
                    // best path (ties keep the first, as before).
                    let to = &mut ways[at + node.len];
                    match to.iter_mut().find(|w| same_prev(w.prev, b.prev)) {
                        Some(w) if b.cost < w.cost => *w = b,
                        Some(_) => {}
                        None => to.push(b),
                    }
                }
            }
        }
        let (mut wi, _) = ways[n]
            .iter()
            .enumerate()
            .map(|(i, w)| {
                keys.clear();
                end_keys(w.prev, &mut keys);
                (
                    i,
                    w.cost + keys.iter().map(|k| model.weight(*k)).sum::<f64>(),
                    w.prev,
                )
            })
            .min_by(|a, b| tie_break((a.1, a.2), (b.1, b.2)))
            .map(|(i, cost, _)| (i, cost))?;
        let mut pos = n;
        let mut path = Vec::new();
        loop {
            let b = ways[pos][wi];
            if let Step::Node(ii) = b.step {
                path.push(ii);
            }
            match b.from {
                Some((p, w)) => (pos, wi) = (p, w),
                None => break,
            }
        }
        path.reverse();
        Some(path)
    }

    /// The features of `path` with their counts, named.
    fn path_features(&self, path: &[usize]) -> HashMap<u64, (f64, String)> {
        let mut out: HashMap<u64, (f64, String)> = HashMap::new();
        let mut add = |k: u64, name: String| {
            out.entry(k).or_insert((0.0, name)).0 += 1.0;
        };
        let mut prev = Prev {
            state: START,
            lex: None,
        };
        let mut prev_name = "START".to_owned();
        let mut prev_end = 0;
        for &ii in path {
            let info = &self.infos[ii];
            let node = self.node(info);
            // Chars no word holds between the two: the state they leave.
            if info.start > prev_end {
                let gap = &self.chars[prev_end..info.start];
                let digit = gap
                    .last()
                    .is_some_and(|c| c.is_ascii_digit() || ('０'..='９').contains(c));
                prev = Prev {
                    state: if digit { AFTER_NUMBER } else { START },
                    lex: None,
                };
                prev_name = state_name(prev.state);
            }
            for (k, name) in unigram_names(&self.chars, info.start, node) {
                add(k, name);
            }
            let cur_name = state_name(info.class);
            let cur_lex = info.lex.map(|_| lex_name(node));
            add(
                key(T_PAIR, &[prev.state as u64, info.class as u64]),
                format!("{prev_name} → {cur_name}"),
            );
            if let Some(l) = prev.lex {
                add(
                    key(T_PAIR_LEFT_LEX, &[l, info.class as u64]),
                    format!("{prev_name} → {cur_name}"),
                );
            }
            if let (Some(r), Some(rn)) = (info.lex, &cur_lex) {
                add(
                    key(T_PAIR_RIGHT_LEX, &[prev.state as u64, r]),
                    format!("{} → {rn}", state_name(prev.state)),
                );
                if let Some(l) = prev.lex {
                    add(key(T_PAIR_LEX, &[l, r]), format!("{prev_name} → {rn}"));
                }
            }
            prev = Prev {
                state: info.next_state,
                lex: info.lex,
            };
            prev_name = cur_lex.unwrap_or_else(|| state_name(info.next_state));
            prev_end = info.start + node.len;
        }
        if self.chars.len() > prev_end {
            let digit = self
                .chars
                .last()
                .is_some_and(|c| c.is_ascii_digit() || ('０'..='９').contains(c));
            prev = Prev {
                state: if digit { AFTER_NUMBER } else { START },
                lex: None,
            };
            prev_name = state_name(prev.state);
        }
        add(
            key(T_END, &[prev.state as u64]),
            format!("{} → END", state_name(prev.state)),
        );
        if let Some(l) = prev.lex {
            add(key(T_END_LEX, &[l]), format!("{prev_name} → END"));
        }
        out
    }

    fn words(&self, path: &[usize]) -> Vec<Word> {
        path.iter()
            .map(|&ii| {
                let info = &self.infos[ii];
                word_of(&self.chars, info.start, self.node(info))
            })
            .collect()
    }
}

/// The weights [`super::segment`] reads with: `data/segment-weights.bin`.
pub fn builtin() -> &'static Model {
    static MODEL: std::sync::OnceLock<Model> = std::sync::OnceLock::new();
    MODEL.get_or_init(|| Model::from_bin(include_bytes!("../../data/segment-weights.bin")))
}

/// The model at `SEG_MODEL`, if set: [`super::segment`] reads with it
/// (feature `train` only), so the grammar scores can be taken on its split.
/// An empty file reads as the hand costs alone (`SEG_MODEL=/dev/null`).
///
/// # Panics
/// If `SEG_MODEL` is set but can't be read.
#[cfg(feature = "train")]
pub fn env_model() -> Option<&'static Model> {
    static MODEL: std::sync::OnceLock<Option<Model>> = std::sync::OnceLock::new();
    MODEL
        .get_or_init(|| {
            let path = std::env::var("SEG_MODEL").ok()?;
            #[allow(clippy::panic)]
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("can't read SEG_MODEL {path}: {e}"));
            Some(Model::from_tsv(&text))
        })
        .as_ref()
}

// ── Model ────────────────────────────────────────────────────────────────

impl Model {
    fn weight(&self, k: u64) -> f64 {
        self.w.get(&k).copied().unwrap_or(0.0)
    }

    /// The words of `sentence` under the learned weights.
    pub fn segment(&self, sentence: &str) -> Vec<Word> {
        self.segment_with(sentence, &Costs::default())
    }

    pub fn segment_with(&self, sentence: &str, costs: &Costs) -> Vec<Word> {
        self.read(Lattice::new(sentence, costs), costs)
    }

    /// [`Self::segment_with`] and [`super::segment_with`] (the hand costs
    /// alone), from one lattice.
    pub fn segment_and_hand(&self, sentence: &str, costs: &Costs) -> (Vec<Word>, Vec<Word>) {
        let chars: Vec<char> = sentence.chars().collect();
        let nodes = lattice_nodes(&chars, costs);
        let hand = hand_decode(&chars, &nodes, costs);
        (self.read(Lattice::from_nodes(chars, nodes), costs), hand)
    }

    /// The words of `lattice`'s sentence.
    fn read(&self, lattice: Lattice, costs: &Costs) -> Vec<Word> {
        let Some(path) = lattice.decode(self, costs, None) else {
            return Vec::new();
        };
        // The model is trained on where words split, never on what they
        // are, so it says where only: the hand costs choose each word's
        // entry and class within its boundaries (なる a verb, not the
        // auxiliary, before ばかりだ).
        let mut bounds = vec![Boundary::Free; lattice.chars.len() + 1];
        for &ii in &path {
            let info = &lattice.infos[ii];
            let end = info.start + lattice.node(info).len;
            for b in bounds.iter_mut().take(end).skip(info.start + 1) {
                *b = Boundary::Forbidden;
            }
            bounds[info.start] = Boundary::Required;
            bounds[end] = Boundary::Required;
        }
        let path = lattice
            .decode(&Self::default(), costs, Some(&bounds))
            .unwrap_or(path);
        lattice.words(&path)
    }

    /// The weights, one `key\tweight\tname` line each, largest first.
    pub fn to_tsv(&self) -> String {
        let mut rows: Vec<_> = self.w.iter().filter(|(_, w)| w.abs() >= 0.5).collect();
        rows.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        let mut out = String::new();
        for (k, w) in rows {
            let name = self.names.get(k).map_or("", String::as_str);
            let _ = writeln!(out, "{k}\t{w:.1}\t{name}");
        }
        out
    }

    /// The weights as [`builtin`] reads them: `SEGW`, a `u32` count, then
    /// each `u64` key and `f32` weight (little-endian, by key), the ones
    /// [`Self::to_tsv`] keeps.
    pub fn to_bin(&self) -> Vec<u8> {
        let mut rows: Vec<(u64, f32)> = self
            .w
            .iter()
            .filter(|(_, w)| w.abs() >= 0.5)
            .map(|(&k, &w)| (k, w as f32))
            .collect();
        rows.sort_by_key(|&(k, _)| k);
        let mut out = b"SEGW".to_vec();
        out.extend_from_slice(&u32::try_from(rows.len()).unwrap_or(u32::MAX).to_le_bytes());
        for (k, w) in rows {
            out.extend_from_slice(&k.to_le_bytes());
            out.extend_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// Reads [`Self::to_bin`]'s bytes; none from anything else.
    pub fn from_bin(bytes: &[u8]) -> Self {
        let mut m = Self::default();
        let Some(rest) = bytes.strip_prefix(b"SEGW") else {
            return m;
        };
        let (rows, tail) = rest.get(4..).unwrap_or_default().as_chunks::<12>();
        // A file cut short (or padded) reads as fewer weights: say so in
        // debug builds rather than segment a little worse in silence.
        let count = rest
            .first_chunk::<4>()
            .map_or(0, |c| u32::from_le_bytes(*c) as usize);
        debug_assert!(
            tail.is_empty() && rows.len() == count,
            "segment weights: {} rows of {count}, {} stray bytes",
            rows.len(),
            tail.len()
        );
        for row in rows {
            let (k, w) = row.split_at(8);
            let (Ok(k), Ok(w)) = (k.try_into(), w.try_into()) else {
                continue;
            };
            m.w.insert(u64::from_le_bytes(k), f64::from(f32::from_le_bytes(w)));
        }
        m
    }

    pub fn from_tsv(text: &str) -> Self {
        let mut m = Self::default();
        for line in text.lines() {
            let mut f = line.splitn(3, '\t');
            let (Some(k), Some(w)) = (f.next(), f.next()) else {
                continue;
            };
            let (Ok(k), Ok(w)) = (k.parse::<u64>(), w.parse::<f64>()) else {
                continue;
            };
            m.w.insert(k, w);
            if let Some(name) = f.next() {
                m.names.insert(k, name.to_owned());
            }
        }
        m
    }

    /// Learns weights from `examples`. `report` hears after each epoch.
    pub fn train(
        examples: &[Example],
        settings: &Settings,
        mut report: impl FnMut(&Epoch),
    ) -> Self {
        let costs = Costs::default();
        let mut model = Self::default();
        // Averaging (Collins 2002), the lazy way: `acc` holds each update
        // times the count of examples seen when it was made.
        let mut acc: HashMap<u64, f64> = HashMap::new();
        let mut c: f64 = 1.0;
        // A fixed shuffle per epoch.
        let mut order: Vec<usize> = (0..examples.len()).collect();
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        for epoch in 1..=settings.epochs {
            for i in (1..order.len()).rev() {
                seed = mix(seed, i as u64);
                order.swap(i, (seed % (i as u64 + 1)) as usize);
            }
            let (mut wrong, mut unreachable) = (0, 0);
            for &ei in &order {
                let ex = &examples[ei];
                let lattice = Lattice::new(&ex.sentence, &costs);
                let Some(pred) = lattice.decode(&model, &costs, None) else {
                    c += 1.0;
                    continue;
                };
                let meets = pred.iter().all(|&ii| {
                    let info = &lattice.infos[ii];
                    Lattice::allowed(info, lattice.node(info).len, &ex.bounds)
                });
                if !meets {
                    match lattice.decode(&model, &costs, Some(&ex.bounds)) {
                        None => unreachable += 1,
                        Some(gold) => {
                            wrong += 1;
                            let fg = lattice.path_features(&gold);
                            let fp = lattice.path_features(&pred);
                            // Lower cost is better: make the gold cheaper.
                            let mut delta: HashMap<u64, f64> = HashMap::new();
                            for (k, (n, name)) in fg {
                                *delta.entry(k).or_default() -= n;
                                model.names.entry(k).or_insert(name);
                            }
                            for (k, (n, name)) in fp {
                                *delta.entry(k).or_default() += n;
                                model.names.entry(k).or_insert(name);
                            }
                            for (k, d) in delta {
                                if d != 0.0 {
                                    let d = d * settings.step;
                                    *model.w.entry(k).or_default() += d;
                                    *acc.entry(k).or_default() += c * d;
                                }
                            }
                        }
                    }
                }
                c += 1.0;
            }
            report(&Epoch {
                epoch,
                wrong,
                unreachable,
                seen: examples.len(),
            });
        }
        for (k, w) in &mut model.w {
            *w -= acc.get(k).copied().unwrap_or(0.0) / c;
        }
        model
    }
}
