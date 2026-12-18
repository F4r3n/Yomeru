//! The cheapest path through the lattice at the hand costs.

use deinflect::Reason;

use super::*;

/// The best way to reach a (position, state): its cost and where from.
#[derive(Clone, Copy)]
pub(super) struct Best {
    pub(super) cost: i32,
    pub(super) from: (usize, usize),
    /// The candidate read to get here, as (start, index in its list);
    /// `None` for a step over a char no word holds.
    pub(super) node: Option<(usize, usize)>,
}

/// The best ways into each (position, state) of the lattice.
pub(super) struct Table(Vec<[Option<Best>; STATES]>);

impl Table {
    fn get(&self, pos: usize, st: usize) -> Option<Best> {
        self.0
            .get(pos)
            .and_then(|row| row.get(st))
            .copied()
            .flatten()
    }

    /// Keep `b` as the way into (pos, st) if it beats the one there.
    fn relax(&mut self, pos: usize, st: usize, b: Best) {
        if let Some(slot) = self.0.get_mut(pos).and_then(|row| row.get_mut(st))
            && slot.is_none_or(|old| b.cost < old.cost)
        {
            *slot = Some(b);
        }
    }
}

/// The cheapest path through `nodes` (the candidates at each char of
/// `chars`) at the hand costs alone.
pub(super) fn hand_decode(chars: &[char], nodes: &[Vec<Node>], costs: &Costs) -> Vec<Word> {
    let n = chars.len();

    let mut best = Table(vec![[None; STATES]; n + 1]);
    best.relax(
        0,
        START,
        Best {
            cost: 0,
            from: (0, START),
            node: None,
        },
    );
    for (at, (&c, here_nodes)) in chars.iter().zip(nodes).enumerate() {
        for st in 0..STATES {
            let Some(here) = best.get(at, st) else {
                continue;
            };
            if !wordy(c) {
                let next = if c.is_ascii_digit() || ('０'..='９').contains(&c) {
                    AFTER_NUMBER
                } else {
                    START
                };
                let step = Best {
                    cost: here.cost,
                    from: (at, st),
                    node: None,
                };
                best.relax(at + 1, next, step);
                continue;
            }
            let prev = if st == AFTER_NUMBER {
                state(Class::Noun)
            } else {
                st
            };
            for (i, node) in here_nodes.iter().enumerate() {
                let step = Best {
                    cost: here.cost + costs.connection(prev, node) + node.cost,
                    from: (at, st),
                    node: Some((at, i)),
                };
                // A する noun with its する is a verb to what follows:
                // アクセスできない|とき is a verb's とき.
                let next = if node.reasons.contains(Reason::SuruStem) {
                    state(Class::Verb)
                } else {
                    state(node.class)
                };
                best.relax(at + node.len, next, step);
            }
        }
    }

    let Some(mut st) = (0..STATES)
        .filter_map(|s| best.get(n, s).map(|b| (s, b.cost)))
        .min_by_key(|&(_, cost)| cost)
        .map(|(s, _)| s)
    else {
        return Vec::new();
    };
    let mut pos = n;
    let mut out = Vec::new();
    while pos > 0 {
        let Some(b) = best.get(pos, st) else {
            break;
        };
        if let Some(node) = b
            .node
            .and_then(|(start, i)| nodes.get(start).and_then(|ns| ns.get(i)))
        {
            out.push(word_of(chars, b.from.0, node));
        }
        (pos, st) = b.from;
    }
    out.reverse();
    out
}

/// The [`Word`] `node` reads at char `start` of `chars`.
pub(super) fn word_of(chars: &[char], start: usize, node: &Node) -> Word {
    let surface = chars.get(start..start + node.len).unwrap_or_default();
    let (stem, attach) = stem_len(surface, node);
    Word {
        start,
        len: node.len,
        entry: node.entry,
        base: node.base.clone(),
        reasons: node.reasons,
        class: node.class,
        stem,
        attach,
        phrase: node.phrase,
    }
}

/// [`Word::stem`] and [`Word::attach`] of a word read as `surface`.
pub(super) fn stem_len(surface: &[char], node: &Node) -> (usize, usize) {
    let len = surface.len();
    let Some(e) = node.entry.filter(|_| !node.reasons.is_empty()) else {
        return (len, len);
    };
    // At least one char: 来た → 来る shares 来, but きた → くる nothing.
    let shared = surface
        .iter()
        .zip(node.base.chars())
        .take_while(|(a, b)| *a == b)
        .count()
        .clamp(1, len);
    let row_kana =
        (node.class == Class::Verb && godan_only(e)) || node.reasons.contains(Reason::SuruStem);
    (shared, (shared + usize::from(row_kana)).min(len))
}
