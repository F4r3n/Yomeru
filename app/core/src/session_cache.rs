//! What the in-memory caches over the dictionary share
//! ([`crate::labels`], [`crate::kanji_cache`]): which dictionaries answer,
//! asked once a session, and in the browser a copy kept across visits, tagged
//! with the dictionary it came from.

use std::sync::{Mutex, PoisonError};

use yomeru_api::DictVersionResponse;

use crate::platform::Platform;

pub(crate) use store::{load, save};

static IDS: Mutex<Option<DictVersionResponse>> = Mutex::new(None);

/// The ids of the dictionaries in use, from one request a session. A request
/// that fails is made again.
pub(crate) async fn dict_ids(platform: &Platform) -> Result<DictVersionResponse, String> {
    let known = IDS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(ids) = known {
        return Ok(ids);
    }
    let ids = platform.dict.dict_ids().await?;
    *IDS.lock().unwrap_or_else(PoisonError::into_inner) = Some(ids.clone());
    Ok(ids)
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

    const DB_NAME: &str = "yomeru-cache";
    const DB_VERSION: u32 = 1;
    /// Named for the labels, the first kept here; it holds every record.
    const STORE: &str = "labels";

    #[derive(Serialize, Deserialize)]
    struct Stored {
        /// The key of the dictionary the data came from.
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

    /// The key and data of `record`, unless made from another dictionary
    /// than `expected` (any, when it is `None`).
    pub(crate) async fn load<T: DeserializeOwned>(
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

    pub(crate) async fn save<T: Serialize>(
        record: &str,
        key: &str,
        data: &T,
    ) -> Result<(), String> {
        let stored = Stored {
            v: key.to_owned(),
            json: serde_json::to_string(data).map_err(|e| e.to_string())?,
        };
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

/// Natively the dictionary is local and quick, so the session cache is all.
#[cfg(not(target_arch = "wasm32"))]
mod store {
    pub(crate) async fn load<T>(_: &str, _: Option<&str>) -> Result<Option<(String, T)>, String> {
        Ok(None)
    }

    pub(crate) async fn save<T>(_: &str, _: &str, _: &T) -> Result<(), String> {
        Ok(())
    }
}
