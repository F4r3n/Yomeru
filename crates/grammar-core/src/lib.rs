//! Grammar dictionary: Yomeru's own `data/grammar.toml`, compiled into
//! `grammar.bin` at build time (feature `build`) and shipped with the app
//! like JMdict, then loaded and looked up in text here.

mod answer;
pub mod audio;
#[cfg(feature = "build")]
mod compile;
mod dict;
mod format;
mod id;
mod stem;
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
pub use id::{PointId, UnknownPoint};
pub use stem::stem_before;
pub use types::{
    After, AnswerCheck, Example, GrammarEntry, GrammarSummary, Inflection, Jlpt, Misuse, Mood,
    Related, Rich, SecondHalf, Span, Variety,
};

/// The points the breakdown often reads wrong on text it has never seen:
/// right less than 70% of the time, and wrong at least twice, on first
/// contact with the held-out sets `data/grammar-fresh5..13.txt` and
/// `grammar-news5..13.txt` (before any rule was written from them). The
/// app shows them as uncertain rather than hiding them. Recompute from new
/// held-out sets; don't tune it on the sets the rules were written from.
pub const UNSURE: &[PointId] = &[
    PointId::SaParticle,
    PointId::KotoDaAdvice,
    PointId::Ippai,
    PointId::KotoWaNai,
    PointId::Soreni,
    PointId::Tate,
    PointId::ToWaIe,
    PointId::ToWaSurprise,
    PointId::Toosu,
    PointId::AtoQuantity,
    PointId::UeNi,
    PointId::TeWaTeWa,
    PointId::MonoReason,
    PointId::KotoNiEmotion,
    PointId::TokoroNi,
    PointId::Garu,
    PointId::Demo,
    PointId::KotoGaAruSometimes,
    PointId::TaTokoroDiscovery,
    PointId::Nasaru,
    PointId::ToConditional,
    PointId::DeWaNaku,
    PointId::Mou,
    PointId::DaiAge,
    PointId::Sugiru,
    PointId::ToDoujiNi,
    PointId::IjouNi,
    PointId::Aida,
    PointId::Kiru,
    PointId::YoriHouGa,
    PointId::Kakaru,
    PointId::Temo,
    PointId::KaSuru,
    PointId::TaAtoDe,
    PointId::Koro,
    PointId::Causative,
];

/// Whether the breakdown's reading of point `id` is often wrong ([`UNSURE`]).
pub fn unsure(id: PointId) -> bool {
    UNSURE.contains(&id)
}
