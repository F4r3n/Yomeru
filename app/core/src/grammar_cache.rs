//! Grammar points, each asked of the dictionary once
//! ([`crate::session_cache`]): review, training and the lists of cards ask
//! for the same ones at each visit.

use std::sync::LazyLock;

use grammar_core::GrammarEntry;

use crate::platform::Platform;
use crate::session_cache::Cache;

/// Without the server's id (the points ship with the app, or an older
/// server), nothing is stored.
static CACHE: LazyLock<Cache<u32, GrammarEntry>> =
    LazyLock::new(|| Cache::new("grammar", |ids| ids.grammar));

/// The points `sequences`, aligned with them, like
/// [`crate::platform::DictClient::grammar_by_seq`]. Only those never seen
/// reach the dictionary; a request that fails keeps nothing.
pub async fn grammar_by_seq(
    platform: &Platform,
    sequences: &[u32],
) -> Result<Vec<Option<GrammarEntry>>, String> {
    let unseen = CACHE.unseen(platform, sequences.iter().copied()).await;
    if !unseen.is_empty() {
        let found = platform.dict.grammar_by_seq(&unseen).await?;
        CACHE.keep(unseen.into_iter().zip(found));
        CACHE.save().await;
    }
    Ok(sequences.iter().map(|&s| CACHE.get(s)).collect())
}
