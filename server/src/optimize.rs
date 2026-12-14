//! Per-user FSRS weight optimization from the review log.
//!
//! Produces FSRS-7 weights (34), the model the clients' `srs-core` scheduler
//! runs: one global set, plus one per [`WeightGroup`] that predicts its cards
//! better. Pure apart from the training itself, so the history → training-set
//! conversion is unit-tested.

use std::collections::BTreeMap;

use fsrs::{ComputeParametersInput, FSRS, FSRSItem, FSRSReview, ModelEvaluation};
use srs_core::WeightGroup;

/// Number of FSRS-7 weights, as fsrs defines them. Must match the clients'
/// `srs_core::WEIGHT_COUNT`.
pub const WEIGHT_COUNT: usize = srs_core::WEIGHT_COUNT;

/// Fewer training items than this and the 34 weights would mostly fit noise,
/// which isn't worth replacing the defaults for.
pub const MIN_ITEMS: usize = 64;

/// A group with fewer items keeps the global weights.
pub const MIN_GROUP_ITEMS: usize = 4 * MIN_ITEMS;

/// Fewer held-out items than this and comparing on them is mostly noise.
const MIN_TEST_ITEMS: usize = MIN_ITEMS / 2;

const DAY_MS: f64 = 86_400_000.0;

/// One logged scheduled review.
#[derive(Debug, Clone, Copy)]
pub struct Answer {
    pub reviewed_ms: i64,
    /// 1 = Again … 4 = Easy.
    pub rating: u8,
}

/// A card's logged reviews plus its current `reps`, which says how many of
/// them belong to its current history, and its weight group.
pub struct CardHistory {
    pub answers: Vec<Answer>,
    pub reps: usize,
    pub group: Option<WeightGroup>,
}

/// What fsrs trains on: items oldest last review first, and for each the
/// card it came from, so FSRS-7 can train a card's items as one growing
/// history, when its last review was, and the card's group.
#[derive(Debug, Default, Clone)]
pub struct TrainingSet {
    pub items: Vec<FSRSItem>,
    pub card_ids: Vec<i64>,
    pub reviewed_ms: Vec<i64>,
    pub groups: Vec<Option<WeightGroup>>,
}

/// Training items from card histories.
///
/// A card's history is its last `reps` answers: a reset zeroes `reps`, so
/// older answers belong to a previous life of the card. A card with fewer
/// answers than `reps` was reviewed before the log existed (or imported) and
/// is skipped, since its first logged answer isn't its first review.
///
/// Each answer after the first yields an item (the history up to it), same-day
/// answers included: FSRS-7 models them, with the time since the previous
/// answer in fractional days.
pub fn build_items(cards: impl IntoIterator<Item = CardHistory>) -> TrainingSet {
    let mut items: Vec<(i64, i64, Option<WeightGroup>, FSRSItem)> = Vec::new();
    for (card_id, mut card) in (0_i64..).zip(cards) {
        if card.reps < 2 {
            continue;
        }
        card.answers.sort_by_key(|a| a.reviewed_ms);
        let Some(start) = card.answers.len().checked_sub(card.reps) else {
            continue;
        };
        let Some(history) = card.answers.get(start..) else {
            continue;
        };
        let mut reviews = Vec::with_capacity(history.len());
        let mut prev_ms = None;
        for a in history {
            let delta_t = prev_ms.map_or(0.0, |p: i64| (a.reviewed_ms - p).max(0) as f64 / DAY_MS);
            prev_ms = Some(a.reviewed_ms);
            reviews.push(FSRSReview {
                rating: u32::from(a.rating.clamp(1, 4)),
                delta_t: delta_t as f32,
            });
            if reviews.len() >= 2 {
                items.push((
                    a.reviewed_ms,
                    card_id,
                    card.group,
                    FSRSItem {
                        reviews: reviews.clone(),
                    },
                ));
            }
        }
    }
    // fsrs weights recent items more and expects them in time order.
    items.sort_by_key(|(t, _, _, _)| *t);
    let mut set = TrainingSet::default();
    for (t, id, group, item) in items {
        set.items.push(item);
        set.card_ids.push(id);
        set.reviewed_ms.push(t);
        set.groups.push(group);
    }
    set
}

/// Fitted weights: the global set, and the groups' own by
/// [`WeightGroup::as_str`].
pub struct Fit {
    pub params: Vec<f64>,
    pub groups: BTreeMap<String, Vec<f64>>,
}

/// Trains the global weights on `all`, then each large enough group's own,
/// kept only if they predict the group better.
///
/// The test is on the latest fifth of `all`: the group's own weights and
/// global ones are both fitted on the reviews from before it, and the group's
/// reviews in it decide. Then a winner is refitted on all its reviews.
/// CPU-bound for seconds: run it off the async runtime.
pub fn optimize_groups(all: TrainingSet) -> anyhow::Result<Fit> {
    let params = optimize(all.clone())?;
    let mut fit = Fit {
        params,
        groups: BTreeMap::new(),
    };
    let candidates: Vec<WeightGroup> = WeightGroup::ALL
        .into_iter()
        .filter(|&g| all.count(g) >= MIN_GROUP_ITEMS)
        .collect();
    if candidates.is_empty() {
        return Ok(fit);
    }
    let len = all.items.len();
    let Some(&cutoff) = all.reviewed_ms.get(len - len / 5) else {
        return Ok(fit);
    };
    let (past, recent) = all.clone().split_before(cutoff);
    // The global weights still cover every group.
    let shared = match optimize(past.clone()).and_then(|w| model(&w)) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("fsrs held-out global weights: {e:#}");
            return Ok(fit);
        }
    };
    for g in candidates {
        let own = beats_shared(&shared, past.of(g), recent.of(g))
            .and_then(|better| better.then(|| optimize(all.of(g))).transpose());
        match own {
            Ok(Some(w)) => {
                fit.groups.insert(g.as_str().to_string(), w);
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("fsrs {} weights: {e:#}", g.as_str()),
        }
    }
    Ok(fit)
}

/// Whether weights fitted on `train` alone predict `test` better than
/// `shared` does.
fn beats_shared(shared: &FSRS, train: TrainingSet, test: TrainingSet) -> anyhow::Result<bool> {
    if train.items.len() < MIN_ITEMS || test.items.len() < MIN_TEST_ITEMS {
        return Ok(false);
    }
    let own = evaluate(&model(&optimize(train)?)?, test.clone())?;
    Ok(own.log_loss < evaluate(shared, test)?.log_loss)
}

fn model(w: &[f64]) -> anyhow::Result<FSRS> {
    let w: Vec<f32> = w.iter().map(|&x| x as f32).collect();
    FSRS::new(&w).map_err(|e| anyhow::anyhow!("fsrs model: {e:?}"))
}

fn evaluate(model: &FSRS, set: TrainingSet) -> anyhow::Result<ModelEvaluation> {
    model
        .evaluate_with_card_ids(set.items, set.card_ids, |_| true)
        .map_err(|e| anyhow::anyhow!("fsrs evaluate: {e:?}"))
}

impl TrainingSet {
    /// The items last reviewed before `ms`, and the rest.
    fn split_before(mut self, ms: i64) -> (Self, Self) {
        let at = self.reviewed_ms.partition_point(|&t| t < ms);
        let rest = Self {
            items: self.items.split_off(at),
            card_ids: self.card_ids.split_off(at),
            reviewed_ms: self.reviewed_ms.split_off(at),
            groups: self.groups.split_off(at),
        };
        (self, rest)
    }

    fn count(&self, g: WeightGroup) -> usize {
        self.groups.iter().filter(|&&x| x == Some(g)).count()
    }

    /// The items of group `g`.
    fn of(&self, g: WeightGroup) -> Self {
        let rows = (self.items.iter())
            .zip(&self.card_ids)
            .zip(&self.reviewed_ms)
            .zip(&self.groups);
        let mut set = Self::default();
        for (((item, &id), &t), _) in rows.filter(|(_, x)| **x == Some(g)) {
            set.items.push(item.clone());
            set.card_ids.push(id);
            set.reviewed_ms.push(t);
            set.groups.push(Some(g));
        }
        set
    }
}

/// Trains FSRS-7 weights on `set`.
fn optimize(set: TrainingSet) -> anyhow::Result<Vec<f64>> {
    let w = fsrs::compute_parameters(ComputeParametersInput {
        train_set: set.items,
        card_ids: Some(set.card_ids),
        ..ComputeParametersInput::default()
    })
    .map_err(|e| anyhow::anyhow!("fsrs training: {e:?}"))?;
    anyhow::ensure!(
        w.len() == WEIGHT_COUNT && w.iter().all(|x| x.is_finite()),
        "fsrs returned {} weights",
        w.len()
    );
    Ok(w.into_iter().map(f64::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn at(day: i64, rating: u8) -> Answer {
        at_ms(day * DAY, rating)
    }

    fn at_ms(reviewed_ms: i64, rating: u8) -> Answer {
        Answer {
            reviewed_ms,
            rating,
        }
    }

    fn deltas(item: &FSRSItem) -> Vec<f32> {
        item.reviews.iter().map(|r| r.delta_t).collect()
    }

    #[test]
    fn every_answer_after_the_first_ends_an_item_same_day_ones_included() {
        let set = build_items([CardHistory {
            // Twice on day 0, six hours apart, then 2 and 5 days later.
            answers: vec![at(0, 3), at_ms(DAY / 4, 1), at(2, 3), at(7, 4)],
            reps: 4,
            group: None,
        }]);
        assert_eq!(set.items.len(), 3);
        assert_eq!(deltas(&set.items[0]), vec![0.0, 0.25]);
        assert_eq!(deltas(&set.items[1]), vec![0.0, 0.25, 1.75]);
        assert_eq!(deltas(&set.items[2]), vec![0.0, 0.25, 1.75, 5.0]);
        assert_eq!(set.items[2].reviews[3].rating, 4);
        assert_eq!(set.card_ids, vec![0, 0, 0]);
    }

    #[test]
    fn only_the_last_reps_answers_count_and_incomplete_histories_are_skipped() {
        let set = build_items([
            // Reset after the first two answers: only the last two are its history.
            CardHistory {
                answers: vec![at(0, 3), at(3, 3), at(10, 3), at(12, 3)],
                reps: 2,
                group: None,
            },
            // Reviewed before the log existed.
            CardHistory {
                answers: vec![at(0, 3), at(5, 3)],
                reps: 5,
                group: None,
            },
        ]);
        assert_eq!(set.items.len(), 1);
        assert_eq!(deltas(&set.items[0]), vec![0.0, 2.0]);
    }

    #[test]
    fn items_come_out_in_time_order_across_cards_with_their_card() {
        let set = build_items([
            CardHistory {
                answers: vec![at(10, 3), at(20, 3)],
                reps: 2,
                group: None,
            },
            CardHistory {
                answers: vec![at(0, 3), at(4, 3)],
                reps: 2,
                group: None,
            },
        ]);
        assert_eq!(
            set.items.iter().map(deltas).collect::<Vec<_>>(),
            [vec![0.0, 4.0], vec![0.0, 10.0]]
        );
        assert_eq!(set.card_ids, vec![1, 0]);
    }

    #[test]
    fn optimizes_a_synthetic_history_into_a_valid_weight_set() {
        // Cards answered Good on an expanding schedule, with some lapses.
        let cards = (0..200).map(|i| {
            let mut day = 0;
            let mut answers = vec![at(0, 3)];
            for step in [1, 3, 8, 20] {
                day += step;
                answers.push(at(day, if (i + step) % 7 == 0 { 1 } else { 3 }));
            }
            let reps = answers.len();
            CardHistory {
                answers,
                reps,
                group: None,
            }
        });
        let set = build_items(cards);
        assert!(set.items.len() >= MIN_ITEMS);
        let w = optimize(set).unwrap();
        assert_eq!(w.len(), WEIGHT_COUNT);
        assert!(w.iter().all(|x| x.is_finite()));
    }

    /// `n` cards answered on an expanding schedule, started evenly over 300
    /// days; `forgets` says whether the answer after a wait of that many days
    /// is Again.
    fn deck(
        n: usize,
        group: WeightGroup,
        forgets: impl Fn(usize, i64) -> bool,
    ) -> Vec<CardHistory> {
        (0..n)
            .map(|i| {
                let mut day = (i * 300 / n) as i64;
                let mut answers = vec![at(day, 3)];
                for step in [1, 3, 8, 20] {
                    day += step;
                    answers.push(at(day, if forgets(i, step) { 1 } else { 3 }));
                }
                let reps = answers.len();
                CardHistory {
                    answers,
                    reps,
                    group: Some(group),
                }
            })
            .collect()
    }

    /// `words` and `kanji_writing` cards fitted together.
    fn fit(
        words: usize,
        word_forgets: impl Fn(usize, i64) -> bool,
        kanji: usize,
        kanji_forgets: impl Fn(usize, i64) -> bool,
    ) -> Fit {
        let mut cards = deck(words, WeightGroup::WordRecognition, word_forgets);
        cards.extend(deck(kanji, WeightGroup::KanjiWriting, kanji_forgets));
        optimize_groups(build_items(cards)).unwrap()
    }

    #[test]
    fn a_group_too_small_to_test_keeps_the_global_weights() {
        // 20 cards, 4 items each: under MIN_GROUP_ITEMS.
        let words = |i: usize, step: i64| (i + step as usize).is_multiple_of(7);
        let fit = fit(200, words, 20, |_, step| step >= 8);
        assert_eq!(fit.params.len(), WEIGHT_COUNT);
        assert!(!fit.groups.contains_key("kanji_writing"));
    }

    #[test]
    fn a_group_that_forgets_differently_gets_its_own_weights() {
        // Words stick; writing is forgotten after every wait of a week or more.
        let words = |i: usize, step: i64| (i + step as usize).is_multiple_of(11);
        let writing = |i: usize, step: i64| step >= 8 && !i.is_multiple_of(5);
        let fit = fit(300, words, 100, writing);
        let own = &fit.groups["kanji_writing"];
        assert_eq!(own.len(), WEIGHT_COUNT);
        assert_ne!(own, &fit.params);
    }

    #[test]
    fn a_group_that_forgets_like_the_rest_keeps_the_global_weights() {
        let forgets = |i: usize, step: i64| (i + step as usize).is_multiple_of(7);
        let fit = fit(300, forgets, 100, forgets);
        assert!(!fit.groups.contains_key("kanji_writing"));
    }

    #[test]
    fn a_group_splits_out_its_own_items_in_order() {
        let mut cards = deck(3, WeightGroup::WordRecall, |_, _| false);
        cards.extend(deck(2, WeightGroup::KanjiMeaning, |_, _| false));
        let all = build_items(cards);
        let kanji = all.of(WeightGroup::KanjiMeaning);
        assert_eq!(kanji.items.len(), 8);
        assert_eq!(all.count(WeightGroup::WordRecall), 12);
        assert!(kanji.card_ids.iter().all(|&id| id >= 3));
        assert!(kanji.reviewed_ms.is_sorted());
        let (past, recent) = all.split_before(10 * DAY);
        assert!(past.reviewed_ms.iter().all(|&t| t < 10 * DAY));
        assert!(recent.reviewed_ms.iter().all(|&t| t >= 10 * DAY));
        assert_eq!(past.items.len() + recent.items.len(), 20);
    }
}
