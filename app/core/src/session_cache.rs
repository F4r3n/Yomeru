//! A cache in front of the dictionary, in memory for the session and, in the
//! browser, in IndexedDB across visits ([`crate::labels`],
//! [`crate::kanji_cache`], [`crate::grammar_cache`]). What it holds only
//! changes with the dictionary, so the stored copy is tagged with the one it
//! came from and dropped once another is in use.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use yomeru_api::DictVersionResponse;

use crate::platform::Platform;

static IDS: Mutex<Option<DictVersionResponse>> = Mutex::new(None);

/// The ids of the dictionaries in use, from one request a session. A request
/// that fails is made again.
async fn dict_ids(platform: &Platform) -> Result<DictVersionResponse, String> {
    let known = IDS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(ids) = known {
        return Ok(ids);
    }
    let ids = platform.dict.dict_ids().await?;
    *IDS.lock().unwrap_or_else(PoisonError::into_inner) = Some(ids.clone());
    Ok(ids)
}

/// What the dictionary answered for each key: `None` when it has nothing
/// for it.
type Answers<K, V> = HashMap<K, Option<V>>;

pub(crate) struct Cache<K, V> {
    /// Its record in the browser's storage, and its name in the log.
    record: &'static str,
    /// What tags the stored copy, from the ids of the dictionaries in use;
    /// `None` stores nothing.
    tag: fn(DictVersionResponse) -> Option<String>,
    memory: Mutex<Memory<K, V>>,
}

struct Memory<K, V> {
    /// Whether the stored copy has been read in.
    loaded: bool,
    /// The tag of the dictionary the answers come from; `None` while it is
    /// unknown, and then nothing is stored.
    tag: Option<String>,
    answers: Answers<K, V>,
}

impl<K, V> Cache<K, V>
where
    K: Copy + Eq + Hash + Serialize + DeserializeOwned,
    V: Clone + Serialize + DeserializeOwned,
{
    pub(crate) fn new(
        record: &'static str,
        tag: fn(DictVersionResponse) -> Option<String>,
    ) -> Self {
        Self {
            record,
            tag,
            memory: Mutex::new(Memory {
                loaded: false,
                tag: None,
                answers: HashMap::new(),
            }),
        }
    }

    /// Never held across an `.await`; a poisoned map is still a valid cache.
    fn memory(&self) -> MutexGuard<'_, Memory<K, V>> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The `keys` without an answer yet, each once: those to ask the
    /// dictionary. The first call reads the stored copy in.
    pub(crate) async fn unseen(
        &self,
        platform: &Platform,
        keys: impl Iterator<Item = K>,
    ) -> Vec<K> {
        if !self.memory().loaded {
            self.load(platform).await;
        }
        let m = self.memory();
        let mut asked = HashSet::new();
        keys.filter(|k| !m.answers.contains_key(k) && asked.insert(*k))
            .collect()
    }

    async fn load(&self, platform: &Platform) {
        let name = self.record;
        let expected = match dict_ids(platform).await {
            Ok(ids) => match (self.tag)(ids) {
                Some(tag) => Some(tag),
                None => return self.absorb(None, None),
            },
            // Offline, say: whatever is stored is used as is.
            Err(e) => {
                tracing::warn!("{name} cache: asking which dictionary is in use failed: {e}");
                None
            }
        };
        let stored = store::load(name, expected.as_deref())
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("{name} cache: reading the stored copy failed: {e}");
                None
            });
        self.absorb(expected, stored);
    }

    /// Takes in the `stored` copy and its tag, if there is one; `expected` is
    /// the tag of the dictionary in use, `None` when the server can't say.
    fn absorb(&self, expected: Option<String>, stored: Option<(String, Answers<K, V>)>) {
        let mut m = self.memory();
        m.tag = expected;
        if let Some((tag, answers)) = stored {
            m.tag = Some(tag);
            for (k, v) in answers {
                m.answers.entry(k).or_insert(v);
            }
        }
        m.loaded = true;
    }

    /// Keeps `answers` of the dictionary.
    pub(crate) fn keep(&self, answers: impl IntoIterator<Item = (K, Option<V>)>) {
        self.memory().answers.extend(answers);
    }

    /// Stores the answers kept so far for the next visit.
    pub(crate) async fn save(&self) {
        if !store::STORES {
            return;
        }
        let record = {
            let m = self.memory();
            let Some(tag) = m.tag.clone() else { return };
            serde_json::to_string(&m.answers).map(|json| (tag, json))
        };
        let saved = match record {
            Ok((tag, json)) => store::save(self.record, tag, json).await,
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = saved {
            tracing::warn!("{} cache: storing it failed: {e}", self.record);
        }
    }

    /// What is known of `key`; `None` too when nothing is.
    pub(crate) fn get(&self, key: K) -> Option<V> {
        self.memory().answers.get(&key)?.clone()
    }
}

/// Each cache in IndexedDB, as one record: one read and one JSON parse
/// however large the deck. A database of its own, so the card store's
/// schema (shared with the extension's TypeScript) doesn't move.
#[cfg(target_arch = "wasm32")]
mod store {
    use idb::{Database, DatabaseEvent, Factory, ObjectStoreParams, Query, TransactionMode};
    use serde::de::DeserializeOwned;
    use serde::{Deserialize, Serialize};
    use wasm_bindgen::JsValue;

    pub(super) const STORES: bool = true;

    const DB_NAME: &str = "yomeru-cache";
    const DB_VERSION: u32 = 1;
    /// Named for the labels, the first kept here; it holds every record.
    const STORE: &str = "labels";

    #[derive(Serialize, Deserialize)]
    struct Stored {
        /// The tag of the dictionary the data came from.
        v: String,
        /// The data as JSON: far quicker to read than one JS object each.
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
                    tracing::error!("dictionary cache upgrade: event.database() failed: {e:?}");
                    return;
                }
            };
            if !db.store_names().iter().any(|n| n == STORE)
                && let Err(e) = db.create_object_store(STORE, ObjectStoreParams::new())
            {
                tracing::error!("dictionary cache upgrade: create_object_store failed: {e:?}");
            }
        });
        req.await.map_err(|e| e.to_string())
    }

    /// The tag and data of `record`, unless made from another dictionary
    /// than `expected` (any, when it is `None`).
    pub(super) async fn load<T: DeserializeOwned>(
        record: &str,
        expected: Option<&str>,
    ) -> Result<Option<(String, T)>, String> {
        let db = open().await?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let v = tx
            .object_store(STORE)
            .map_err(|e| e.to_string())?
            .get(Query::Key(JsValue::from_str(record)))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        let Some(v) = v else { return Ok(None) };
        let stored: Stored = serde_wasm_bindgen::from_value(v).map_err(|e| e.to_string())?;
        if expected.is_some_and(|k| k != stored.v) {
            return Ok(None);
        }
        let data = serde_json::from_str(&stored.json).map_err(|e| e.to_string())?;
        Ok(Some((stored.v, data)))
    }

    pub(super) async fn save(record: &str, tag: String, json: String) -> Result<(), String> {
        let stored = Stored { v: tag, json };
        let val = serde_wasm_bindgen::to_value(&stored).map_err(|e| e.to_string())?;
        let db = open().await?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        tx.object_store(STORE)
            .map_err(|e| e.to_string())?
            .put(&val, Some(&JsValue::from_str(record)))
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

/// Natively the dictionary is local and quick, so the session's memory is all.
#[cfg(not(target_arch = "wasm32"))]
mod store {
    pub(super) const STORES: bool = false;

    pub(super) async fn load<T>(_: &str, _: Option<&str>) -> Result<Option<(String, T)>, String> {
        Ok(None)
    }

    pub(super) async fn save(_: &str, _: String, _: String) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_stored_copy_is_read_back() {
        let cache = || Cache::<char, String>::new("test", |ids| ids.kanji);
        let first = cache();
        first.keep([('食', Some("eat".to_owned())), ('べ', None)]);
        let json = serde_json::to_string(&first.memory().answers).unwrap();

        let c = cache();
        // Answered while the copy was read: the newer one stays.
        c.keep([('食', Some("food".to_owned()))]);
        c.absorb(
            None,
            Some(("id".into(), serde_json::from_str(&json).unwrap())),
        );
        assert_eq!(c.get('食').as_deref(), Some("food"));
        assert!(c.memory().answers.contains_key(&'べ'));
        // Offline: what is added goes with the copy it was read from.
        assert_eq!(c.memory().tag.as_deref(), Some("id"));
    }

    #[test]
    fn every_kind_of_key_can_be_stored() {
        use grammar_core::Jlpt;
        fn back<K: Copy + Eq + Hash + Serialize + DeserializeOwned>(k: K) -> bool {
            let json = serde_json::to_string(&Answers::from([(k, Some(1))])).unwrap();
            serde_json::from_str::<Answers<K, i32>>(&json).unwrap() == [(k, Some(1))].into()
        }
        assert!(back('食') && back(1_467_640_u32) && back(Jlpt::N5));
    }

    #[test]
    fn nothing_is_stored_without_a_tag() {
        let c = Cache::<u32, String>::new("test", |ids| ids.kanji);
        c.absorb(None, None);
        assert!(c.memory().loaded);
        assert_eq!(c.memory().tag, None);
    }
}
