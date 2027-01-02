//! How a typed grammar answer compares with the example it answers: the
//! blank of a training question ([`blank`]), the sentence word by word, its
//! forms, roles and politeness, and the training session that asks
//! ([`train`]).
//!
//! Pure functions over the sentence's words ([`yomeru_api::SentenceWord`]),
//! which the caller looks up. `yomeru_core::grammar::judge` puts them
//! together with the app's dictionary client.

pub use grammar_core::types::{bare_formation, form_runs, plain, struck_runs};
pub use grammar_core::{
    AnswerCheck, Example, GrammarEntry, GrammarSummary, Jlpt, Misuse, PointId, Related, Rich, Span,
    Variety, Verdict,
};

pub mod blank;
mod compare;
mod endings;
mod hints;
mod politeness;
mod reading;
mod roles;
pub mod train;

use compare::Keys;
pub use compare::{Diff, Register, closest_also, register, sentence_diff, topic_is_optional};
pub use hints::{WordHint, hint_words};
pub use politeness::{PairWord, Respect, Tone, WordPair, WordRegister, word_notes, word_pairs};
pub use roles::{FormSlip, Gaps, RoleSlip, sentence_gaps, stray};
