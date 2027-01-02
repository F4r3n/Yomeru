//! [`WordLabel`]s with a cache in front of the dictionary: in memory for the
//! session and, in the browser, in IndexedDB across visits. A label only
//! changes with the dictionary, so the stored copy is tagged with the one it
//! came from (see [`cache_key`]) and dropped once another is in use.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use jmdict_types::label::WordLabel;

use crate::platform::Platform;
use crate::session_cache;

/// The labels' record in [`session_cache`].
const RECORD: &str = "word_labels";

/// Sequences per dictionary request, well under the server's cap.
const CHUNK: usize = 5_000;

#[derive(Default)]
struct Memory {
    /// Whether the stored copy has been read in.
    loaded: bool,
    /// The [`cache_key`] the labels belong to; `None` while it is unknown,
    /// and then nothing is stored.
    key: Option<String>,
    /// `None` for a sequence the dictionary doesn't have.
    labels: HashMap<u32, Option<WordLabel>>,
}

static MEMORY: LazyLock<Mutex<Memory>> = LazyLock::new(Mutex::default);

/// Never held across an `.await`; a poisoned map is still a valid cache.
fn memory() -> MutexGuard<'static, Memory> {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The labels of `sequences` by sequence; one the dictionary lacks is left
/// out. Only sequences never seen before reach the dictionary.
pub async fn word_labels(
    platform: &Platform,
    sequences: &[u32],
) -> Result<HashMap<u32, WordLabel>, String> {
    if !memory().loaded {
        let expected = cache_key(platform).await;
        let stored = session_cache::load::<Vec<WordLabel>>(RECORD, expected.as_deref())
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("word labels: reading the stored copy failed: {e}");
                None
            });
        let mut m = memory();
        m.key = expected;
        if let Some((key, labels)) = stored {
            m.key = Some(key);
            for l in labels {
                m.labels.entry(l.sequence).or_insert(Some(l));
            }
        }
        m.loaded = true;
    }

    let missing: Vec<u32> = {
        let m = memory();
        let mut seen = HashSet::new();
        sequences
            .iter()
            .copied()
            .filter(|s| !m.labels.contains_key(s) && seen.insert(*s))
            .collect()
    };
    let mut found_any = false;
    for chunk in missing.chunks(CHUNK) {
        let found = platform.dict.word_labels(chunk).await?;
        found_any |= found.iter().any(Option::is_some);
        let mut m = memory();
        for (s, l) in chunk.iter().zip(found) {
            m.labels.insert(*s, l);
        }
    }
    if found_any {
        let snapshot = {
            let m = memory();
            let all = || m.labels.values().flatten().cloned().collect::<Vec<_>>();
            m.key.clone().map(|key| (key, all()))
        };
        if let Some((key, all)) = snapshot
            && let Err(e) = session_cache::save(RECORD, &key, &all).await
        {
            tracing::warn!("word labels: storing them failed: {e}");
        }
    }

    let m = memory();
    Ok(sequences
        .iter()
        .filter_map(|s| Some((*s, m.labels.get(s)?.clone()?)))
        .collect())
}

/// Which dictionary labels come from now: the server's, on the web, else
/// the one bundled with this build. `None` when the server can't say, so
/// whatever is stored is used as is (offline, say).
async fn cache_key(platform: &Platform) -> Option<String> {
    match session_cache::dict_ids(platform).await {
        Ok(ids) => Some(ids.jmdict.map_or_else(
            || format!("app:{}", env!("CARGO_PKG_VERSION")),
            |id| format!("jmdict:{id}"),
        )),
        Err(e) => {
            tracing::warn!("word labels: asking which dictionary is in use failed: {e}");
            None
        }
    }
}
