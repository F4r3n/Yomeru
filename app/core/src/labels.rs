//! [`WordLabel`]s, each asked of the dictionary once ([`crate::session_cache`]).

use std::collections::HashMap;
use std::sync::LazyLock;

use jmdict_types::label::WordLabel;

use crate::platform::Platform;
use crate::session_cache::Cache;

/// Sequences per dictionary request, well under the server's cap.
const CHUNK: usize = 5_000;

/// The dictionary is the server's, on the web, else the one bundled with this
/// build.
static CACHE: LazyLock<Cache<u32, WordLabel>> = LazyLock::new(|| {
    Cache::new("word_labels", |ids| {
        Some(ids.jmdict.map_or_else(
            || format!("app:{}", env!("CARGO_PKG_VERSION")),
            |id| format!("jmdict:{id}"),
        ))
    })
});

/// The labels of `sequences` by sequence; one the dictionary lacks is left
/// out. Only sequences never seen before reach the dictionary.
pub async fn word_labels(
    platform: &Platform,
    sequences: &[u32],
) -> Result<HashMap<u32, WordLabel>, String> {
    let unseen = CACHE.unseen(platform, sequences.iter().copied()).await;
    for chunk in unseen.chunks(CHUNK) {
        let found = platform.dict.word_labels(chunk).await?;
        CACHE.keep(chunk.iter().copied().zip(found));
    }
    if !unseen.is_empty() {
        CACHE.save().await;
    }
    Ok(sequences
        .iter()
        .filter_map(|&s| Some((s, CACHE.get(s)?)))
        .collect())
}
