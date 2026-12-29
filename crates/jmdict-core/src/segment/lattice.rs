//! The word lattice and its one decoder: the cheapest path through the
//! candidates at each char, at the hand costs alone or with learned weights
//! added ([`Model`]). Without weights a way into a position is known by the
//! state it leaves; with them also by its function word, which the pair
//! features read.

// Positions and indices all come from the lattice built on the same chars:
// an out-of-range one is a bug in it.
#![allow(clippy::indexing_slicing)]

use deinflect::Reason;

use super::learned::Model;
use super::*;

/// The cost of a pair of words that can't be: more than weights make up.
const NEVER: f64 = 100_000.0;

/// Orders two ways by cost, then by a state: the lowest wins. Equal ways
/// keep their order.
fn tie_break(a: (f64, usize), b: (f64, usize)) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
}

/// What a caller knows of the boundary before char `p` of a sentence: the
/// corpus (training), or a reading already made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Boundary {
    /// Not annotated, or a matter of convention: either way.
    Free,
    /// A word must start (or end) here.
    Required,
    /// Inside a word: none may start or end here.
    Forbidden,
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
    /// The state it came from.
    came: usize,
    prev: Prev,
}

pub(super) struct Lattice {
    pub(super) chars: Vec<char>,
    pub(super) nodes: Vec<Vec<Node>>,
    pub(super) infos: Vec<Info>,
    /// Where the infos starting at each char begin in `infos`, and its end.
    first: Vec<usize>,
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
        let mut first = Vec::with_capacity(nodes.len() + 1);
        for (start, here) in nodes.iter().enumerate() {
            first.push(infos.len());
            infos.extend(
                here.iter()
                    .enumerate()
                    .map(|(idx, node)| info(&chars, start, idx, node)),
            );
        }
        first.push(infos.len());
        Self {
            chars,
            nodes,
            infos,
            first,
        }
    }

    /// The infos starting at char `at`.
    pub(super) fn starting_at(&self, at: usize) -> std::ops::Range<usize> {
        self.first[at]..self.first[at + 1]
    }

    pub(super) fn node(&self, i: &Info) -> &Node {
        &self.nodes[i.start][i.idx]
    }

    /// Whether `step` read a word that can be a verb in its dictionary
    /// form, however it was read (いく as 行く or いい's adverb).
    fn plain_verb(&self, step: Step) -> bool {
        let Step::Node(i) = step else {
            return false;
        };
        let info = &self.infos[i];
        let len = self.node(info).len;
        self.nodes[info.start]
            .iter()
            .any(|n| n.len == len && n.class == Class::Verb && n.reasons.is_empty())
    }

    /// Whether `node`, at char `at`, never follows the word `step` read:
    /// - 巻いて after a plain verb: 行く|まい|て, まい and the old-fashioned
    ///   て that ends a sentence;
    /// - なって after a finished clause: 会いたい|な|って, いい|な|って,
    ///   行く|な|って quote it, なる takes に or く;
    /// - は after the reason ので: 行く|の|では|遅い.
    fn never_after(&self, step: Step, at: usize, node: &Node) -> bool {
        match self.chars.get(at..at + node.len) {
            Some(['ま', 'い', 'て']) => self.plain_verb(step),
            Some(['な', 'っ', 'て']) => self.ends_clause(step),
            Some(['は']) => {
                matches!(step, Step::Node(i) if self.node(&self.infos[i]).base.ends_with("ので"))
            }
            _ => false,
        }
    }

    /// Whether `step` read a word that can be a verb, adjective or copula
    /// as a clause ends on it (plain, past, or in ない or たい), however it
    /// was read (いい as a suffix). Not そう or a kana く that may be an
    /// adverb (そうなって, なくなって).
    fn ends_clause(&self, step: Step) -> bool {
        let Step::Node(i) = step else {
            return false;
        };
        let info = &self.infos[i];
        let len = self.node(info).len;
        let text = &self.chars[info.start..info.start + len];
        let last = text[len - 1];
        let kana = text.iter().copied().all(japanese_utils::is_kana);
        self.nodes[info.start]
            .iter()
            .filter(|n| n.len == len)
            .any(|n| {
                let plain = n.reasons.is_empty() || n.reasons.contains(Reason::Past);
                let in_i = last == 'い' && !n.reasons.contains(Reason::MasuStem);
                match n.class {
                    Class::Verb if kana && matches!(last, 'く' | 'う') => false,
                    Class::Verb => plain || in_i,
                    Class::Adjective => (plain && last != 'く') || in_i,
                    Class::Auxiliary => matches!(last, 'だ' | 'た' | 'い'),
                    _ => false,
                }
            })
    }

    /// Whether `i` meets `bounds`: no word edge where one is forbidden, no
    /// required boundary inside it.
    pub(super) fn allowed(i: &Info, len: usize, bounds: &[Boundary]) -> bool {
        let at = |p: usize| bounds.get(p).copied().unwrap_or(Boundary::Free);
        at(i.start) != Boundary::Forbidden
            && at(i.start + len) != Boundary::Forbidden
            && (i.start + 1..i.start + len).all(|p| at(p) != Boundary::Required)
    }

    /// The cheapest path under `model` (the hand costs alone without one,
    /// or with one that has no weights), meeting `bounds` if given: the
    /// infos read, in order. `None` if no path meets them.
    pub(super) fn decode(
        &self,
        model: Option<&Model>,
        costs: &Costs,
        bounds: Option<&[Boundary]>,
    ) -> Option<Vec<usize>> {
        let model = model.filter(|m| !m.is_empty());
        let n = self.chars.len();
        // The ways into each position: one per state left there, and with
        // weights one per function word too, which the pair features read.
        let mut ways: Vec<Vec<Best>> = vec![Vec::new(); n + 1];
        ways[0].push(Best {
            cost: 0.0,
            step: Step::Begin,
            from: None,
            came: START,
            prev: Prev {
                state: START,
                lex: None,
            },
        });
        let mut keys = Vec::new();
        let uni: Vec<f64> = self
            .infos
            .iter()
            .map(|i| {
                i.base
                    + model.map_or(0.0, |m| {
                        i.features().map(|f| m.weight(f.key())).sum::<f64>()
                    })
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
                    .min_by(|a, b| {
                        tie_break((a.1.cost, a.1.prev.state), (b.1.cost, b.1.prev.state))
                    })
                    .map(|(i, b)| (i, *b))?;
                let next = gap_state(c);
                ways[at + 1].push(Best {
                    cost: best.cost,
                    step: Step::Gap,
                    from: Some((at, bi)),
                    came: best.prev.state,
                    prev: Prev {
                        state: next,
                        lex: None,
                    },
                });
                continue;
            }
            for ii in self.first[at]..self.first[at + 1] {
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
                    let pair = model.map_or(0.0, |m| {
                        keys.clear();
                        pair_features(way.prev, info, |f| keys.push(f.key()));
                        keys.iter().map(|k| m.weight(*k)).sum()
                    });
                    let stray = if self.never_after(way.step, at, node) {
                        NEVER
                    } else {
                        0.0
                    };
                    let cost = way.cost
                        + f64::from(costs.connection(hand_prev, node))
                        + stray
                        + uni[ii]
                        + pair;
                    if best
                        .is_none_or(|b| tie_break((cost, way.prev.state), (b.cost, b.came)).is_lt())
                    {
                        best = Some(Best {
                            cost,
                            step: Step::Node(ii),
                            from: Some((at, wi)),
                            came: way.prev.state,
                            prev: Prev {
                                state: info.next_state,
                                lex: info.lex.filter(|_| model.is_some()),
                            },
                        });
                    }
                }
                if let Some(b) = best {
                    // What follows sees a way only through its `Prev`: of
                    // two with the same, only the cheaper can be on the
                    // best path. Of two as cheap, the first: the one from
                    // further back, then the first candidate.
                    let to = &mut ways[at + node.len];
                    match to.iter_mut().find(|w| same_prev(w.prev, b.prev)) {
                        Some(w) if b.cost < w.cost => *w = b,
                        Some(_) => {}
                        None => to.push(b),
                    }
                }
            }
        }
        let mut wi = ways[n]
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let end = model.map_or(0.0, |m| {
                    keys.clear();
                    end_features(w.prev, |f| keys.push(f.key()));
                    keys.iter().map(|k| m.weight(*k)).sum()
                });
                (i, (w.cost + end, w.prev.state))
            })
            .min_by(|a, b| tie_break(a.1, b.1))?
            .0;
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

    /// The words at the hand costs alone; none if no path crosses the text.
    pub(super) fn hand_words(&self, costs: &Costs) -> Vec<Word> {
        self.decode(None, costs, None)
            .map_or_else(Vec::new, |path| self.words(&path))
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

    /// How many words the hand costs read in 本本, and the first one's class.
    fn read(first: Vec<Node>, second: Vec<Node>) -> (usize, Class) {
        let words =
            Lattice::from_nodes(chars("本本"), vec![first, second]).hand_words(&Costs::default());
        (words.len(), words[0].class)
    }

    #[test]
    fn the_cheaper_way_wins_and_a_tie_goes_further_back_then_to_the_first() {
        let node = |class, len, cost| Node {
            class,
            ..unknown(&['本', '本'], len, cost)
        };
        let word = |len, cost| node(Class::Unknown, len, cost);
        assert_eq!(read(vec![word(1, 5), word(2, 11)], vec![word(1, 5)]).0, 2);
        assert_eq!(read(vec![word(1, 5), word(2, 9)], vec![word(1, 5)]).0, 1);
        // As cheap: the way from further back.
        assert_eq!(read(vec![word(1, 5), word(2, 10)], vec![word(1, 5)]).0, 1);
        // Two classes as cheap: the noun, whose state is lowest, whatever
        // the candidates' order.
        for (a, b) in [(Class::Verb, Class::Noun), (Class::Noun, Class::Verb)] {
            let first = vec![node(a, 1, 5), node(b, 1, 5)];
            assert_eq!(read(first, vec![word(1, 5)]), (2, Class::Noun));
        }
        // Two ways to the same state: the first candidate's, though the
        // verb it follows (し isn't free after a noun) isn't the lowest.
        let particle = |base: &str| Node {
            base: base.into(),
            ..node(Class::Particle, 1, 5)
        };
        let first = vec![node(Class::Noun, 1, 5), node(Class::Verb, 1, 5)];
        let second = vec![particle("し"), particle("の")];
        assert_eq!(read(first, second), (2, Class::Verb));
    }

    #[test]
    fn maite_is_no_word_after_a_plain_verb() {
        let word = |class, base: &str, len| Node {
            class,
            base: base.into(),
            ..unknown(&['本'; 3], len, 100)
        };
        let words = |first: Node| {
            let nodes = vec![
                vec![first],
                vec![],
                vec![
                    word(Class::Verb, "まく", 3),
                    word(Class::Auxiliary, "まい", 2),
                ],
                vec![],
                vec![word(Class::Particle, "て", 1)],
            ];
            Lattice::from_nodes(chars("いくまいて"), nodes)
                .hand_words(&Costs::default())
                .len()
        };
        assert_eq!(words(word(Class::Verb, "いく", 2)), 3);
        assert_eq!(words(word(Class::Adverb, "いく", 2)), 2);
    }

    #[test]
    fn natte_follows_no_finished_clause() {
        let word = |class, base: &str, len| Node {
            class,
            base: base.into(),
            ..unknown(&['本'; 3], len, 100)
        };
        let words = |sentence: &str, first: Node| {
            let mut nodes = vec![vec![first]];
            nodes.resize_with(sentence.chars().count(), Vec::new);
            nodes[2] = vec![word(Class::Verb, "なる", 3), word(Class::Particle, "な", 1)];
            nodes[3] = vec![word(Class::Particle, "って", 2)];
            Lattice::from_nodes(chars(sentence), nodes)
                .hand_words(&Costs::default())
                .len()
        };
        assert_eq!(words("いいなって", word(Class::Adjective, "いい", 2)), 3);
        assert_eq!(words("行くなって", word(Class::Verb, "行く", 2)), 3);
        // そうなって, 高くなって: なる.
        assert_eq!(words("そうなって", word(Class::Auxiliary, "そう", 2)), 2);
        let high = Node {
            reasons: Reasons::of(&[Reason::Adverbial]),
            ..word(Class::Adjective, "高い", 2)
        };
        assert_eq!(words("高くなって", high), 2);
    }

    #[test]
    fn wa_never_follows_the_reason_node() {
        let word = |class, base: &str, len| Node {
            class,
            base: base.into(),
            ..unknown(&['本'; 3], len, 100)
        };
        let nodes = vec![
            vec![
                word(Class::Particle, "ので", 2),
                word(Class::Particle, "の", 1),
            ],
            vec![word(Class::Conjunction, "では", 2)],
            vec![word(Class::Particle, "は", 1)],
        ];
        let words = Lattice::from_nodes(chars("のでは"), nodes).hand_words(&Costs::default());
        assert_eq!(words[0].base, "の");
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
