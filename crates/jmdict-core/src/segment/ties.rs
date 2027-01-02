//! Which of two dictionary entries a word is when the costs can't tell:
//! 友達がいる reads as 要る "to need" as cheaply as 居る "to be". Only an
//! exact tie is decided here; any cost still wins.
//!
//! The pairs were chosen by hand (2026-12-29) among those the Tanaka corpus
//! settles at least nine times in ten, on ten words or more (four pairs on
//! 7 to 9), and that UD Japanese GSD, labelled apart from it, doesn't
//! contradict. Left out: what is only Tanaka's habit (度 the degree of
//! temperature, まわり as 回り, 空いた as 開く), what the sentence decides
//! (喜んで, すれば), 早く and 多く, which GSD labels the other way, and what
//! hides a grammar point (思わず|にはいられない, 絶えず). へん was added by
//! hand alone: the corpora write 変 in kanji, and no one writes 編 in kana.
//!
//! On UD Japanese PUD, no part of the choice, the list put 144 words right
//! and none wrong.
//!
//! JMdict's frequency tags can't do it: the costs have them already, and
//! they rate an entry, not the spelling read. Taking the more frequent entry
//! read くれた as 暮れた and なる as 生る: 1549 words worse, 397 better.

// Indices all come from the lattice's own path, as in `lattice`.
#![allow(clippy::indexing_slicing)]

use super::*;

/// `(entry that loses, entry that wins)`, JMdict sequences.
const TIES: [(u32, u32); 40] = [
    (1_006_610, 2_137_720), // そう: "appearing that" → 然う
    (1_009_660, 1_009_640), // によって: に依る → に因って
    (1_040_560, 1_217_110), // ガン: gun → 癌
    (1_044_310, 1_243_910), // クラブ: nightclub → club
    (1_164_350, 1_164_340), // いっそう: 一掃 → 一層
    (1_164_570, 1_164_510), // いったい: 一帯 → 一体
    (1_182_060, 1_247_250), // きみ: 黄身 → 君
    (1_191_740, 1_457_730), // うち: 家 → 内
    (1_196_230, 1_516_925), // かた: 過多 → 方
    (1_207_670, 1_301_940), // かさ: 笠 → 傘
    (1_213_770, 1_259_290), // みる: 看る → 見る
    (1_218_360, 1_218_370), // 危うく: 危うい → "barely"
    (1_221_130, 1_579_260), // きのう: 機能 → 昨日
    (1_224_070, 1_352_130), // うえ: 飢え → 上
    (1_231_720, 1_288_850), // いま: 居間 → 今
    (1_233_320, 1_579_110), // きょう: 京 → 今日
    (1_238_460, 1_403_830), // そば: 蕎麦 → 側
    (1_254_140, 1_254_130), // 決して: 決する → "never"
    (1_309_320, 1_609_450), // 思い切って: "to give up" → "resolutely"
    (1_322_180, 1_577_980), // いる: 射る → 居る
    (1_342_560, 1_342_550), // 初めて: 初める → "for the first time"
    (1_357_420, 1_577_985), // おる: 織る → 居る
    (1_399_760, 1_607_260), // はく: 掃く → 履く
    (1_465_580, 1_577_980), // いられる: 入る → 居る
    (1_493_860, 1_497_190), // ふつう: 不通 → 普通
    (1_497_020, 2_026_790), // しかなかった: 敷く → しか無い
    (1_499_580, 1_499_730), // ふう: 封 → 風
    (1_499_720, 1_583_720), // かぜ: 風 → 風邪
    (1_502_990, 1_538_330), // わけ: 分け → 訳
    (1_511_870, 1_510_640), // へん: 編 → 変
    (1_515_620, 1_516_930), // ほう: 報 → 方
    (1_546_640, 1_577_980), // いる: 要る → 居る
    (1_583_260, 1_605_820), // よければ: 避ける → 良い
    (1_591_970, 1_240_200), // 極めて: 極める → "exceedingly"
    (1_597_030, 1_419_570), // 断った: 断つ → 断る
    (2_136_890, 1_008_590), // として: とする → "as"
    (2_250_310, 1_632_430), // ばったり: 張る → ばったり
    (2_524_270, 1_313_580), // こと: command → 事
    (2_780_660, 1_502_390), // もの: reason → 物
    (2_831_062, 2_009_070), // でなければ: てる → "without"
];

/// として "as".
const AS: u32 = 1_008_590;
/// そう "in that way".
const SO: u32 = 2_137_720;

/// Whether `other`'s entry is preferred to `node`'s.
fn preferred(pairs: &[(u32, u32)], node: &Node, other: &Node) -> bool {
    let sequence = |n: &Node| n.entry.map(|e| e.sequence.to_native());
    sequence(node)
        .zip(sequence(other))
        .is_some_and(|pair| pairs.contains(&pair))
}

impl Lattice {
    /// `path` with each word whose entry loses a tie read as the one that
    /// wins it. Only where the two cost the same between their neighbours:
    /// the split and the other words stay, and a third reading that won
    /// (みたい "seems" over 見たい) isn't touched.
    pub(super) fn settle_ties(&self, costs: &Costs, path: &mut [usize]) {
        self.settle(&TIES, costs, path);
    }

    fn settle(&self, pairs: &[(u32, u32)], costs: &Costs, path: &mut [usize]) {
        for k in 0..path.len() {
            let info = &self.infos[path[k]];
            let node = self.node(info);
            let end = info.start + node.len;
            let before = self.state_before(k.checked_sub(1).map(|p| path[p]), info.start);
            let after = path
                .get(k + 1)
                .map(|&n| self.node(&self.infos[n]))
                .filter(|_| self.infos[path[k + 1]].start == end);
            let cost = |i: &Info| {
                self.node(i).cost
                    + costs.connection(before, self.node(i))
                    + after.map_or(0, |a| costs.connection(i.next_state, a))
            };
            let previous = CLASSES.get(before);
            // 医者として "as", but やろう|として, 青々|として: とする.
            let after_noun = matches!(previous, Some(Class::Noun | Class::Suffix | Class::Unknown));
            // そう思う, but 忙し|そう: "looks".
            let on_its_own = !after_noun
                && !matches!(
                    previous,
                    Some(Class::Verb | Class::Adjective | Class::NaAdjective)
                );
            let fits = |n: &Node| match n.entry.map(|e| e.sequence.to_native()) {
                Some(AS) => after_noun,
                Some(SO) => on_its_own,
                _ => true,
            };
            let better = self.starting_at(info.start).find(|&o| {
                let other = &self.infos[o];
                self.node(other).len == node.len
                    && preferred(pairs, node, self.node(other))
                    && cost(other) == cost(info)
                    && fits(self.node(other))
            });
            if let Some(o) = better {
                path[k] = o;
            }
        }
    }

    /// The state the word before char `start` leaves, `prev` in `infos`; a
    /// gap's or the sentence's start without one right there.
    fn state_before(&self, prev: Option<usize>, start: usize) -> usize {
        let touching = prev
            .map(|p| &self.infos[p])
            .filter(|p| p.start + self.node(p).len == start);
        match (touching, start.checked_sub(1)) {
            (Some(p), _) => p.next_state,
            (None, None) => START,
            (None, Some(gap)) => match gap_state(self.chars[gap]) {
                AFTER_NUMBER => state(Class::Noun),
                s => s,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tie_goes_to_the_preferred_entry_alone() {
        crate::tests::ensure_test_dict();
        let (loser, winner, third) = (test_entry("本"), test_entry("有る"), test_entry("美しい"));
        let pairs = [(loser.sequence.to_native(), winner.sequence.to_native())];
        // The entry read of two candidates for one word, the first chosen.
        let read = |first, other, other_cost| {
            let node = |entry, cost| Node {
                entry: Some(entry),
                ..unknown(&['本'], 1, cost)
            };
            let nodes = vec![vec![node(first, 0), node(other, other_cost)]];
            let lattice = Lattice::from_nodes(vec!['本'], nodes);
            let mut path = [0];
            lattice.settle(&pairs, &Costs::default(), &mut path);
            path[0]
        };
        assert_eq!(read(loser, winner, 0), 1);
        // One point dearer is no tie.
        assert_eq!(read(loser, winner, 1), 0);
        // The winner stays, and so does a reading in no pair.
        assert_eq!(read(winner, loser, 0), 0);
        assert_eq!(read(third, winner, 0), 0);
    }

    #[test]
    fn each_pair_is_there_once_and_none_goes_round() {
        for (i, (loser, winner)) in TIES.iter().enumerate() {
            assert!(!TIES[i + 1..].contains(&(*loser, *winner)));
            assert!(TIES.iter().all(|(l, _)| l != winner), "{winner}");
        }
    }
}
