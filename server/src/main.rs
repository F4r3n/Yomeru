use std::sync::Arc;

use tracing::{info, warn};
use tracing_subscriber::{EnvFilter, fmt, prelude::*};
use yomeru_server::config::Config;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Default to info; honor RUST_LOG when set (e.g. `RUST_LOG=yomeru_server=debug,tower_http=debug`).
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info,axum::rejection=trace"));
    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer())
        .init();

    // Best-effort .env load for local dev. Containers set env vars directly
    // so the file isn't required; ignore "not found".
    match dotenvy::dotenv() {
        Ok(path) => info!(path = %path.display(), "loaded env file"),
        Err(e) if e.not_found() => {}
        Err(e) => warn!(error = %e, ".env load warning"),
    }

    let cfg = Arc::new(Config::from_args()?);
    if cfg.dev_mode {
        warn!(
            bind = %cfg.bind,
            "DEV MODE — /api/auth/request issues a session token for ANY email \
             with no OTP. Never enable this on a public deployment."
        );
    }
    if cfg.no_rate_limit {
        warn!("rate limiting DISABLED (YOMERU_NO_RATE_LIMIT)");
    }
    info!(
        trust_proxy = ?cfg.trust_proxy,
        hops = cfg.proxy_hops,
        "rate-limit client-IP resolution"
    );

    yomeru_server::run(cfg).await
}
