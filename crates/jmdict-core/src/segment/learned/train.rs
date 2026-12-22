//! Training: the averaged structured perceptron, run by
//! `tests/segmentation.rs`'s `train_segmenter`.

use std::collections::HashMap;

use super::super::{Costs, START, gap_state};
use super::features::{Feat, Prev, end_features, mix, pair_features};
use super::lattice::Lattice;
use super::{Boundary, Model};

/// One training sentence: its text and a [`Boundary`] per char position
/// (`chars + 1` of them).
pub struct Example {
    pub sentence: String,
    pub bounds: Vec<Boundary>,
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

impl Lattice {
    /// The features of `path` with their counts. A feature `names` lacks
    /// is named into it.
    fn path_features(&self, path: &[usize], names: &mut HashMap<u64, String>) -> HashMap<u64, f64> {
        let mut out: HashMap<u64, f64> = HashMap::new();
        // The function words read so far, by key: what their names come from.
        let mut words: HashMap<u64, usize> = HashMap::new();
        let mut add = |f: Feat, words: &HashMap<u64, usize>| {
            let k = f.key();
            *out.entry(k).or_default() += 1.0;
            names.entry(k).or_insert_with(|| {
                f.name(|l| {
                    words.get(&l).map_or_else(String::new, |&ii| {
                        let node = self.node(&self.infos[ii]);
                        format!("{}:{:?}", node.base, node.class)
                    })
                })
            });
        };
        let mut prev = Prev {
            state: START,
            lex: None,
        };
        let mut prev_end = 0;
        for &ii in path {
            let info = &self.infos[ii];
            if let Some(&c) = self.chars[prev_end..info.start].last() {
                prev = Prev {
                    state: gap_state(c),
                    lex: None,
                };
            }
            if let Some(l) = info.lex {
                words.entry(l).or_insert(ii);
            }
            for f in info.features() {
                add(f, &words);
            }
            pair_features(prev, info, |f| add(f, &words));
            prev = Prev {
                state: info.next_state,
                lex: info.lex,
            };
            prev_end = info.start + self.node(info).len;
        }
        if let Some(&c) = self.chars[prev_end..].last() {
            prev = Prev {
                state: gap_state(c),
                lex: None,
            };
        }
        end_features(prev, |f| add(f, &words));
        out
    }
}

impl Model {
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
                            let fg = lattice.path_features(&gold, &mut model.names);
                            let fp = lattice.path_features(&pred, &mut model.names);
                            // Lower cost is better: make the gold cheaper.
                            let mut delta: HashMap<u64, f64> = HashMap::new();
                            for (k, n) in fg {
                                *delta.entry(k).or_default() -= n;
                            }
                            for (k, n) in fp {
                                *delta.entry(k).or_default() += n;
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
