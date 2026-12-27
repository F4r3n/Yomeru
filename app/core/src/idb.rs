//! IndexedDB wrapper for cards. Mirrors `extension/src/background/idb.ts` at
//! schema v10 (cards keyed on `kind` + `item`, a tombstones store, a review
//! outbox, and the delta-sync dirty set and cursor). v10 replaced the `u32`
//! `sequence` key; see [`open`] for what an upgrade keeps.

pub use crate::store_common::*;
use crate::sync::SyncCursor;
use crate::types::{CardDirection, CardItem, ReviewLog, SrsCard, card_id};
use idb::{
    Database, DatabaseEvent, Factory, IndexParams, KeyPath, ObjectStoreParams, Query,
    TransactionMode,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsValue;

const DB_NAME: &str = "yomeru-db";
// v7 re-runs the v6 sequence-keyed reset to self-heal any DB left half-migrated
// by an earlier build that created the store without the `sequence` index.
// v8 adds the review outbox. v9 adds the delta-sync dirty set and the meta
// store holding the sync cursor. v10 keys cards on `kind` + `item` instead of
// `sequence` (see the upgrade below). The extension opens the same database,
// so this and `DB_VERSION` in idb.ts must move together.
const DB_VERSION: u32 = 10;
const STORE: &str = "cards";
const TOMB_STORE: &str = "tombstones";
const REVIEW_STORE: &str = "review_outbox";
/// The server's per-card drill counts as of the last sync, `{card_id, count}`.
/// Written by whichever sync loop runs (Rust here, `sync.ts` in the
/// extension), so both builds read the counts the same way.
const DRILL_STORE: &str = "drill_counts";
/// Cards changed locally since the last successful sync, `{id, v}` where `v`
/// is the `updated_ms` the change was stamped with. Written in the same
/// transaction as the card, so a change can't land without being queued.
const DIRTY_STORE: &str = "dirty";
/// Out-of-line keyed values that must live and die with the card data.
const META_STORE: &str = "meta";
const CURSOR_KEY: &str = "sync_cursor";

async fn open() -> Result<Database, idb::Error> {
    let factory = Factory::new()?;
    let mut req = factory.open(DB_NAME, Some(DB_VERSION))?;
    req.on_upgrade_needed(|event| {
        // The callback is sync — we can't propagate Result. Log and bail on
        // any setup failure; subsequent transactions on a half-set-up store
        // will surface the failure to the caller as a normal idb error.
        let old_version = event.old_version().unwrap_or(0);
        let db = match event.database() {
            Ok(db) => db,
            Err(e) => {
                tracing::error!("idb upgrade: event.database() failed: {e:?}");
                return;
            }
        };
        // v6/v7 clean break: cards used to carry a `word` secondary index and
        // key on a surface string; they now key on JMdict `sequence`. Drop the
        // pre-v7 stores so they're recreated below on the sequence-keyed
        // schema. Mirrors extension/src/background/idb.ts. Scoped to
        // old_version < 7 so a later bump can't wipe good data. This MUST match
        // the TS side: whichever layer opens yomeru-db first runs the upgrade,
        // and the other then relies on the `sequence` index existing.
        //
        // v10 clean break: cards key on `kind` + `item` rather than a `u32`
        // `sequence`, and every card id changed. Nothing is converted here:
        // the card data and everything keyed by card id goes, along with the
        // sync cursor, so the next sync is a full one that pulls every card
        // back from the server, which converted its copy. Settings live in
        // localStorage and stay. Unsynced changes are lost, which is why the
        // rollout syncs every device first (docs/phase-4-grammar-cards.md).
        let wiped: &[&str] = if (1..7).contains(&old_version) {
            &[STORE, TOMB_STORE]
        } else if (7..10).contains(&old_version) {
            &[
                STORE,
                TOMB_STORE,
                REVIEW_STORE,
                DRILL_STORE,
                DIRTY_STORE,
                META_STORE,
            ]
        } else {
            &[]
        };
        for &name in wiped {
            if db.store_names().iter().any(|n| n == name)
                && let Err(e) = db.delete_object_store(name)
            {
                tracing::error!("idb upgrade: delete_object_store({name}) failed: {e:?}");
            }
        }
        if !db.store_names().iter().any(|n| n == STORE) {
            let mut params = ObjectStoreParams::new();
            params.key_path(Some(KeyPath::new_single("id")));
            let store = match db.create_object_store(STORE, params) {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("idb upgrade: create_object_store({STORE}) failed: {e:?}");
                    return;
                }
            };

            let mut idx = IndexParams::new();
            idx.unique(false);
            store
                .create_index("due_ms", KeyPath::new_single("due_ms"), Some(idx.clone()))
                .ok();
            store
                .create_index(
                    "added_ms",
                    KeyPath::new_single("added_ms"),
                    Some(idx.clone()),
                )
                .ok();
            store
                .create_index("status", KeyPath::new_single("status"), Some(idx.clone()))
                .ok();
            store
                .create_index("item", KeyPath::new_array(["kind", "item"]), Some(idx))
                .ok();
        }
        if !db.store_names().iter().any(|n| n == TOMB_STORE) {
            let mut params = ObjectStoreParams::new();
            params.key_path(Some(KeyPath::new_single("id")));
            if let Err(e) = db.create_object_store(TOMB_STORE, params) {
                tracing::error!("idb upgrade: create_object_store({TOMB_STORE}) failed: {e:?}");
            }
        }
        if !db.store_names().iter().any(|n| n == REVIEW_STORE) {
            let mut params = ObjectStoreParams::new();
            params.key_path(Some(KeyPath::new_array(["card_id", "reviewed_ms"])));
            if let Err(e) = db.create_object_store(REVIEW_STORE, params) {
                tracing::error!("idb upgrade: create_object_store({REVIEW_STORE}) failed: {e:?}");
            }
        }
        if !db.store_names().iter().any(|n| n == DRILL_STORE) {
            let mut params = ObjectStoreParams::new();
            params.key_path(Some(KeyPath::new_single("card_id")));
            if let Err(e) = db.create_object_store(DRILL_STORE, params) {
                tracing::error!("idb upgrade: create_object_store({DRILL_STORE}) failed: {e:?}");
            }
        }
        // → v9: delta sync. Additive; with no cursor stored yet, the first sync
        // after the upgrade is a full one, so the dirty set can start empty.
        if !db.store_names().iter().any(|n| n == DIRTY_STORE) {
            let mut params = ObjectStoreParams::new();
            params.key_path(Some(KeyPath::new_single("id")));
            if let Err(e) = db.create_object_store(DIRTY_STORE, params) {
                tracing::error!("idb upgrade: create_object_store({DIRTY_STORE}) failed: {e:?}");
            }
        }
        if !db.store_names().iter().any(|n| n == META_STORE)
            && let Err(e) = db.create_object_store(META_STORE, ObjectStoreParams::new())
        {
            tracing::error!("idb upgrade: create_object_store({META_STORE}) failed: {e:?}");
        }
    });
    req.await
}

/// Runs a store operation to its end even if the caller is dropped meanwhile:
/// leaving a page cancels its tasks.
///
/// Every operation here goes through it. `idb` frees a dropped request's
/// callback but leaves it on the request, so the browser calls a dead one;
/// that throws, and an exception in a request's callback aborts the
/// transaction. An answer rated just before leaving the page was lost so.
async fn whole<T: 'static>(
    op: impl Future<Output = Result<T, String>> + 'static,
) -> Result<T, String> {
    let out = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&out);
    let done = wasm_bindgen_futures::future_to_promise(async move {
        let result = op.await;
        *slot.borrow_mut() = Some(result);
        Ok(JsValue::UNDEFINED)
    });
    // Unlike a request's callbacks, a `JsFuture`'s outlive it.
    wasm_bindgen_futures::JsFuture::from(done)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let result = out.borrow_mut().take();
    result.unwrap_or_else(|| Err("the store operation gave no result".to_owned()))
}

fn to_value<S: Serialize>(card: &S) -> Result<JsValue, serde_wasm_bindgen::Error> {
    let ser = serde_wasm_bindgen::Serializer::json_compatible();
    serde::Serialize::serialize(card, &ser)
}

fn from_value<D: DeserializeOwned>(v: JsValue) -> Result<D, serde_wasm_bindgen::Error> {
    serde_wasm_bindgen::from_value(v)
}

/// Writes `cards`, optionally stamping each with a fresh `updated_ms`.
///
/// `stamp` is the whole reason the card writes funnel through here: every local
/// mutation has to advance the sync merge key, and doing it at the single write
/// point means review, promotion, reset, priority and import all get it without
/// remembering to. Sync writes pass `false` — re-stamping cards the server just
/// sent would make them look locally-modified and ping-pong between devices.
/// A stamped write is also queued in the dirty set for the next delta sync,
/// in the same transaction.
pub(crate) async fn put_all(cards: &[SrsCard], stamp: bool) -> Result<(), String> {
    let cards = cards.to_vec();
    whole(async move {
        let cards = cards.as_slice();
        if cards.is_empty() {
            return Ok(());
        }
        let now = crate::rt::now_ms();
        let db = open().await.map_err(|e| e.to_string())?;
        let stores: &[&str] = if stamp {
            &[STORE, DIRTY_STORE]
        } else {
            &[STORE]
        };
        let tx = db
            .transaction(stores, TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let dirty = if stamp {
            Some(tx.object_store(DIRTY_STORE).map_err(|e| e.to_string())?)
        } else {
            None
        };
        for c in cards {
            let val = if stamp {
                let mut c = c.clone();
                c.updated_ms = now;
                to_value(&c).map_err(|e| e.to_string())?
            } else {
                to_value(c).map_err(|e| e.to_string())?
            };
            store
                .put(&val, None)
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
            if let Some(dirty) = &dirty {
                let entry = DirtyEntry {
                    id: c.id.clone(),
                    v: now,
                };
                dirty
                    .put(&to_value(&entry).map_err(|e| e.to_string())?, None)
                    .map_err(|e| e.to_string())?
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// Writes cards as the server sent them, without stamping: the ones this
/// build can't read (a kind or direction it doesn't know). They wait in the
/// store, skipped by every typed read, until an update knows their kind.
pub(crate) async fn put_raw_cards(cards: &[serde_json::Value]) -> Result<(), String> {
    let cards = cards.to_vec();
    whole(async move {
        let cards = cards.as_slice();
        if cards.is_empty() {
            return Ok(());
        }
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        for c in cards {
            store
                .put(&to_value(c).map_err(|e| e.to_string())?, None)
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// The `item` index's key for `item`: `[kind, item]`.
fn item_key(item: CardItem) -> JsValue {
    js_sys::Array::of2(
        &JsValue::from_str(item.kind().as_str()),
        &JsValue::from_str(&item.key()),
    )
    .into()
}

pub async fn get_card(item: CardItem, direction: CardDirection) -> Result<Option<SrsCard>, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let key = JsValue::from_str(&card_id(item, direction));
        let v = store
            .get(Query::Key(key))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(v.and_then(|val| from_value(val).ok()))
    })
    .await
}

/// Every card of `item`: a word's two directions, a kanji's or a grammar
/// point's one.
pub async fn get_cards_of(item: CardItem) -> Result<Vec<SrsCard>, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let index = store.index("item").map_err(|e| e.to_string())?;
        let key = item_key(item);
        let arr = index
            .get_all(Some(Query::Key(key)), None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(arr.into_iter().filter_map(|v| from_value(v).ok()).collect())
    })
    .await
}

/// The cards of each of `items`, in the same order, read in one transaction.
pub async fn get_cards_of_each(items: &[CardItem]) -> Result<Vec<Vec<SrsCard>>, String> {
    let items = items.to_vec();
    whole(async move {
        let items = items.as_slice();
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let index = store.index("item").map_err(|e| e.to_string())?;
        // Every request is made before the first is awaited: a transaction left
        // with none pending closes. `into_future` is what listens for a request's
        // end: left to its `.await`, one that ended earlier would hang.
        let requests = items
            .iter()
            .map(|&item| {
                index
                    .get_all(Some(Query::Key(item_key(item))), None)
                    .map(IntoFuture::into_future)
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(items.len());
        for request in requests {
            let cards = request.await.map_err(|e| e.to_string())?;
            out.push(
                cards
                    .into_iter()
                    .filter_map(|v| from_value(v).ok())
                    .collect(),
            );
        }
        Ok(out)
    })
    .await
}

pub async fn has_card(item: CardItem) -> Result<bool, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let index = store.index("item").map_err(|e| e.to_string())?;
        let key = item_key(item);
        let has_key = index
            .get_key(Query::Key(key))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;

        Ok(has_key.is_some())
    })
    .await
}

pub async fn get_all_cards() -> Result<Vec<SrsCard>, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let arr = store
            .get_all(None, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(arr
            .into_iter()
            .filter_map(|v| from_value::<SrsCard>(v).ok())
            // Cards stored before `updated_ms` existed deserialize with 0. Resolve
            // that here so callers — the sync upload above all — always hand out a
            // real merge version rather than one that loses every comparison.
            .map(|mut c| {
                c.updated_ms = c.version_ms();
                c
            })
            .collect())
    })
    .await
}

/// Atomically deletes the given card ids and writes tombstones for each, in
/// a single transaction across both stores so a crash mid-delete can't lose
/// the tombstone (which would cause the next sync to resurrect the card).
pub(crate) async fn delete_ids_with_tombstones(ids: &[String]) -> Result<(), String> {
    let ids = ids.to_vec();
    whole(async move {
        let ids = ids.as_slice();
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE, TOMB_STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let cards = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let tombs = tx.object_store(TOMB_STORE).map_err(|e| e.to_string())?;
        let now = crate::rt::now_ms();
        for id in ids {
            let tomb_val = to_value(&Tombstone {
                deleted_at: now,
                id: id.to_string(),
            })
            .map_err(|e| e.to_string())?;
            tombs
                .put(&tomb_val, None)
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;

            cards
                .delete(Query::Key(JsValue::from_str(id)))
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

pub async fn get_all_tombstones() -> Result<Vec<Tombstone>, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[TOMB_STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(TOMB_STORE).map_err(|e| e.to_string())?;
        let arr = store
            .get_all(None, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(arr
            .into_iter()
            .filter_map(|v| from_value::<Tombstone>(v).ok())
            .filter(|t| !t.id.is_empty())
            .collect())
    })
    .await
}

pub async fn clear_tombstones(ids: &[String]) -> Result<(), String> {
    let ids = ids.to_vec();
    whole(async move {
        let ids = ids.as_slice();
        if ids.is_empty() {
            return Ok(());
        }
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[TOMB_STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(TOMB_STORE).map_err(|e| e.to_string())?;
        for id in ids {
            store
                .delete(Query::Key(JsValue::from_str(id)))
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// Applies tombstones that came from the server. Deletes the matching card
/// rows without writing local tombstones — the server is already
/// authoritative for these ids. Use for remote-driven deletes; user-driven
/// deletes go through [`delete_card`] / [`delete_card_by_id`].
pub async fn apply_remote_deletions(ids: &[String]) -> Result<(), String> {
    let ids = ids.to_vec();
    whole(async move {
        let ids = ids.as_slice();
        if ids.is_empty() {
            return Ok(());
        }
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        for id in ids {
            store
                .delete(Query::Key(JsValue::from_str(id)))
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// Saves a reviewed card and queues its answer for the next sync, in one
/// transaction: the log can't record a review that didn't apply, nor miss one
/// that did. Stamps `updated_ms` like [`put_card`].
pub async fn put_card_logged(card: &SrsCard, row: &ReviewLog) -> Result<(), String> {
    let card = card.clone();
    let row = row.clone();
    whole(async move {
        let card = &card;
        let row = &row;
        let mut card = card.clone();
        card.updated_ms = crate::rt::now_ms();
        let card_val = to_value(&card).map_err(|e| e.to_string())?;
        let dirty_val = to_value(&DirtyEntry {
            id: card.id.clone(),
            v: card.updated_ms,
        })
        .map_err(|e| e.to_string())?;
        let row_val = to_value(row).map_err(|e| e.to_string())?;
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(
                &[STORE, DIRTY_STORE, REVIEW_STORE],
                TransactionMode::ReadWrite,
            )
            .map_err(|e| e.to_string())?;
        let cards = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let dirty = tx.object_store(DIRTY_STORE).map_err(|e| e.to_string())?;
        let reviews = tx.object_store(REVIEW_STORE).map_err(|e| e.to_string())?;
        let put_card = cards.put(&card_val, None).map_err(|e| e.to_string())?;
        let put_dirty = dirty.put(&dirty_val, None).map_err(|e| e.to_string())?;
        let put_row = reviews.put(&row_val, None).map_err(|e| e.to_string())?;
        put_card.await.map_err(|e| e.to_string())?;
        put_dirty.await.map_err(|e| e.to_string())?;
        put_row.await.map_err(|e| e.to_string())?;
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// Undoes an answer in one transaction: restores `prev` (the card as it was
/// before, `None` for a drill), drops `undone` from the outbox and queues
/// `undo` so the server drops it too if it was already uploaded.
pub async fn undo_answer(
    prev: Option<&SrsCard>,
    undone: &ReviewLog,
    undo: &ReviewLog,
) -> Result<(), String> {
    let prev = prev.cloned();
    let undone = undone.clone();
    let undo = undo.clone();
    whole(async move {
        let prev = prev.as_ref();
        let undone = &undone;
        let undo = &undo;
        let undo_val = to_value(undo).map_err(|e| e.to_string())?;
        let card_vals = match prev {
            Some(c) => {
                let mut card = c.clone();
                card.updated_ms = crate::rt::now_ms();
                let dirty = DirtyEntry {
                    id: card.id.clone(),
                    v: card.updated_ms,
                };
                Some((
                    to_value(&card).map_err(|e| e.to_string())?,
                    to_value(&dirty).map_err(|e| e.to_string())?,
                ))
            }
            None => None,
        };
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(
                &[STORE, DIRTY_STORE, REVIEW_STORE],
                TransactionMode::ReadWrite,
            )
            .map_err(|e| e.to_string())?;
        if let Some((card_val, dirty_val)) = card_vals {
            tx.object_store(STORE)
                .map_err(|e| e.to_string())?
                .put(&card_val, None)
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
            tx.object_store(DIRTY_STORE)
                .map_err(|e| e.to_string())?
                .put(&dirty_val, None)
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        let reviews = tx.object_store(REVIEW_STORE).map_err(|e| e.to_string())?;
        let key = js_sys::Array::of2(
            &JsValue::from_str(&undone.card_id),
            &JsValue::from_f64(undone.reviewed_ms),
        );
        reviews
            .delete(Query::Key(key.into()))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        reviews
            .put(&undo_val, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// Queues one answer for the next sync.
pub async fn add_review(row: &ReviewLog) -> Result<(), String> {
    let row = row.clone();
    whole(async move {
        let row = &row;
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[REVIEW_STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(REVIEW_STORE).map_err(|e| e.to_string())?;
        store
            .put(&to_value(row).map_err(|e| e.to_string())?, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// Every answer not yet acknowledged by the server.
pub async fn get_outbox() -> Result<Vec<ReviewLog>, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[REVIEW_STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(REVIEW_STORE).map_err(|e| e.to_string())?;
        let arr = store
            .get_all(None, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(arr
            .into_iter()
            .filter_map(|v| from_value::<ReviewLog>(v).ok())
            .collect())
    })
    .await
}

#[derive(Serialize, Deserialize)]
struct DrillCount {
    card_id: String,
    count: u32,
}

/// What drill rotation needs: the server's per-card drill counts from the last
/// sync, and the rows still waiting to be uploaded. Read in one transaction so
/// a sync settling in between can't make a row look both counted and pending.
pub async fn get_drill_state()
-> Result<(std::collections::HashMap<String, u32>, Vec<ReviewLog>), String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[DRILL_STORE, REVIEW_STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let counts = tx
            .object_store(DRILL_STORE)
            .map_err(|e| e.to_string())?
            .get_all(None, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        let outbox = tx
            .object_store(REVIEW_STORE)
            .map_err(|e| e.to_string())?
            .get_all(None, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        let counts = counts
            .into_iter()
            .filter_map(|v| from_value::<DrillCount>(v).ok())
            .map(|d| (d.card_id, d.count))
            .collect();
        let outbox = outbox
            .into_iter()
            .filter_map(|v| from_value::<ReviewLog>(v).ok())
            .collect();
        Ok((counts, outbox))
    })
    .await
}

/// Settles an upload the server acknowledged: stores the server's drill counts
/// (which already include the sent rows) and drops exactly the rows that were
/// sent. Rows logged while the request was in flight have other keys and stay
/// queued. One transaction, so the counts and the outbox never disagree about
/// whether a row was counted. Mirrors `settleOutbox` in
/// `extension/src/background/idb.ts`.
///
/// `replace`: the counts are the user's complete set (a full sync), so the
/// cache is cleared first. Otherwise they cover only the cards whose count
/// changed (a delta) and are merged over the cache.
pub async fn settle_outbox(
    sent: &[ReviewLog],
    counts: &std::collections::HashMap<String, u32>,
    replace: bool,
) -> Result<(), String> {
    let sent = sent.to_vec();
    let counts = counts.clone();
    whole(async move {
        let sent = sent.as_slice();
        let counts = &counts;
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[REVIEW_STORE, DRILL_STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let outbox = tx.object_store(REVIEW_STORE).map_err(|e| e.to_string())?;
        for r in sent {
            let key = js_sys::Array::of2(
                &JsValue::from_str(&r.card_id),
                &JsValue::from_f64(r.reviewed_ms),
            );
            outbox
                .delete(Query::Key(key.into()))
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        let store = tx.object_store(DRILL_STORE).map_err(|e| e.to_string())?;
        if replace {
            store
                .clear()
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        for (card_id, count) in counts {
            let row = DrillCount {
                card_id: card_id.clone(),
                count: *count,
            };
            store
                .put(&to_value(&row).map_err(|e| e.to_string())?, None)
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

// ── Delta sync state ─────────────────────────────────────────────────

/// The dirty set as it stands, to upload and later hand to [`clear_dirty`].
pub async fn get_dirty() -> Result<Vec<DirtyEntry>, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[DIRTY_STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let arr = tx
            .object_store(DIRTY_STORE)
            .map_err(|e| e.to_string())?
            .get_all(None, None)
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(arr
            .into_iter()
            .filter_map(|v| from_value::<DirtyEntry>(v).ok())
            .collect())
    })
    .await
}

/// The cards behind a dirty snapshot. Ids deleted since are skipped.
pub async fn get_cards_by_ids(ids: &[String]) -> Result<Vec<SrsCard>, String> {
    let ids = ids.to_vec();
    whole(async move {
        let ids = ids.as_slice();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(STORE).map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let v = store
                .get(Query::Key(JsValue::from_str(id)))
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?;
            if let Some(c) = v.and_then(|v| from_value::<SrsCard>(v).ok()) {
                out.push(c);
            }
        }
        Ok(out)
    })
    .await
}

/// Drops the entries of an uploaded snapshot, except any re-stamped since it
/// was taken: that card changed while the sync was in flight, and its new
/// state still has to go up.
pub async fn clear_dirty(snapshot: &[DirtyEntry]) -> Result<(), String> {
    let snapshot = snapshot.to_vec();
    whole(async move {
        let snapshot = snapshot.as_slice();
        if snapshot.is_empty() {
            return Ok(());
        }
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[DIRTY_STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(DIRTY_STORE).map_err(|e| e.to_string())?;
        for e in snapshot {
            let key = JsValue::from_str(&e.id);
            let cur = store
                .get(Query::Key(key.clone()))
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())?
                .and_then(|v| from_value::<DirtyEntry>(v).ok());
            if cur.is_some_and(|c| c.v == e.v) {
                store
                    .delete(Query::Key(key))
                    .map_err(|e| e.to_string())?
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}

/// Where this device's view of the server ends. Kept in IndexedDB beside the
/// cards on purpose: if the database is wiped, the cursor goes with it and the
/// next sync is a full one. A cursor that outlived its data would ask for a
/// delta and never get the lost cards back.
pub async fn get_sync_cursor() -> Result<Option<SyncCursor>, String> {
    whole(async move {
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[META_STORE], TransactionMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        let v = tx
            .object_store(META_STORE)
            .map_err(|e| e.to_string())?
            .get(Query::Key(JsValue::from_str(CURSOR_KEY)))
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(v.and_then(|v| from_value::<SyncCursor>(v).ok()))
    })
    .await
}

/// Stores the cursor, or forgets it with `None` so the next sync is full.
pub async fn set_sync_cursor(cursor: Option<&SyncCursor>) -> Result<(), String> {
    let cursor = cursor.cloned();
    whole(async move {
        let cursor = cursor.as_ref();
        let db = open().await.map_err(|e| e.to_string())?;
        let tx = db
            .transaction(&[META_STORE], TransactionMode::ReadWrite)
            .map_err(|e| e.to_string())?;
        let store = tx.object_store(META_STORE).map_err(|e| e.to_string())?;
        let key = JsValue::from_str(CURSOR_KEY);
        match cursor {
            Some(c) => {
                store
                    .put(&to_value(c).map_err(|e| e.to_string())?, Some(&key))
                    .map_err(|e| e.to_string())?
                    .await
                    .map_err(|e| e.to_string())?;
            }
            None => {
                store
                    .delete(Query::Key(key))
                    .map_err(|e| e.to_string())?
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit()
            .map_err(|e| e.to_string())?
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}
