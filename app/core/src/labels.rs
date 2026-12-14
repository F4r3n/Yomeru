//! [`WordLabel`]s with a cache in front of the dictionary: in memory for the
//! session and, in the browser, in IndexedDB across visits. A label only
//! changes with the dictionary, so the stored copy is tagged with the one it
//! came from (see [`cache_key`]) and dropped once another is in use.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use jmdict_types::label::WordLabel;

use crate::platform::Platform;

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
        let stored = store::load(expected.as_deref()).await.unwrap_or_else(|e| {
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
            && let Err(e) = store::save(&key, &all).await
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
    match platform.dict.dict_id().await {
        Ok(Some(id)) => Some(format!("jmdict:{id}")),
        Ok(None) => Some(format!("app:{}", env!("CARGO_PKG_VERSION"))),
        Err(e) => {
            tracing::warn!("word labels: asking which dictionary is in use failed: {e}");
            None
        }
    }
}

/// The labels in IndexedDB, as one record: one read and one JSON parse
/// however large the deck. A database of its own, so the card store's
/// schema (shared with the extension's TypeScript) doesn't move.
#[cfg(target_arch = "wasm32")]
mod store {
    use idb::{Database, DatabaseEvent, Factory, ObjectStoreParams, Query, TransactionMode};
    use jmdict_types::label::WordLabel;
    use serde::{Deserialize, Serialize};
    use wasm_bindgen::JsValue;

    const DB_NAME: &str = "yomeru-cache";
    const DB_VERSION: u32 = 1;
    const STORE: &str = "labels";
    const KEY: &str = "word_labels";

    #[derive(Serialize, Deserialize)]
    struct Stored {
        /// The [`super::cache_key`] of the labels.
        v: String,
        /// The labels as JSON: far quicker to read than one JS object each.
        json: String,
    }

    async fn open() -> Result<Database, String> {
        let factory = Factory::new().map_err(|e| e.to_string())?;
        let mut req = factory
            .open(DB_NAME, Some(DB_VERSION))
            .map_err(|e| e.to_string())?;
        req.on_upgrade_needed(|event| {
            let db = match event.database() {
                Ok(db) => db,
                Err(e) => {
                    tracing::error!("label cache upgrade: event.database() failed: {e:?}");
                    return;
                }
            };
            if !db.store_names().iter().any(|n| n == STORE)
                && let Err(e) = db.create_object_store(STORE, ObjectStoreParams::new())
            {
                tracing::error!("label cache upgrade: create_object_store failed: {e:?}");
            }
        });
        req.await.map_err(|e| e.to_string())
    }

    /// The stored key and labels, unless made from another dictionary than
    /// `expected` (any, when it is `None`).
    pub(super) async fn load(
        expected: Option<&str>,
    ) -> Result<Option<(String, Vec<WordLabel>)>, String> {
        let db = open().await?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let v = tx
            .object_store(STORE)
            .map_err(|e| e.to_string())?
            .get(Query::Key(JsValue::from_str(KEY)))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        let Some(v) = v else { return Ok(None) };
        let stored: Stored = serde_wasm_bindgen::from_value(v).map_err(|e| e.to_string())?;
        if expected.is_some_and(|k| k != stored.v) {
            return Ok(None);
        }
        let labels = serde_json::from_str(&stored.json).map_err(|e| e.to_string())?;
        Ok(Some((stored.v, labels)))
    }

    pub(super) async fn save(key: &str, labels: &[WordLabel]) -> Result<(), String> {
        let stored = Stored {
            v: key.to_owned(),
            json: serde_json::to_string(labels).map_err(|e| e.to_string())?,
        };
        let val = serde_wasm_bindgen::to_value(&stored).map_err(|e| e.to_string())?;
        let db = open().await?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        tx.object_store(STORE)
            .map_err(|e| e.to_string())?
            .put(&val, Some(&JsValue::from_str(KEY)))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Natively the dictionary is local and quick, so the session cache is all.
#[cfg(not(target_arch = "wasm32"))]
mod store {
    use jmdict_types::label::WordLabel;

    pub(super) async fn load(_: Option<&str>) -> Result<Option<(String, Vec<WordLabel>)>, String> {
        Ok(None)
    }

    pub(super) async fn save(_: &str, _: &[WordLabel]) -> Result<(), String> {
        Ok(())
    }
}
