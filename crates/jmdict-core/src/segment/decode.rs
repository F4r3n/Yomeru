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
                let next = gap_state(c);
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

#[cfg(test)]
mod tests {
    use super::*;
    use deinflect::Reasons;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn the_stem_is_what_the_text_shares_with_its_base() {
        let node = |base: &str, class, reasons: &[Reason]| Node {
            class,
            entry: Some(test_entry(base)),
            base: base.to_owned(),
            reasons: Reasons::of(reasons),
            ..unknown(&['本'], 3, 0)
        };
        // 飲|んだ, and a godan verb's row kana before grammar: 飲ん|だ.
        assert_eq!(
            stem_len(
                &chars("飲んだ"),
                &node("飲む", Class::Verb, &[Reason::Past])
            ),
            (1, 2)
        );
        // 勉強し|た: a noun's する.
        assert_eq!(
            stem_len(
                &chars("勉強した"),
                &node("勉強", Class::Noun, &[Reason::SuruStem])
            ),
            (2, 3)
        );
        // Not conjugated: the whole word.
        assert_eq!(
            stem_len(&chars("本"), &node("本", Class::Noun, &[])),
            (1, 1)
        );
    }

    #[test]
    fn the_table_keeps_the_cheaper_way() {
        let way = |cost| Best {
            cost,
            from: (0, START),
            node: None,
        };
        let mut table = Table(vec![[None; STATES]; 2]);
        table.relax(1, START, way(5));
        table.relax(1, START, way(9));
        assert_eq!(table.get(1, START).map(|b| b.cost), Some(5));
        table.relax(1, START, way(2));
        assert_eq!(table.get(1, START).map(|b| b.cost), Some(2));
        // Out of the table: nothing.
        table.relax(7, START, way(0));
        assert!(table.get(7, START).is_none());
    }

    #[test]
    fn the_hand_costs_read_a_conjugated_verb_whole() {
        crate::tests::ensure_test_dict();
        let words = segment_with("飲んだ", &Costs::default());
        assert_eq!(words.len(), 1);
        let w = &words[0];
        assert_eq!(
            (w.base.as_str(), w.len, w.stem, w.attach),
            ("飲む", 3, 1, 2)
        );
        assert!(w.reasons.contains(Reason::Past));
    }
}
