//! HTTP endpoints, one module per concern.
//!
//! Handlers are re-exported here so `main.rs` keeps referring to `api::*`
//! regardless of which module a handler lives in.

mod account;
mod auth;
mod fsrs;
#[cfg(test)]
mod integration;
mod lookup;
#[cfg(test)]
mod lookup_integration;
mod shared;
mod stats;
mod sync;

pub use account::{delete_account_handler, delete_account_request_handler, privacy_handler};
pub use auth::{auth_request_handler, auth_verify_handler};
pub use fsrs::{optimize_handler, optimize_status_handler};
pub use lookup::{
    dict_version_handler, examples_handler, grammar_by_sequence_handler, grammar_check_handler,
    grammar_handler, grammar_level_handler, kanji_by_parts_handler, kanji_handler,
    kanji_parts_handler, kanji_strokes_handler, lookup_by_sequence_handler, lookup_handler,
    lookup_prefix_handler, search_json_handler, search_url_handler, sentence_breakdown_handler,
    sentence_words_handler, word_labels_handler,
};
pub use stats::activity_handler;
pub use sync::sync_handler;

use shared::{
    ApiError, db_err, extract_bearer, gen_code, gen_token, now_ms, rate_limit, run_blocking,
};

use axum::{
    Router,
    http::{HeaderValue, Response, header::CACHE_CONTROL},
    routing::{get, post},
};
use tower_http::{
    cors::CorsLayer, services::ServeDir, set_header::SetResponseHeader, trace::TraceLayer,
};

use crate::AppState;

/// The complete route table. Lives here rather than in `main` so tests can
/// drive the same wiring the binary serves — a router assembled separately in
/// a test proves nothing about the one that ships.
pub fn router(state: AppState) -> Router {
    let audio_dir = state.cfg.audio_dir.clone();
    Router::new()
        .route("/api/auth/request", post(auth_request_handler))
        .route("/api/auth/verify", post(auth_verify_handler))
        .route("/api/sync", post(sync_handler))
        .route("/api/fsrs/optimize", post(optimize_handler))
        .route("/api/fsrs/optimize/status", post(optimize_status_handler))
        .route("/api/stats/activity", post(activity_handler))
        .route(
            "/api/account/delete/request",
            post(delete_account_request_handler),
        )
        .route("/api/account/delete", post(delete_account_handler))
        // GET for browsers and links; POST too, since the clients' HTTP
        // helper only speaks POST.
        .route("/api/privacy", get(privacy_handler).post(privacy_handler))
        .route("/api/lookup", post(lookup_handler))
        // The same options either way: in the URL, or as JSON.
        .route(
            "/api/search",
            get(search_url_handler).post(search_json_handler),
        )
        .route("/api/lookup-by-sequence", post(lookup_by_sequence_handler))
        .route("/api/word-labels", post(word_labels_handler))
        .route("/api/dict-version", post(dict_version_handler))
        .route("/api/lookup-prefix", post(lookup_prefix_handler))
        .route("/api/kanji", post(kanji_handler))
        .route("/api/kanji-parts", post(kanji_parts_handler))
        .route("/api/kanji-strokes", post(kanji_strokes_handler))
        .route("/api/kanji-by-parts", post(kanji_by_parts_handler))
        .route("/api/examples", post(examples_handler))
        .route("/api/grammar", post(grammar_handler))
        .route(
            "/api/grammar-by-sequence",
            post(grammar_by_sequence_handler),
        )
        .route("/api/grammar-check", post(grammar_check_handler))
        .route("/api/grammar-level", post(grammar_level_handler))
        .route("/api/sentence-words", post(sentence_words_handler))
        .route("/api/sentence-breakdown", post(sentence_breakdown_handler))
        .nest_service(
            "/api/grammar-audio",
            SetResponseHeader::overriding(ServeDir::new(audio_dir), CACHE_CONTROL, cache_if_found),
        )
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive())
        .with_state(state)
}

/// `Cache-Control` for the grammar example audio (`cargo xtask
/// grammar-audio`): a file's name is a hash of its sound, so it is cached
/// forever; a miss isn't, since the file may be made later.
fn cache_if_found<B>(res: &Response<B>) -> Option<HeaderValue> {
    res.status()
        .is_success()
        .then(|| HeaderValue::from_static("public, max-age=31536000, immutable"))
}
