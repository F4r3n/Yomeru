use crate::card::{CardState, SrsCard};
use fsrs::{MemoryState, FSRS};

/// FSRS rating: 4-grade Again/Hard/Good/Easy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewRating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl ReviewRating {
    pub fn from_u8(n: u8) -> Self {
        match n {
            1 => Self::Again,
            2 => Self::Hard,
            3 => Self::Good,
            4 => Self::Easy,
            _ => Self::Good,
        }
    }
}

/// Default target retention. Matches Anki/FSRS reference default.
pub const DEFAULT_REQUEST_RETENTION: f64 = 0.9;

/// Practical bounds for desired retention. Outside this band FSRS schedules
/// either runaway-long (→1.0) or punishingly short (→0.0) intervals, so any
/// caller-supplied value is clamped here before it reaches the scheduler.
pub const MIN_REQUEST_RETENTION: f64 = 0.70;
pub const MAX_REQUEST_RETENTION: f64 = 0.97;

/// Number of FSRS-7 model weights, as fsrs defines them. The server's
/// optimizer returns this many; any other count (an FSRS-5 set saved before
/// FSRS-7) is ignored for the defaults.
pub const WEIGHT_COUNT: usize = array_len(&fsrs::DEFAULT_PARAMETERS);

const fn array_len<const N: usize>(_: &[f32; N]) -> usize {
    N
}

const MS_PER_DAY: f64 = 86_400_000.0;
const MINUTE_DAYS: f64 = 1.0 / (24.0 * 60.0);

/// A century: past this an interval means "known", and the due date must
/// stay representable.
const MAX_INTERVAL_DAYS: f64 = 36_500.0;

/// The default FSRS-7 weights.
pub fn default_weights() -> [f64; WEIGHT_COUNT] {
    fsrs::DEFAULT_PARAMETERS.map(f64::from)
}

/// `w` as a weight set, or `None` if it has the wrong length or a non-finite
/// value.
pub fn valid_weights(w: &[f64]) -> Option<[f64; WEIGHT_COUNT]> {
    <[f64; WEIGHT_COUNT]>::try_from(w)
        .ok()
        .filter(|w| w.iter().all(|x| x.is_finite()))
}

/// The FSRS-7 model with `weights`, or with the defaults when they are
/// absent or invalid.
fn model(weights: Option<&[f64]>) -> FSRS {
    weights
        .and_then(valid_weights)
        .and_then(|w| FSRS::new(&w.map(|x| x as f32)).ok())
        // `FSRS::default()` is the FSRS-7 default set (fsrs's `new(&[])`).
        .unwrap_or_default()
}

/// Create a brand-new card. State = New, stability/difficulty 0, due immediately.
pub fn new_card(sequence: u32, now_ms: f64) -> SrsCard {
    SrsCard {
        sequence,
        added_ms: now_ms,
        due_ms: now_ms,
        stability: 0.0,
        difficulty: 0.0,
        stability_fast: None,
        reps: 0,
        lapses: 0,
        state: CardState::New,
        last_review_ms: None,
    }
}

/// Apply a review to a card at the default 0.9 target retention. Returns the
/// updated card with FSRS-scheduled `due_ms`.
pub fn review_card(card: SrsCard, rating: ReviewRating, now_ms: f64) -> SrsCard {
    review_card_with_retention(card, rating, now_ms, DEFAULT_REQUEST_RETENTION)
}

/// Apply a review at a caller-chosen target retention. `request_retention` is
/// clamped to `[MIN_REQUEST_RETENTION, MAX_REQUEST_RETENTION]`.
pub fn review_card_with_retention(
    card: SrsCard,
    rating: ReviewRating,
    now_ms: f64,
    request_retention: f64,
) -> SrsCard {
    review_card_with(card, rating, now_ms, request_retention, None)
}

/// Apply a review with custom model `weights` (from the optimizer). Invalid
/// or absent weights fall back to the defaults.
///
/// FSRS-7 updates the card's memory on every answer, same-day ones included.
/// The wait is the learning steps rs-fsrs used, which FSRS's default weights
/// were fit on (Anki's logs have them): a new card comes back after 1, 5 or
/// 10 minutes for Again, Hard or Good; a (re)learning one after 5 or 10
/// minutes for Again or Hard; a forgotten review card relearns after 5. A
/// card leaves its steps on Good or Easy (Easy from new too) with FSRS-7's
/// interval in whole days, fuzzed.
pub fn review_card_with(
    card: SrsCard,
    rating: ReviewRating,
    now_ms: f64,
    request_retention: f64,
    weights: Option<&[f64]>,
) -> SrsCard {
    let fsrs = model(weights);
    let retention = request_retention.clamp(MIN_REQUEST_RETENTION, MAX_REQUEST_RETENTION) as f32;
    let memory = memory_state(&card);
    let elapsed_days = memory.map_or(0.0, |_| {
        let last_ms = card.last_review_ms.unwrap_or(card.added_ms);
        ((now_ms - last_ms) / MS_PER_DAY).max(0.0) as f32
    });
    // A stored state fsrs rejects (non-finite, out of range) starts over
    // rather than leaving the card stuck.
    let next = fsrs
        .next_states_with_elapsed_days(memory, retention, elapsed_days)
        .or_else(|_| fsrs.next_states_with_elapsed_days(None, retention, 0.0));
    let Ok(next) = next else {
        // Unreachable with valid weights; keep the card moving all the same.
        return SrsCard {
            due_ms: now_ms + MS_PER_DAY,
            reps: card.reps + 1,
            last_review_ms: Some(now_ms),
            ..card
        };
    };
    let days = |interval: f32| whole_days(f64::from(interval));
    let (hard, good, easy) = (
        days(next.hard.interval),
        days(next.good.interval),
        days(next.easy.interval),
    );
    let fuzzed =
        |d: f64| fuzz(d, fuzz_seed(now_ms, card.reps, card.difficulty)).min(MAX_INTERVAL_DAYS);

    use CardState::{Learning, New, Relearning, Review};
    use ReviewRating::{Again, Easy, Good, Hard};
    let (wait_days, state) = match (card.state, rating) {
        (New, Again) => (MINUTE_DAYS, Learning),
        (New, Hard) => (5.0 * MINUTE_DAYS, Learning),
        (New, Good) => (10.0 * MINUTE_DAYS, Learning),
        (New, Easy) => (fuzzed(easy), Review),
        (Learning | Relearning, Again) => (5.0 * MINUTE_DAYS, card.state),
        (Learning | Relearning, Hard) => (10.0 * MINUTE_DAYS, card.state),
        (Learning | Relearning, Good) => (fuzzed(good), Review),
        (Learning | Relearning, Easy) => (fuzzed(easy.max(good + 1.0)), Review),
        (Review, Again) => (5.0 * MINUTE_DAYS, Relearning),
        // Kept in order, as rs-fsrs did: Hard ≤ Good < Easy.
        (Review, Hard) => (fuzzed(hard.min(good)), Review),
        (Review, Good) => (fuzzed(good.max(hard.min(good) + 1.0)), Review),
        (Review, Easy) => {
            let good = good.max(hard.min(good) + 1.0);
            (fuzzed(easy.max(good + 1.0)), Review)
        }
    };
    let item = match rating {
        Again => next.again,
        Hard => next.hard,
        Good => next.good,
        Easy => next.easy,
    };
    let lapsed = rating == Again && card.state == Review;
    SrsCard {
        due_ms: now_ms + wait_days * MS_PER_DAY,
        stability: f64::from(item.memory.stability),
        difficulty: f64::from(item.memory.difficulty),
        stability_fast: Some(f64::from(item.memory.stability_fast)),
        reps: card.reps + 1,
        lapses: card.lapses + u32::from(lapsed),
        state,
        last_review_ms: Some(now_ms),
        ..card
    }
}

/// The card's memory for fsrs: `None` for a card never reviewed. A card last
/// reviewed under FSRS-5 has no fast trace and gets its stability for it.
fn memory_state(card: &SrsCard) -> Option<MemoryState> {
    (card.state != CardState::New && card.stability > 0.0).then(|| MemoryState {
        stability: card.stability as f32,
        difficulty: card.difficulty as f32,
        stability_fast: card.stability_fast.unwrap_or(card.stability) as f32,
    })
}

/// FSRS's interval as the whole days a card leaving its steps waits: at
/// least one.
fn whole_days(interval: f64) -> f64 {
    if interval.is_finite() {
        interval.round().clamp(1.0, MAX_INTERVAL_DAYS)
    } else {
        1.0
    }
}

/// Anki's fuzz: a whole number of days drawn from a band around `days` that
/// widens by 15 % of the part between 2.5 and 7 days, 10 % up to 20 days and
/// 5 % beyond, plus a day.
fn fuzz(days: f64, seed: u64) -> f64 {
    if days < 2.5 {
        return days;
    }
    let band = |lo: f64, hi: f64, factor: f64| factor * (days.min(hi) - lo).max(0.0);
    let delta = 1.0 + band(2.5, 7.0, 0.15) + band(7.0, 20.0, 0.10) + band(20.0, f64::MAX, 0.05);
    let lo = (days - delta).round().max(2.0);
    let hi = (days + delta).round();
    (lo + unit_interval(seed) * (hi - lo + 1.0)).floor().min(hi)
}

/// A seed from the review itself, so the same review always lands on the
/// same day: replays and tests are deterministic.
fn fuzz_seed(now_ms: f64, reps: u32, difficulty: f64) -> u64 {
    now_ms.to_bits() ^ u64::from(reps).rotate_left(32) ^ difficulty.to_bits().rotate_left(17)
}

/// `seed` mixed (SplitMix64) into a number in `[0, 1)`.
fn unit_interval(seed: u64) -> f64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardState;

    const DAY_MS: f64 = 86_400_000.0;

    fn base_card() -> SrsCard {
        // Use any sequence; identity isn't exercised by these tests.
        new_card(1_000_001, 0.0)
    }

    #[test]
    fn new_card_is_immediately_due_and_new_state() {
        let c = base_card();
        assert_eq!(c.due_ms, 0.0);
        assert_eq!(c.reps, 0);
        assert_eq!(c.lapses, 0);
        assert_eq!(c.state, CardState::New);
        assert_eq!(c.stability, 0.0);
    }

    #[test]
    fn good_review_advances_state_and_stability() {
        let c = base_card();
        let c = review_card(c, ReviewRating::Good, 0.0);
        assert!(c.reps >= 1);
        assert!(c.stability > 0.0);
        assert!(c.difficulty > 0.0);
        assert!(c.due_ms > 0.0);
        assert_ne!(c.state, CardState::New);
    }

    #[test]
    fn again_after_mature_keeps_partial_stability() {
        let mut c = base_card();
        c = review_card(c, ReviewRating::Good, 0.0);
        c = review_card(c, ReviewRating::Good, DAY_MS);
        c = review_card(c, ReviewRating::Good, 7.0 * DAY_MS);
        let stab_before = c.stability;

        let c = review_card(c, ReviewRating::Again, 20.0 * DAY_MS);
        assert_eq!(c.lapses, 1);
        // FSRS keeps partial stability rather than zeroing — the whole point of
        // moving off SM-2.
        assert!(c.stability > 0.0);
        assert!(c.stability < stab_before);
    }

    #[test]
    fn easy_yields_at_least_good_interval() {
        let now = 0.0;
        let good = review_card(base_card(), ReviewRating::Good, now);
        let easy = review_card(base_card(), ReviewRating::Easy, now);
        assert!(easy.stability >= good.stability);
    }

    #[test]
    fn hard_yields_at_most_good_interval() {
        let now = 0.0;
        let hard = review_card(base_card(), ReviewRating::Hard, now);
        let good = review_card(base_card(), ReviewRating::Good, now);
        assert!(hard.stability <= good.stability);
    }

    #[test]
    fn rating_from_u8_known_values() {
        assert_eq!(ReviewRating::from_u8(1), ReviewRating::Again);
        assert_eq!(ReviewRating::from_u8(2), ReviewRating::Hard);
        assert_eq!(ReviewRating::from_u8(3), ReviewRating::Good);
        assert_eq!(ReviewRating::from_u8(4), ReviewRating::Easy);
    }

    #[test]
    fn rating_from_u8_unknown_defaults_to_good() {
        assert_eq!(ReviewRating::from_u8(0), ReviewRating::Good);
        assert_eq!(ReviewRating::from_u8(99), ReviewRating::Good);
    }

    #[test]
    fn last_review_ms_set_after_review() {
        let c = review_card(base_card(), ReviewRating::Good, 12345.0);
        assert_eq!(c.last_review_ms, Some(12345.0));
    }

    #[test]
    fn default_retention_matches_plain_review_card() {
        // The fuzz seed is derived from (now, reps, difficulty, stability),
        // identical for both calls, so the results must match exactly.
        let a = review_card(base_card(), ReviewRating::Good, 0.0);
        let b = review_card_with_retention(
            base_card(),
            ReviewRating::Good,
            0.0,
            DEFAULT_REQUEST_RETENTION,
        );
        assert_eq!(a.stability, b.stability);
        assert_eq!(a.due_ms, b.due_ms);
    }

    #[test]
    fn lower_retention_schedules_further_out() {
        // Stability after the first Good review is independent of retention;
        // the resulting interval is not — a lower target pushes due_ms later.
        let strict = review_card_with_retention(base_card(), ReviewRating::Good, 0.0, 0.95);
        let relaxed = review_card_with_retention(base_card(), ReviewRating::Good, 0.0, 0.80);
        assert!(relaxed.due_ms >= strict.due_ms);
    }

    #[test]
    fn retention_is_clamped_to_safe_range() {
        // An absurd value must not panic and must behave like the clamp bound.
        let absurd = review_card_with_retention(base_card(), ReviewRating::Good, 0.0, 0.01);
        let at_min =
            review_card_with_retention(base_card(), ReviewRating::Good, 0.0, MIN_REQUEST_RETENTION);
        assert_eq!(absurd.due_ms, at_min.due_ms);
    }

    #[test]
    fn custom_weights_change_the_schedule_and_bad_ones_are_ignored() {
        let mut w = default_weights();
        // w[2] is the initial stability after a first "Good".
        w[2] *= 4.0;
        let stock = review_card(base_card(), ReviewRating::Good, 0.0);
        let tuned = review_card_with(base_card(), ReviewRating::Good, 0.0, 0.9, Some(&w));
        assert!(tuned.stability > stock.stability);

        let short = review_card_with(base_card(), ReviewRating::Good, 0.0, 0.9, Some(&w[..5]));
        assert_eq!(short.stability, stock.stability);
        let mut nan = w;
        nan[0] = f64::NAN;
        let bad = review_card_with(base_card(), ReviewRating::Good, 0.0, 0.9, Some(&nan));
        assert_eq!(bad.stability, stock.stability);
    }

    /// A card as FSRS-5 left it: review state, no fast trace.
    fn fsrs5_card() -> SrsCard {
        SrsCard {
            stability: 12.0,
            difficulty: 5.0,
            stability_fast: None,
            reps: 4,
            state: CardState::Review,
            last_review_ms: Some(0.0),
            due_ms: 12.0 * DAY_MS,
            ..base_card()
        }
    }

    #[test]
    fn a_card_without_a_fast_trace_reviews_as_if_it_equalled_stability() {
        let bridged = review_card(fsrs5_card(), ReviewRating::Good, 12.0 * DAY_MS);
        let explicit = review_card(
            SrsCard {
                stability_fast: Some(12.0),
                ..fsrs5_card()
            },
            ReviewRating::Good,
            12.0 * DAY_MS,
        );
        assert_eq!(bridged.stability, explicit.stability);
        assert_eq!(bridged.due_ms, explicit.due_ms);
        assert!(bridged.stability_fast.is_some());
        assert!(bridged.stability > 12.0);
    }

    #[test]
    fn new_cards_go_through_the_learning_steps() {
        let wait = |c: &SrsCard, from: f64| ((c.due_ms - from) / DAY_MS * 1440.0).round();
        for (rating, minutes) in [
            (ReviewRating::Again, 1.0),
            (ReviewRating::Hard, 5.0),
            (ReviewRating::Good, 10.0),
        ] {
            let c = review_card(base_card(), rating, 0.0);
            assert_eq!(c.state, CardState::Learning);
            assert_eq!(wait(&c, 0.0), minutes, "{rating:?}");
        }
        // Good out of a step leaves it with FSRS-7's interval, whole days.
        let c = review_card(base_card(), ReviewRating::Good, 0.0);
        let at = 10.0 * 60_000.0;
        let c = review_card(c, ReviewRating::Good, at);
        assert_eq!(c.state, CardState::Review);
        let days = (c.due_ms - at) / DAY_MS;
        assert!(days >= 1.0 && days == days.round(), "{days}");
        // Easy skips the steps.
        let c = review_card(base_card(), ReviewRating::Easy, 0.0);
        assert_eq!(c.state, CardState::Review);
        assert!(c.due_ms >= DAY_MS);
    }

    #[test]
    fn steps_never_loop_past_good() {
        // Again twice, then Good: out of the steps, not minutes again.
        let c = review_card(base_card(), ReviewRating::Again, 0.0);
        let at = c.due_ms;
        let c = review_card(c, ReviewRating::Again, at);
        let at = c.due_ms;
        let c = review_card(c, ReviewRating::Good, at);
        assert_eq!(c.state, CardState::Review);
        assert!(c.due_ms - at >= DAY_MS);
    }

    #[test]
    fn again_on_a_review_card_is_a_lapse_and_relearns_for_five_minutes() {
        let at = 12.0 * DAY_MS;
        let c = review_card(fsrs5_card(), ReviewRating::Again, at);
        assert_eq!(c.lapses, 1);
        assert_eq!(c.state, CardState::Relearning);
        assert_eq!(((c.due_ms - at) / 60_000.0).round(), 5.0);
        let back = c.due_ms;
        let c = review_card(c, ReviewRating::Good, back);
        assert_eq!(c.state, CardState::Review);
        assert_eq!(c.lapses, 1);
        assert!(c.due_ms - back >= DAY_MS);
    }

    #[test]
    fn review_intervals_keep_hard_good_easy_in_order() {
        let at = 12.0 * DAY_MS;
        let days = |r| (review_card(fsrs5_card(), r, at).due_ms - at) / DAY_MS;
        let (hard, good, easy) = (
            days(ReviewRating::Hard),
            days(ReviewRating::Good),
            days(ReviewRating::Easy),
        );
        assert!(hard <= good && good < easy, "{hard} {good} {easy}");
    }

    #[test]
    fn intervals_of_a_day_or_more_are_whole_days_within_the_fuzz_band() {
        for i in 0..200 {
            let now = 12.0 * DAY_MS + f64::from(i) * 1000.0;
            let c = review_card(fsrs5_card(), ReviewRating::Good, now);
            let days = (c.due_ms - now) / DAY_MS;
            assert_eq!(days, days.round());
            assert_eq!(c.state, CardState::Review);
        }
        for days in [3.0, 10.0, 100.0, 1000.0] {
            for seed in 0..500 {
                let d = fuzz(days, seed);
                assert!(
                    (days * 0.9 - 2.0..=days * 1.1 + 2.0).contains(&d),
                    "{days} → {d}"
                );
            }
        }
    }

    #[test]
    fn an_fsrs5_weight_set_falls_back_to_the_defaults() {
        let fsrs5 = [0.4; 19];
        let stock = review_card(base_card(), ReviewRating::Good, 0.0);
        let old = review_card_with(base_card(), ReviewRating::Good, 0.0, 0.9, Some(&fsrs5));
        assert_eq!(old.stability, stock.stability);
        assert_eq!(old.due_ms, stock.due_ms);
    }

    #[test]
    fn the_fast_trace_is_optional_in_json() {
        let card: SrsCard = serde_json_from(
            r#"{"sequence":1,"added_ms":0,"due_ms":0,"stability":3,"difficulty":5,
                "reps":1,"lapses":0,"state":"review","last_review_ms":0}"#,
        );
        assert_eq!(card.stability_fast, None);
        let new = new_card(1, 0.0);
        assert!(!serde_json_to(&new).contains("stability_fast"));
        let reviewed = review_card(new, ReviewRating::Good, 0.0);
        assert!(serde_json_to(&reviewed).contains("stability_fast"));
    }

    fn serde_json_from(s: &str) -> SrsCard {
        serde_json::from_str(s).unwrap()
    }

    fn serde_json_to(c: &SrsCard) -> String {
        serde_json::to_string(c).unwrap()
    }
}
