//! The studied words from the UI's side: [`yomeru_core::studied`] with the
//! platform taken from Dioxus context.

use dioxus::prelude::consume_context;

pub use yomeru_core::studied::*;

use crate::platform::Platform;
use crate::types::SrsCard;

/// See [`yomeru_core::studied::studied_words`].
pub async fn studied_words(cards: &[SrsCard]) -> Result<Vec<StudiedWord>, String> {
    yomeru_core::studied::studied_words(&consume_context::<Platform>(), cards).await
}
