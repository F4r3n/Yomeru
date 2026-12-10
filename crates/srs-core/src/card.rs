use serde::{Deserialize, Serialize};

/// Where a card is in learning, with lowercase serde names so it round-trips
/// cleanly to JSON in IDB / storage.local. Set by [`crate::review_card_with`]
/// from the interval FSRS gives: under a day is (re)learning, a day or more
/// is review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CardState {
    #[default]
    New,
    Learning,
    Review,
    Relearning,
}

/// A single vocabulary card.
///
/// Timestamps are Unix epoch milliseconds (f64, matches JS `Date.now()`).
/// `sequence` is the JMdict `ent_seq` of the dictionary entry the card was
/// added from — it's the only identity carried here. Display data (headword,
/// reading, glosses) is looked up from JMdict at render time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SrsCard {
    pub sequence: u32,
    pub added_ms: f64,

    pub due_ms: f64,
    pub stability: f64,
    pub difficulty: f64,
    /// FSRS-7's fast stability trace. `None` on a card last reviewed before
    /// FSRS-7 (or by an app that predates it): the scheduler then takes it as
    /// equal to `stability`, as fsrs does itself when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stability_fast: Option<f64>,
    pub reps: u32,
    pub lapses: u32,
    pub state: CardState,
    pub last_review_ms: Option<f64>,
}
