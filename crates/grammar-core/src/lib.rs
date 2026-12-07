//! Grammar dictionary: Yomeru's own `data/grammar.toml`, compiled into
//! `grammar.bin` at build time (feature `build`) and shipped with the app
//! like JMdict, then loaded and looked up in text here.

mod answer;
#[cfg(feature = "build")]
mod compile;
mod dict;
mod format;
pub mod types;

#[cfg(all(test, feature = "build"))]
mod tests;

#[cfg(feature = "jmdict")]
pub use answer::JmdictVocabulary;
pub use answer::{Verdict, Vocabulary};
#[cfg(feature = "build")]
pub use compile::{Compiled, compile};
pub use dict::{GrammarDict, HOVER_MIN_CHARS};
pub use format::FORMAT_VERSION;
pub use types::{AFTER_KINDS, AnswerCheck, Example, GrammarEntry, Inflection, Related, Rich, Span};

/// The points the breakdown often reads wrong on text it has never seen:
/// right less than 70% of the time, and wrong at least twice, on first
/// contact with the held-out sets `data/grammar-fresh5..13.txt` and
/// `grammar-news5..13.txt` (before any rule was written from them). The
/// app shows them as uncertain rather than hiding them. Recompute from new
/// held-out sets; don't tune it on the sets the rules were written from.
pub const UNSURE: &[&str] = &[
    "sa-particle",
    "koto-da-advice",
    "ippai",
    "koto-wa-nai",
    "soreni",
    "tate",
    "to-wa-ie",
    "to-wa-surprise",
    "toosu",
    "ato-quantity",
    "ue-ni",
    "te-wa-te-wa",
    "mono-reason",
    "koto-ni-emotion",
    "tokoro-ni",
    "garu",
    "demo",
    "koto-ga-aru-sometimes",
    "ta-tokoro-discovery",
    "nasaru",
    "to-conditional",
    "de-wa-naku",
    "mou",
    "dai-age",
    "sugiru",
    "to-douji-ni",
    "ijou-ni",
    "aida",
    "kiru",
    "yori-hou-ga",
    "kakaru",
    "temo",
    "ka-suru",
    "ta-ato-de",
    "koro",
    "causative",
];

/// Whether the breakdown's reading of point `id` is often wrong ([`UNSURE`]).
pub fn unsure(id: &str) -> bool {
    UNSURE.contains(&id)
}
