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

mod features;
mod lattice;
mod train;
mod weights;

pub use train::{Epoch, Example, Settings};

use std::collections::HashMap;

use super::{Class, Costs, Word, hand_decode, join_lone_kanji, join_numbers, lattice_nodes};
use features::Weights;
use lattice::Lattice;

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

/// The learned weights.
#[derive(Default)]
pub struct Model {
    w: Weights,
    /// Feature names, for the report.
    names: HashMap<u64, String>,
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

/// Where the model may not merge: after a particle the hand costs read
/// right before a kanji (と|見られている, に|対する stay apart). The
/// grammar reads the particle; the corpus keeps some such phrases whole,
/// and the model learned to.
fn particle_bounds(lattice: &Lattice, costs: &Costs) -> Vec<Boundary> {
    let mut bounds = vec![Boundary::Free; lattice.chars.len() + 1];
    let Some(hand) = lattice.decode(&Model::default(), costs, None) else {
        return bounds;
    };
    for w in lattice.words(&hand) {
        let end = w.end();
        if w.class == Class::Particle
            && lattice
                .chars
                .get(end)
                .is_some_and(|&c| japanese_utils::is_kanji(c))
            && let Some(b) = bounds.get_mut(end)
        {
            *b = Boundary::Required;
        }
    }
    bounds
}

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
        let held = particle_bounds(&lattice, costs);
        let Some(path) = lattice
            .decode(self, costs, Some(&held))
            .or_else(|| lattice.decode(self, costs, None))
        else {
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
        let words = join_lone_kanji(&lattice.chars, lattice.words(&path));
        join_numbers(&lattice.chars, words)
    }
}
