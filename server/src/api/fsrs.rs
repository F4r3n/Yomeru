//! `/api/fsrs/optimize`: fits FSRS weights to the user's review log, globally
//! and per [`WeightGroup`].
//!
//! Stateless: the weights go back to the client, which saves them in its
//! settings, and settings sync carries them to the other devices.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Json, State},
    http::HeaderMap,
    response::IntoResponse,
};
use serde::Serialize;
use srs_core::WeightGroup;
use tokio::sync::Semaphore;

use super::{ApiError, db_err, extract_bearer, now_ms, rate_limit, run_blocking};
use crate::AppState;
use crate::db;
use crate::optimize::{CardHistory, Fit, MIN_ITEMS, build_items, optimize_groups};

#[derive(Serialize)]
pub struct OptimizeResponse {
    /// The FSRS-7 weights (`optimize::WEIGHT_COUNT`).
    pub params: Vec<f64>,
    /// Weights of the groups that remember differently enough to get their
    /// own, by [`WeightGroup::as_str`]. The others use `params`.
    pub group_params: BTreeMap<String, Vec<f64>>,
    /// Reviews the fit used: every scheduled review after a card's first.
    pub reviews: usize,
}

/// One fit at a time server-wide: each takes seconds of CPU.
static TRAINING: Semaphore = Semaphore::const_new(1);

/// `POST /api/fsrs/optimize`, Bearer token. 400 with a message when the log
/// is too short to beat the defaults, 429 while another fit is running.
pub async fn optimize_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.optimize_limiter, addr, &headers)?;
    let token = extract_bearer(&headers).ok_or(ApiError::Unauthorized(Some("missing token")))?;
    let user = db::validate_session(&state.db, token, now_ms())
        .await
        .map_err(|e| db_err("validate_session", e))?
        .ok_or(ApiError::Unauthorized(Some("invalid or expired session")))?;

    let mut answers = db::get_review_answers(&state.db, user.id)
        .await
        .map_err(|e| db_err("get_review_answers", e))?;
    let cards = db::get_all_cards(&state.db, &user.email)
        .await
        .map_err(|e| db_err("get_all_cards", e))?;
    let set = build_items(cards.into_iter().filter_map(|c| {
        Some(CardHistory {
            answers: answers.remove(&c.id)?,
            reps: usize::try_from(c.reps).unwrap_or(0),
            group: WeightGroup::of_card_id(&c.id),
        })
    }));
    if set.items.len() < MIN_ITEMS {
        return Err(ApiError::BadRequest(format!(
            "not enough review history yet: {} usable reviews, {MIN_ITEMS} needed",
            set.items.len()
        )));
    }
    let reviews = set.items.len();
    let permit = TRAINING
        .try_acquire()
        .map_err(|_| ApiError::TooManyRequests)?;
    // Moved in, so a dropped request still holds it until training ends.
    let Fit { params, groups } = run_blocking("fsrs optimize", move || {
        let _permit = permit;
        optimize_groups(set)
    })
    .await?;
    Ok(Json(OptimizeResponse {
        params,
        group_params: groups,
        reviews,
    }))
}
