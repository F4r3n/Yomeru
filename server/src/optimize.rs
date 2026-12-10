//! Per-user FSRS weight optimization from the review log.
//!
//! Produces FSRS-7 weights (34), the model the clients' `srs-core` scheduler
//! runs. Pure apart from the training itself, so the history → training-set
//! conversion is unit-tested.

use fsrs::{ComputeParametersInput, FSRSItem, FSRSReview};

/// Number of FSRS-7 weights, as fsrs defines them. Must match the clients'
/// `srs_core::WEIGHT_COUNT`.
pub const WEIGHT_COUNT: usize = srs_core::WEIGHT_COUNT;

/// Fewer training items than this and the 34 weights would mostly fit noise,
/// which isn't worth replacing the defaults for.
pub const MIN_ITEMS: usize = 64;

const DAY_MS: f64 = 86_400_000.0;

/// One logged scheduled review.
#[derive(Debug, Clone, Copy)]
pub struct Answer {
    pub reviewed_ms: i64,
    /// 1 = Again … 4 = Easy.
    pub rating: u8,
}

/// A card's logged reviews plus its current `reps`, which says how many of
/// them belong to its current history.
pub struct CardHistory {
    pub answers: Vec<Answer>,
    pub reps: usize,
}

/// What fsrs trains on: items oldest last review first, and for each the
/// card it came from, so FSRS-7 can train a card's items as one growing
/// history.
#[derive(Debug, Default)]
pub struct TrainingSet {
    pub items: Vec<FSRSItem>,
    pub card_ids: Vec<i64>,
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
    let mut items: Vec<(i64, i64, FSRSItem)> = Vec::new();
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
                    FSRSItem {
                        reviews: reviews.clone(),
                    },
                ));
            }
        }
    }
    // fsrs weights recent items more and expects them in time order.
    items.sort_by_key(|(t, _, _)| *t);
    let (card_ids, items) = items.into_iter().map(|(_, id, item)| (id, item)).unzip();
    TrainingSet { items, card_ids }
}

/// Trains FSRS-7 weights on `set`. CPU-bound for up to a few seconds: run it
/// off the async runtime.
pub fn optimize(set: TrainingSet) -> anyhow::Result<Vec<f64>> {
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
            },
            // Reviewed before the log existed.
            CardHistory {
                answers: vec![at(0, 3), at(5, 3)],
                reps: 5,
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
            },
            CardHistory {
                answers: vec![at(0, 3), at(4, 3)],
                reps: 2,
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
            CardHistory { answers, reps }
        });
        let set = build_items(cards);
        assert!(set.items.len() >= MIN_ITEMS);
        let w = optimize(set).unwrap();
        assert_eq!(w.len(), WEIGHT_COUNT);
        assert!(w.iter().all(|x| x.is_finite()));
    }
}
