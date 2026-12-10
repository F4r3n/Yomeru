//! Target glue: the handful of host services the app needs — clock, random,
//! detached tasks, timers, a small key-value store, a JSON POST and a
//! plain GET — behind one API, so the rest of the crate never names a web or
//! native crate directly.
//!
//! * wasm32 (website, extension): `js_sys`, `localStorage`, `gloo-*`.
//! * native (Android, host tests): `SystemTime`, a JSON file in
//!   [`data_dir`], tokio, ureq. Dioxus mobile runs Rust natively behind a
//!   WebView, where every `web_sys` call would panic.

use serde::Serialize;
use serde::de::DeserializeOwned;

pub use imp::*;

/// What a POST came back with. The body is read eagerly as text: every caller
/// either parses it as JSON or shows it in an error.
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

impl HttpResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_str(&self.body).map_err(|e| e.to_string())
    }
}

/// POSTs `body` as JSON, with a bearer token when given.
pub async fn post_json<B: Serialize + ?Sized>(
    url: &str,
    body: &B,
    bearer: Option<&str>,
) -> Result<HttpResponse, String> {
    let json = serde_json::to_string(body).map_err(|e| e.to_string())?;
    imp::post(url, json, bearer).await
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::HttpResponse;
    use gloo_storage::{LocalStorage, Storage};
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use std::future::Future;

    pub fn now_ms() -> f64 {
        js_sys::Date::now()
    }

    /// Uniform in `[0, 1)`.
    pub fn random() -> f64 {
        js_sys::Math::random()
    }

    /// Runs `fut` to completion independently of any component, so leaving
    /// a page can't cancel it.
    pub fn spawn_detached(fut: impl Future<Output = ()> + 'static) {
        wasm_bindgen_futures::spawn_local(fut);
    }

    pub async fn sleep_ms(ms: u32) {
        gloo_timers::future::TimeoutFuture::new(ms).await;
    }

    pub fn kv_get<T: DeserializeOwned>(key: &str) -> Option<T> {
        LocalStorage::get(key).ok()
    }

    pub fn kv_set<T: Serialize>(key: &str, value: &T) -> Result<(), String> {
        LocalStorage::set(key, value).map_err(|e| e.to_string())
    }

    pub fn kv_delete(key: &str) {
        LocalStorage::delete(key);
    }

    pub(super) async fn post(
        url: &str,
        json: String,
        bearer: Option<&str>,
    ) -> Result<HttpResponse, String> {
        let mut req = gloo_net::http::Request::post(url).header("Content-Type", "application/json");
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let res = req
            .body(json)
            .map_err(|e| e.to_string())?
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = res.status();
        let body = res.text().await.map_err(|e| e.to_string())?;
        Ok(HttpResponse { status, body })
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::HttpResponse;
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::pin::Pin;
    use std::sync::{Mutex, OnceLock};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub fn now_ms() -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }

    /// Uniform in `[0, 1)`. Only shuffles review order, so a fast
    /// non-cryptographic generator is plenty.
    pub fn random() -> f64 {
        fastrand::f64()
    }

    /// A task runner. Natively there's no ambient one, so the host installs
    /// its own with [`set_spawner`] before anything spawns: Dioxus' root
    /// scope for the Dioxus app, a tokio runtime for another host.
    pub type Spawner = fn(Pin<Box<dyn Future<Output = ()> + Send>>);

    static SPAWNER: OnceLock<Spawner> = OnceLock::new();

    /// Installs the runner [`spawn_detached`] hands tasks to. Called once at
    /// startup; later calls are ignored.
    pub fn set_spawner(spawner: Spawner) {
        let _ = SPAWNER.set(spawner);
    }

    /// Runs `fut` on the installed [`Spawner`], so it outlives the calling
    /// screen. Under Dioxus that's the root scope, which means this must be
    /// called from inside its runtime (event handlers, tasks).
    pub fn spawn_detached(fut: impl Future<Output = ()> + Send + 'static) {
        match SPAWNER.get() {
            Some(spawn) => spawn(Box::pin(fut)),
            None => tracing::error!("[yomeru] spawn_detached before set_spawner: task dropped"),
        }
    }

    pub async fn sleep_ms(ms: u32) {
        tokio::time::sleep(std::time::Duration::from_millis(u64::from(ms))).await;
    }

    /// Where the app keeps its files. On Android that's the app's private
    /// files dir, found from the package name in `/proc/self/cmdline` so no
    /// JNI is needed. Elsewhere (host tests, desktop runs) `YOMERU_DATA_DIR`
    /// or the XDG data dir.
    pub fn data_dir() -> &'static Path {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            let dir = find_data_dir();
            if let Err(e) = std::fs::create_dir_all(&dir) {
                tracing::warn!("[yomeru] creating {}: {e}", dir.display());
            }
            dir
        })
    }

    fn find_data_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os("YOMERU_DATA_DIR") {
            return PathBuf::from(dir);
        }
        if cfg!(target_os = "android")
            && let Ok(cmdline) = std::fs::read("/proc/self/cmdline")
        {
            // The process name is the package, possibly with a `:service`
            // suffix; argv[0] ends at the first NUL.
            let name = cmdline.split(|b| *b == 0).next().unwrap_or_default();
            let pkg = String::from_utf8_lossy(name);
            let pkg = pkg.split(':').next().unwrap_or_default();
            if !pkg.is_empty() {
                return PathBuf::from(format!("/data/data/{pkg}/files"));
            }
        }
        if let Some(dir) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(dir).join("yomeru");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local/share/yomeru");
        }
        std::env::temp_dir().join("yomeru")
    }

    // ── Key-value store ──────────────────────────────────────────────
    //
    // The native stand-in for localStorage: one JSON object in
    // `prefs.json`, loaded once and rewritten (via a temp file + rename, so a
    // crash can't leave it half-written) on every change. It only holds a
    // few small values — settings, theme, lookup history.

    type Prefs = serde_json::Map<String, serde_json::Value>;

    fn prefs() -> &'static Mutex<Prefs> {
        static PREFS: OnceLock<Mutex<Prefs>> = OnceLock::new();
        PREFS.get_or_init(|| {
            let path = data_dir().join("prefs.json");
            let map = std::fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            Mutex::new(map)
        })
    }

    fn persist(map: &Prefs) -> Result<(), String> {
        let path = data_dir().join("prefs.json");
        let tmp = data_dir().join("prefs.json.tmp");
        let bytes = serde_json::to_vec(map).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn kv_get<T: DeserializeOwned>(key: &str) -> Option<T> {
        let map = prefs().lock().ok()?;
        serde_json::from_value(map.get(key)?.clone()).ok()
    }

    pub fn kv_set<T: Serialize>(key: &str, value: &T) -> Result<(), String> {
        let value = serde_json::to_value(value).map_err(|e| e.to_string())?;
        let mut map = prefs().lock().map_err(|e| e.to_string())?;
        map.insert(key.to_owned(), value);
        persist(&map)
    }

    pub fn kv_delete(key: &str) {
        let Ok(mut map) = prefs().lock() else {
            return;
        };
        if map.remove(key).is_some()
            && let Err(e) = persist(&map)
        {
            tracing::warn!("[yomeru] deleting pref {key}: {e}");
        }
    }

    /// With timeouts: without them, a request on a connection the network
    /// dropped under (a phone going offline) waits until TCP gives up, many
    /// minutes, and holds the sync "in flight" all that time, so no later
    /// change gets synced. Connecting gets 10 s; the server gets 30 s to
    /// start answering once the request is sent; a whole request is cut at
    /// 2 min, which leaves a first sync uploading the whole deck on a slow
    /// link the time it needs. Error statuses are answers, not errors: the
    /// caller reads them from [`HttpResponse`].
    fn agent() -> &'static ureq::Agent {
        use std::sync::Arc;
        use std::time::Duration;
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
        AGENT.get_or_init(|| {
            // ring has no post-quantum key exchange, hence rustls'
            // deprecation; a flashcard sync doesn't need it, and ring keeps
            // the Android build free of aws-lc's C library.
            #[allow(deprecated)]
            let ring = rustls::crypto::ring::default_provider();
            let tls = TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::WebPki)
                .unversioned_rustls_crypto_provider(Arc::new(ring))
                .build();
            ureq::Agent::config_builder()
                .tls_config(tls)
                .http_status_as_error(false)
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_recv_response(Some(Duration::from_secs(30)))
                .timeout_global(Some(Duration::from_secs(120)))
                .build()
                .into()
        })
    }

    pub(super) async fn post(
        url: &str,
        json: String,
        bearer: Option<&str>,
    ) -> Result<HttpResponse, String> {
        use std::io::Read;
        let url = url.to_owned();
        let auth = bearer.map(|token| format!("Bearer {token}"));
        tokio::task::spawn_blocking(move || {
            let mut req = agent()
                .post(&url)
                .header("Content-Type", "application/json");
            if let Some(auth) = &auth {
                req = req.header("Authorization", auth);
            }
            let res = req.send(json).map_err(|e| e.to_string())?;
            let status = res.status().as_u16();
            // The reader has no size cap, unlike read_to_string's 10 MB: a
            // first sync downloads the whole deck.
            let mut body = String::new();
            res.into_body()
                .into_reader()
                .read_to_string(&mut body)
                .map_err(|e| e.to_string())?;
            Ok(HttpResponse { status, body })
        })
        .await
        .map_err(|e| e.to_string())?
    }
}
