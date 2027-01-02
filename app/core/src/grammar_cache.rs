//! Grammar points and the lists of a level's, each asked of the dictionary
//! once ([`crate::session_cache`]): review, training and the lists of cards
//! ask for the same ones at each visit, the Grammar page for every level.

use std::sync::LazyLock;

use grammar_core::{GrammarEntry, GrammarSummary, Jlpt};

use crate::platform::Platform;
use crate::session_cache::Cache;

/// Without the server's id (the points ship with the app, or an older
/// server), nothing is stored.
static CACHE: LazyLock<Cache<u32, GrammarEntry>> =
    LazyLock::new(|| Cache::new("grammar", |ids| ids.grammar));

/// Tagged like [`CACHE`].
static LEVELS: LazyLock<Cache<Jlpt, Vec<GrammarSummary>>> =
    LazyLock::new(|| Cache::new("grammar_levels", |ids| ids.grammar));

/// The points of `level` in study order, like
/// [`crate::platform::DictClient::grammar_level`].
pub async fn grammar_level(
    platform: &Platform,
    level: Jlpt,
) -> Result<Vec<GrammarSummary>, String> {
    if !LEVELS
        .unseen(platform, std::iter::once(level))
        .await
        .is_empty()
    {
        let points = platform.dict.grammar_level(level).await?;
        LEVELS.keep([(level, Some(points))]);
        LEVELS.save().await;
    }
    Ok(LEVELS.get(level).unwrap_or_default())
}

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
