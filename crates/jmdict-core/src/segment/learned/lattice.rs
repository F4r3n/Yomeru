//! The word lattice, decoded over nodes: each way into a position keeps the
//! word it came by, which the pair features read.

use super::super::{
    AFTER_NUMBER, Class, Costs, Node, START, Word, gap_state, lattice_nodes, state, word_of, wordy,
};
use super::features::{Info, Prev, end_features, info, pair_features, same_prev};
use super::{Boundary, Model};

/// Orders two ways by cost, then, as [`segment_with`](crate::segment::segment_with) breaks ties,
/// by the state they leave: the lowest wins. Equal ways keep their order.
fn tie_break(a: (f64, Prev), b: (f64, Prev)) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.state.cmp(&b.1.state))
}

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

pub(super) struct Lattice {
    pub(super) chars: Vec<char>,
    pub(super) nodes: Vec<Vec<Node>>,
    pub(super) infos: Vec<Info>,
    /// The infos starting at each char.
    by_start: Vec<Vec<usize>>,
}

impl Lattice {
    pub(super) fn new(sentence: &str, costs: &Costs) -> Self {
        let chars: Vec<char> = sentence.chars().collect();
        let nodes = lattice_nodes(&chars, costs);
        Self::from_nodes(chars, nodes)
    }

    /// The lattice over `nodes`, the candidates at each char of `chars`.
    pub(super) fn from_nodes(chars: Vec<char>, nodes: Vec<Vec<Node>>) -> Self {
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

    pub(super) fn node(&self, i: &Info) -> &Node {
        &self.nodes[i.start][i.idx]
    }

    /// Whether `i` meets `bounds`: no word edge where one is forbidden, no
    /// required boundary inside it.
    pub(super) fn allowed(i: &Info, len: usize, bounds: &[Boundary]) -> bool {
        let at = |p: usize| bounds.get(p).copied().unwrap_or(Boundary::Free);
        at(i.start) != Boundary::Forbidden
            && at(i.start + len) != Boundary::Forbidden
            && (i.start + 1..i.start + len).all(|p| at(p) != Boundary::Required)
    }

    /// The cheapest path under `model`, meeting `bounds` if given: the
    /// infos read, in order. `None` if no path meets them.
    pub(super) fn decode(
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
                    i.features().map(|f| model.weight(f.key())).sum()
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
                let next = gap_state(c);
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
                        pair_features(way.prev, info, |f| keys.push(f.key()));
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
                end_features(w.prev, |f| keys.push(f.key()));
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

    pub(super) fn words(&self, path: &[usize]) -> Vec<Word> {
        path.iter()
            .map(|&ii| {
                let info = &self.infos[ii];
                word_of(&self.chars, info.start, self.node(info))
            })
            .collect()
    }
}
