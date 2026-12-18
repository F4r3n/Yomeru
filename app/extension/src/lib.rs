// Browser-only: on any other target the crate is empty, so a host build of
// the workspace skips it (its futures aren't Send off wasm32).
#![cfg(target_arch = "wasm32")]

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

mod bridge;
mod dict_msg;
mod settings_msg;

#[wasm_bindgen(start)]
pub async fn main() {
    console_error_panic_hook::set_once();
    // The popup URL path is "/options.html" which matches no Dioxus route.
    // Rewrite to "/" so WebHistory starts at the Review route.
    bridge::navigate_to_root();
    if let Err(e) = settings_msg::hydrate().await {
        log::warn!("settings hydration failed: {e}");
    }
    settings_msg::register_storage_watcher();
    let platform = yomeru_shared::Platform {
        dict: Arc::new(dict_msg::ExtensionDict),
        settings: Arc::new(settings_msg::ExtensionSettings),
    };
    yomeru_shared::launch_with(platform);
}

/// Serialize `payload` and send `{ type, payload }` to the background
/// script via `browser.runtime.sendMessage`, then deserialize the response
/// as `R`.
pub(crate) async fn send_bg_message<P, R>(ty: &str, payload: P) -> Result<R, String>
where
    P: Serialize,
    R: for<'de> Deserialize<'de>,
{
    #[derive(Serialize)]
    struct Msg<'a, P: Serialize> {
        #[serde(rename = "type")]
        ty: &'a str,
        payload: P,
    }
    // Maps as plain objects: the background JSON-encodes what it stores and syncs.
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    let js_msg = Msg { ty, payload }
        .serialize(&ser)
        .map_err(|e| e.to_string())?;
    let result = JsFuture::from(bridge::send_message(js_msg))
        .await
        .map_err(|e| format!("{e:?}"))?;
    serde_wasm_bindgen::from_value(result).map_err(|e| e.to_string())
}
