use std::sync::{LazyLock, Mutex, PoisonError};

use js_sys::Reflect;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use crate::bridge;
use async_trait::async_trait;
use yomeru_shared::platform::SettingsStore;
use yomeru_shared::settings::SrsSettings;

/// The settings `load()` answers from, refreshed from `storage.local`. A
/// panic can't leave a half-written `SrsSettings` here (it's replaced whole),
/// so a poisoned lock is still safe to read.
static CACHE: LazyLock<Mutex<SrsSettings>> = LazyLock::new(Mutex::default);

fn cached() -> SrsSettings {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn set_cache(s: SrsSettings) {
    *CACHE.lock().unwrap_or_else(PoisonError::into_inner) = s;
}

// ── Public init helpers ────────────────────────────────────────────────

pub async fn hydrate() -> Result<(), String> {
    let s = read_from_storage().await?;
    set_cache(s);
    Ok(())
}

/// Outcome of a background sync, as `sync.ts` writes it under
/// `_yomeru_sync_status`.
#[derive(Deserialize)]
struct SyncStatus {
    error: Option<String>,
}

/// Forwards background sync outcomes to the "not synced" banner. Auto-syncs
/// run in the background script, so without this the page would only hear
/// about the syncs it started itself.
fn on_sync_status_change(changes: &JsValue) {
    let Ok(entry) = Reflect::get(changes, &JsValue::from_str("_yomeru_sync_status")) else {
        return;
    };
    let Ok(new_val) = Reflect::get(&entry, &JsValue::from_str("newValue")) else {
        return;
    };
    if let Ok(status) = serde_wasm_bindgen::from_value::<SyncStatus>(new_val) {
        yomeru_shared::sync::record_sync_result(status.error.map_or(Ok(()), Err));
    }
}

pub fn register_storage_watcher() {
    let cb = Closure::<dyn Fn(JsValue)>::new(move |changes: JsValue| {
        on_sync_status_change(&changes);
        let Ok(entry) = Reflect::get(&changes, &JsValue::from_str("srs_settings")) else {
            return;
        };
        if entry.is_undefined() {
            return;
        }
        let Ok(new_val) = Reflect::get(&entry, &JsValue::from_str("newValue")) else {
            return;
        };
        if new_val.is_undefined() || new_val.is_null() {
            return;
        }
        if let Ok(s) = serde_wasm_bindgen::from_value::<SrsSettings>(new_val) {
            set_cache(s);
        }
    });
    bridge::add_storage_listener(cb.as_ref().unchecked_ref());
    cb.forget(); // permanent listener
}

// ── Storage read helper ────────────────────────────────────────────────

async fn read_from_storage() -> Result<SrsSettings, String> {
    let js_val = JsFuture::from(bridge::storage_get("srs_settings"))
        .await
        .map_err(|e| format!("{e:?}"))?;
    let inner =
        Reflect::get(&js_val, &JsValue::from_str("srs_settings")).map_err(|e| format!("{e:?}"))?;
    if inner.is_undefined() || inner.is_null() {
        return Ok(SrsSettings::default());
    }
    serde_wasm_bindgen::from_value(inner).map_err(|e| e.to_string())
}

// ── Response shapes ────────────────────────────────────────────────────

#[derive(Deserialize)]
struct SuccessResp {
    error: Option<String>,
}

#[derive(Deserialize)]
struct SyncResp {
    synced: Option<u32>,
    /// Cards uploaded. Absent from an older background script.
    sent: Option<u32>,
    #[serde(default)]
    queued: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
struct OtpRequestResp {
    #[serde(default)]
    token: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct OtpVerifyResp {
    token: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct OkResp {}

// ── SettingsStore impl ─────────────────────────────────────────────────

pub struct ExtensionSettings;

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl SettingsStore for ExtensionSettings {
    fn load(&self) -> SrsSettings {
        cached()
    }

    async fn load_async(&self) -> Result<SrsSettings, String> {
        let s = read_from_storage().await?;
        set_cache(s.clone());
        Ok(s)
    }

    async fn save(&self, s: SrsSettings) -> Result<(), String> {
        // Optimistically update the local cache before the round-trip.
        set_cache(s.clone());
        let resp: SuccessResp = crate::send_bg_message("SAVE_SETTINGS", &s).await?;
        if let Some(e) = resp.error {
            return Err(e);
        }
        Ok(())
    }

    fn schedule_sync(&self) {
        wasm_bindgen_futures::spawn_local(async {
            if let Err(e) = crate::send_bg_message::<_, OkResp>("BUMP_DB_VERSION", ()).await {
                log::warn!("schedule_sync send failed: {e}");
            }
        });
    }

    async fn sync_now(&self) -> Result<String, String> {
        let resp: SyncResp = crate::send_bg_message("SYNC_CARDS", ()).await?;
        if let Some(e) = resp.error {
            return Err(e);
        }
        if resp.queued {
            return Ok(yomeru_shared::sync::SYNC_IN_PROGRESS.into());
        }
        Ok(yomeru_shared::sync::sync_summary(
            resp.sent.unwrap_or(0) as usize,
            resp.synced.unwrap_or(0) as usize,
        ))
    }

    async fn sync_consent(&self) -> bool {
        #[derive(Deserialize)]
        struct Granted {
            granted: bool,
        }
        // Asked of the background, whose answer also covers `cargo xtask dev`.
        crate::send_bg_message::<_, Granted>("GET_SYNC_CONSENT", ())
            .await
            .map(|r| r.granted)
            .unwrap_or(false)
    }

    async fn request_sync_consent(&self) -> bool {
        // Called on the first poll, still inside the click (see bridge.rs).
        JsFuture::from(bridge::request_sync_consent())
            .await
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    async fn request_otp(&self, server_url: &str, email: &str) -> Result<Option<String>, String> {
        // Firefox data consent first: signing in sends the email to the
        // server. Nothing may be awaited before this, or the prompt is refused.
        // Already granted → resolves at once, no prompt.
        if !self.request_sync_consent().await {
            return Err(
                "Sync needs your permission to send your email and sign-in data to the server."
                    .into(),
            );
        }
        #[derive(Serialize)]
        struct Payload<'a> {
            #[serde(rename = "serverUrl")]
            server_url: &'a str,
            email: &'a str,
        }
        let resp: OtpRequestResp =
            crate::send_bg_message("REQUEST_OTP", Payload { server_url, email }).await?;
        if let Some(e) = resp.error {
            return Err(e);
        }
        // None = OTP sent to email; Some(token) = dev-mode instant auth
        Ok(resp.token)
    }

    async fn verify_otp(
        &self,
        server_url: &str,
        email: &str,
        code: &str,
    ) -> Result<String, String> {
        #[derive(Serialize)]
        struct Payload<'a> {
            #[serde(rename = "serverUrl")]
            server_url: &'a str,
            email: &'a str,
            code: &'a str,
        }
        let resp: OtpVerifyResp = crate::send_bg_message(
            "VERIFY_OTP",
            Payload {
                server_url,
                email,
                code,
            },
        )
        .await?;
        if let Some(e) = resp.error {
            return Err(e);
        }
        resp.token
            .ok_or_else(|| "verify_otp: background did not return a token".into())
    }

    fn supports_lookup_toggle(&self) -> bool {
        true
    }

    async fn lookups_enabled(&self) -> Result<bool, String> {
        let js_val = JsFuture::from(bridge::storage_get("enabled"))
            .await
            .map_err(|e| format!("{e:?}"))?;
        let inner =
            Reflect::get(&js_val, &JsValue::from_str("enabled")).map_err(|e| format!("{e:?}"))?;
        // Absent key → enabled by default (matches content.ts `?? true`).
        if inner.is_undefined() || inner.is_null() {
            return Ok(true);
        }
        Ok(inner.as_bool().unwrap_or(true))
    }

    async fn set_lookups_enabled(&self, enabled: bool) -> Result<(), String> {
        JsFuture::from(bridge::storage_set_enabled(enabled))
            .await
            .map_err(|e| format!("{e:?}"))?;
        Ok(())
    }

    async fn set_popup_colors(&self, css_vars: &str) -> Result<(), String> {
        JsFuture::from(bridge::storage_set_popup_colors(css_vars))
            .await
            .map_err(|e| format!("{e:?}"))?;
        Ok(())
    }
}
