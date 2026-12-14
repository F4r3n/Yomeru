//! [`LocalSettings`]: settings in [`rt`]'s key-value store, synced with
//! the server by a debounced background task, and the OTP sign-in.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::{SettingsStore, join_url};
use crate::rt;
use crate::settings::{SETTINGS_KEY, SrsSettings, default_server_url};
use crate::sync::{SettingsPayload, SyncBody, SyncResponse};
use crate::types::SrsCard;
use async_trait::async_trait;
use tracing::warn;

/// Settings backed by [`rt::kv_get`] / [`rt::kv_set`], sync scheduling by an
/// in-process debounce task.
pub(super) struct LocalSettings {
    state: SharedSyncState,
}

/// Shared between the store and its debounce task, which may run on another
/// thread. Every read-then-write happens under one lock, so two syncs can't
/// both see "not in flight" and start; the lock is never held across an
/// `.await` (a held `MutexGuard` would make the future non-`Send`, which the
/// compiler rejects natively).
type SharedSyncState = Arc<Mutex<SyncState>>;

/// A panic elsewhere can't leave these three fields inconsistent with each
/// other, so a poisoned lock is still safe to use.
fn lock(state: &Mutex<SyncState>) -> MutexGuard<'_, SyncState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct SyncState {
    /// Bumped by every (re-)arm and by `sync_now`; a sleeping debounce task
    /// only syncs if the generation it was armed with is still current, so
    /// re-arming restarts the wait and `sync_now` cancels it.
    generation: u32,
    in_flight: bool,
    retry: bool,
}

const DEBOUNCE_MS: u32 = 2_000;

/// Runs a sync after the debounce. When it finishes with `retry` set — a
/// change landed mid-flight, or the review outbox still has a backlog — it
/// re-arms itself, so every pending change eventually goes up.
fn arm_sync(state: SharedSyncState) {
    let armed = {
        let mut st = lock(&state);
        st.generation = st.generation.wrapping_add(1);
        st.generation
    };
    rt::spawn_detached(async move {
        rt::sleep_ms(DEBOUNCE_MS).await;
        {
            let mut st = lock(&state);
            if st.generation != armed || st.in_flight {
                return;
            }
            st.in_flight = true;
        }
        let running = crate::sync::SyncRunning::start();
        let result = do_sync(&state).await;
        drop(running);
        if let Err(e) = &result {
            warn!("[yomeru] auto-sync failed: {e}");
        }
        crate::sync::record_sync_result(result.map(|_| ()));
        if finish_sync(&state) {
            arm_sync(state);
        }
    });
}

/// Clears `in_flight` and returns whether a change asked for another sync
/// while this one ran.
fn finish_sync(state: &Mutex<SyncState>) -> bool {
    let mut st = lock(state);
    st.in_flight = false;
    std::mem::replace(&mut st.retry, false)
}

impl LocalSettings {
    pub(super) fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(SyncState::default())),
        }
    }
}

#[derive(Serialize)]
struct AuthRequestBody<'a> {
    email: &'a str,
}

#[derive(Serialize)]
struct VerifyBody<'a> {
    email: &'a str,
    code: &'a str,
}

#[derive(Deserialize)]
struct VerifyResponse {
    token: String,
}

async fn do_sync(state: &Mutex<SyncState>) -> Result<String, String> {
    use crate::idb::{
        apply_remote_deletions, clear_dirty, clear_tombstones, get_all_cards, get_all_tombstones,
        get_cards_by_ids, get_dirty, get_outbox, get_sync_cursor, set_sync_cursor, settle_outbox,
    };

    let s: SrsSettings = rt::kv_get(SETTINGS_KEY).unwrap_or_default();
    if s.server_url.is_empty() || s.server_token.is_empty() {
        return Err(crate::sync::NOT_AUTHENTICATED.into());
    }
    // Captured before the reads, not after: a card written between the read and
    // the timestamp would be missing from the payload yet still look like the
    // server had ruled on it, and a returned tombstone would delete it.
    let uploaded_at = rt::now_ms();
    let cursor = get_sync_cursor()
        .await
        .map_err(|e| format!("read sync cursor: {e}"))?;
    // Read before the cards, so a card changed after this snapshot either
    // misses the upload *and* stays dirty, or is in both.
    let dirty = get_dirty()
        .await
        .map_err(|e| format!("read dirty set: {e}"))?;
    // With a cursor, only what changed since goes up. Without one (first sync,
    // new account, wiped database) the whole deck does.
    let local_cards = if cursor.is_some() {
        let ids: Vec<String> = dirty.iter().map(|d| d.id.clone()).collect();
        get_cards_by_ids(&ids).await
    } else {
        get_all_cards().await
    }
    .map_err(|e| format!("read cards: {e}"))?;
    let local_tombstones = get_all_tombstones()
        .await
        .map_err(|e| format!("read tombstones: {e}"))?;
    let sent_ids: Vec<String> = local_tombstones.iter().map(|t| t.id.clone()).collect();
    let mut outbox = get_outbox()
        .await
        .map_err(|e| format!("read review outbox: {e}"))?;
    // A backlog (months of answers logged before signing in) goes up in
    // batches, so one request never outgrows the server's body limit.
    // Oldest first: the store's key order is by card id, not by time.
    outbox.sort_by(|a, b| a.reviewed_ms.total_cmp(&b.reviewed_ms));
    let backlog = outbox.len() > crate::sync::OUTBOX_BATCH;
    outbox.truncate(crate::sync::OUTBOX_BATCH);
    let mut settled = false;

    let res = rt::post_json(
        &join_url(s.server_url.trim(), "/api/sync"),
        &SyncBody {
            cards: &local_cards,
            deletions: &local_tombstones,
            settings: SettingsPayload::from_settings(&s),
            reviews: &outbox,
            since: cursor.as_ref(),
        },
        Some(&s.server_token),
    )
    .await?;
    if res.status == 401 {
        return Err(crate::sync::SESSION_EXPIRED.into());
    }
    if !res.ok() {
        return Err(format!("server {}", res.status));
    }
    let resp: SyncResponse = res.json()?;
    let received = resp.cards.len();
    let (remote_cards, unknown_cards) = crate::sync::split_cards(resp.cards);

    if !remote_cards.is_empty() {
        merge_remote_cards(&remote_cards, &local_cards).await?;
    }
    crate::idb::put_raw_cards(&unknown_cards)
        .await
        .map_err(|e| format!("put cards of unknown kinds: {e}"))?;
    // Re-read the local cards: one added while the sync was in flight must be
    // visible here or the deletion filter can't tell it from a stale copy.
    let local_after_merge = crate::idb::get_all_cards()
        .await
        .map_err(|e| format!("read cards for deletions: {e}"))?;
    let foreign = crate::sync::deletions_to_apply(
        &resp.deletions,
        &sent_ids,
        &local_after_merge,
        uploaded_at,
    );
    apply_remote_deletions(&foreign)
        .await
        .map_err(|e| format!("apply deletions: {e}"))?;
    clear_tombstones(&sent_ids)
        .await
        .map_err(|e| format!("clear tombstones: {e}"))?;
    // The server has stored the outbox and counted it, so the cached counts
    // replace the sent rows rather than add to them. A server without the
    // review log sends no counts and kept nothing: hold the rows until it does.
    // A delta carries only the counts that changed, merged over the cache; a
    // full answer is the complete set and replaces it.
    if let Some(counts) = &resp.drill_counts {
        settle_outbox(&outbox, counts, resp.full)
            .await
            .map_err(|e| format!("settle review outbox: {e}"))?;
        settled = true;
    }
    clear_dirty(&dirty)
        .await
        .map_err(|e| format!("clear dirty set: {e}"))?;
    // Last: if anything above failed, the old cursor stays and the next sync
    // asks for these rows again, which merging makes harmless. A server that
    // predates delta sync sends none, and the next sync uploads everything.
    //
    // A full answer to a request that carried a cursor means the server
    // couldn't serve a delta from it: its database was restored or reset, or
    // the cursor belongs to another account. Either way it may lack cards that
    // only this device holds, and this request sent only the dirty ones. So
    // keep no cursor and sync again at once, uploading the whole deck.
    let refused = cursor.is_some() && resp.full;
    set_sync_cursor(if refused { None } else { resp.cursor.as_ref() })
        .await
        .map_err(|e| format!("store sync cursor: {e}"))?;
    if refused {
        lock(state).retry = true;
    }

    // Adopt server-side settings if they're newer. Re-read from localStorage
    // (not the start-of-sync snapshot) so a scheduler edit made while the sync
    // was in flight isn't clobbered, and preserve the device-local connection
    // fields the server never sees.
    if let Some(remote) = resp.settings {
        let mut merged: SrsSettings = rt::kv_get(SETTINGS_KEY).unwrap_or_default();
        if remote.updated_ms > merged.settings_updated_ms {
            merged.graduation_interval_days = remote.graduation_interval_days;
            merged.interval_scale = remote.interval_scale;
            merged.max_session_cards = remote.max_session_cards;
            merged.request_retention = remote.request_retention;
            merged.fsrs_params = remote.fsrs_params;
            merged.fsrs_group_params = remote.fsrs_group_params.unwrap_or_default();
            merged.settings_updated_ms = remote.updated_ms;
            rt::kv_set(SETTINGS_KEY, &merged)?;
        }
    }

    // Drain a backlog on the next pass — only from a sync that fully
    // succeeded, so a failing one can't keep re-arming itself every 2 s.
    if settled && backlog {
        lock(state).retry = true;
    }
    Ok(crate::sync::sync_summary(local_cards.len(), received))
}

/// Mirrors the server-side `updated_ms` last-write-wins rule on the client:
/// skip an incoming card if the local copy was written more recently (we
/// reviewed, promoted or reset it while the sync was in flight).
///
/// Writes through `put_cards_synced` so the adopted cards keep the version they
/// arrived with — stamping them here would mark every synced card as locally
/// modified and bounce it straight back at the server.
async fn merge_remote_cards(remote: &[SrsCard], uploaded: &[SrsCard]) -> Result<(), String> {
    use crate::idb::{get_all_cards, put_cards_synced};
    let local = get_all_cards()
        .await
        .map_err(|e| format!("read cards for merge: {e}"))?;
    let to_put = crate::sync::cards_to_apply(remote, &local, uploaded);
    put_cards_synced(&to_put)
        .await
        .map_err(|e| format!("put cards: {e}"))
}

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl SettingsStore for LocalSettings {
    fn load(&self) -> SrsSettings {
        let mut s: SrsSettings = rt::kv_get(SETTINGS_KEY).unwrap_or_default();
        if s.server_url.is_empty() {
            s.server_url = default_server_url();
        }
        s
    }

    async fn load_async(&self) -> Result<SrsSettings, String> {
        Ok(self.load())
    }

    async fn save(&self, mut s: SrsSettings) -> Result<(), String> {
        // Bump the LWW merge key only when a *synced* scheduler field actually
        // changed. Saving the server URL/email/token (a different, device-local
        // concern) must not let a stale scheduler config win a later sync.
        let prev: SrsSettings = rt::kv_get(SETTINGS_KEY).unwrap_or_default();
        let scheduler_changed = prev.graduation_interval_days != s.graduation_interval_days
            || prev.interval_scale != s.interval_scale
            || prev.max_session_cards != s.max_session_cards
            || prev.request_retention != s.request_retention
            || prev.fsrs_params != s.fsrs_params
            || prev.fsrs_group_params != s.fsrs_group_params;
        if scheduler_changed {
            s.settings_updated_ms = rt::now_ms();
        }
        rt::kv_set(SETTINGS_KEY, &s)
    }

    fn schedule_sync(&self) {
        // Don't even arm the timer if we have nothing configured.
        let s = self.load();
        if s.server_url.is_empty() || s.server_token.is_empty() {
            return;
        }
        {
            let mut st = lock(&self.state);
            if st.in_flight {
                st.retry = true;
                return;
            }
        }
        arm_sync(self.state.clone());
    }

    async fn sync_now(&self) -> Result<String, String> {
        // Cancel any pending debounce — we're about to do the work now.
        {
            let mut st = lock(&self.state);
            st.generation = st.generation.wrapping_add(1);
            if st.in_flight {
                st.retry = true;
                return Ok(crate::sync::SYNC_IN_PROGRESS.into());
            }
            st.in_flight = true;
        }
        let result = do_sync(&self.state).await;
        if finish_sync(&self.state) {
            self.schedule_sync();
        }
        result
    }

    async fn request_otp(&self, server_url: &str, email: &str) -> Result<Option<String>, String> {
        let res = rt::post_json(
            &join_url(server_url, "/api/auth/request"),
            &AuthRequestBody { email },
            None,
        )
        .await?;
        if !res.ok() {
            return Err(format!("server {}", res.status));
        }
        if res.status == 204 {
            return Ok(None);
        }
        let parsed: VerifyResponse = res.json()?;
        Ok(Some(parsed.token))
    }

    async fn verify_otp(
        &self,
        server_url: &str,
        email: &str,
        code: &str,
    ) -> Result<String, String> {
        let res = rt::post_json(
            &join_url(server_url, "/api/auth/verify"),
            &VerifyBody { email, code },
            None,
        )
        .await?;
        if !res.ok() {
            return Err(format!("server {}: {}", res.status, res.body));
        }
        let parsed: VerifyResponse = res.json()?;
        Ok(parsed.token)
    }
}
