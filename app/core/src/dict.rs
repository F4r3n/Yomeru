//! Pure helpers over dictionary entries: which headword and reading to show,
//! short glosses, frequency labels. Lookups themselves go through
//! [`crate::platform::DictClient`].

pub use jmdict_types::label::*;

use crate::types::CardDirection;

pub fn direction_label(d: CardDirection) -> &'static str {
    match d {
        CardDirection::Recognition => "Recognition",
        CardDirection::Recall => "Recall",
        CardDirection::Meaning => "Kanji",
        CardDirection::Production => "Writing",
        CardDirection::Writing => "Kanji writing",
    }
}
