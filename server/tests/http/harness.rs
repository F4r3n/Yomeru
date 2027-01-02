//! The real router over an in-memory database, without a port.

use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
};
use governor::{Quota, RateLimiter};
use serde_json::Value;
use sqlx::sqlite::SqlitePoolOptions;
use tower::ServiceExt;
use yomeru_server::client_ip::TrustProxy;
use yomeru_server::config::Config;
use yomeru_server::{AppState, api, db};

/// The user [`Harness::token`] is a session of.
pub(crate) const EMAIL: &str = "alice@example.com";

/// A fresh database. One connection: each has its own `:memory:`.
async fn memory_db() -> db::Db {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    db::init_schema(&pool).await.unwrap();
    pool
}

pub(crate) struct Harness {
    pub(crate) app: Router,
    pub(crate) db: db::Db,
    pub(crate) token: String,
}

impl Harness {
    pub(crate) async fn new() -> Self {
        // Production quota is 10/min on the auth routes and every simulated
        // device shares 127.0.0.1, so a multi-round convergence test would trip
        // the limits. Rate limiting has its own coverage; here it would only
        // add flake.
        let quota = Quota::per_second(const { NonZeroU32::new(10_000).unwrap() });
        Self::with_quotas(quota, quota, quota).await
    }

    pub(crate) async fn with_quotas(auth: Quota, sync: Quota, lookup: Quota) -> Self {
        Self::build(auth, sync, lookup, String::new()).await
    }

    pub(crate) async fn build(auth: Quota, sync: Quota, lookup: Quota, audio_dir: String) -> Self {
        let db = memory_db().await;
        let token = "test-session-token".to_string();
        // Seeded directly rather than through the OTP flow: these tests are
        // about sync, and /api/auth/request would need SMTP or dev mode.
        db::create_session(&db, &token, EMAIL, i64::MAX)
            .await
            .unwrap();

        let cfg = Config {
            port: 0,
            bind: "127.0.0.1".to_string(),
            db_path: ":memory:".to_string(),
            data_dir: String::new(),
            bundled_dir: String::new(),
            audio_dir,
            trust_proxy: TrustProxy::Private,
            proxy_hops: 1,
            smtp_host: String::new(),
            smtp_port: 0,
            smtp_from: String::new(),
            smtp_user: None,
            smtp_pass: None,
            // Off, so the Bearer check is genuinely exercised.
            dev_mode: false,
            no_rate_limit: false,
            privacy_controller: None,
            privacy_contact: None,
        };

        let state = AppState {
            db: db.clone(),
            sync_db: db.clone(),
            cfg: Arc::new(cfg),
            limiter: Arc::new(RateLimiter::keyed(auth)),
            sync_limiter: Arc::new(RateLimiter::keyed(sync)),
            lookup_limiter: Arc::new(RateLimiter::keyed(lookup)),
            optimize_limiter: Arc::new(RateLimiter::keyed(auth)),
        };

        Self {
            app: api::router(state),
            db,
            token,
        }
    }

    pub(crate) async fn post(
        &self,
        path: &str,
        token: Option<&str>,
        body: &Value,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method("POST")
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(body).unwrap()))
            .unwrap();
        if let Some(t) = token {
            req.headers_mut().insert(
                header::AUTHORIZATION,
                format!("Bearer {t}").parse().unwrap(),
            );
        }
        self.send(req).await
    }

    /// Gets `path`, already percent-encoded.
    pub(crate) async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.send(Request::get(path).body(Body::empty()).unwrap())
            .await
    }

    async fn send(&self, mut req: Request<Body>) -> (StatusCode, Value) {
        // `oneshot` bypasses the connect-info layer that `axum::serve` installs,
        // so the extractor the handler uses for its rate-limit key has to be
        // populated by hand.
        let peer: SocketAddr = "127.0.0.1:51000".parse().unwrap();
        req.extensions_mut().insert(ConnectInfo(peer));

        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, value)
    }

    /// Card ids the server currently holds for the test user, sorted.
    pub(crate) async fn stored_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = db::get_all_cards(&self.db, EMAIL)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        ids.sort();
        ids
    }

    pub(crate) async fn tombstone_ids(&self) -> Vec<String> {
        let mut ids = db::get_all_deletions(&self.db, EMAIL).await.unwrap();
        ids.sort();
        ids
    }
}
