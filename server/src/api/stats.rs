//! `/api/stats/activity`: how many reviews the user did and when, for the
//! Stats tab's heatmap. Devices drop their answers once synced, so the
//! server's log is the only full history.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Json, State},
    http::HeaderMap,
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};

use super::{ApiError, db_err, extract_bearer, now_ms, rate_limit};
use crate::AppState;
use crate::db;

/// The longest history one request returns: a little over the heatmap's year.
const MAX_SPAN_MS: i64 = 400 * 24 * 60 * 60_000;

#[derive(Deserialize)]
pub struct ActivityBody {
    /// Count answers from this UTC ms on. Clamped to [`MAX_SPAN_MS`] back.
    pub since_ms: f64,
}

#[derive(Serialize)]
pub struct ActivityResponse {
    /// Width of each slot, in ms.
    pub slot_ms: i64,
    /// Slots with at least one review, oldest first.
    pub slots: Vec<db::ActivitySlot>,
}

/// `POST /api/stats/activity`, Bearer token: scheduled-review answers since
/// `since_ms`, per quarter hour and card kind. Drills are left out.
pub async fn activity_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ActivityBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.sync_limiter, addr, &headers)?;
    let token = extract_bearer(&headers).ok_or(ApiError::Unauthorized(Some("missing token")))?;
    let now = now_ms();
    let user = db::validate_session(&state.db, token, now)
        .await
        .map_err(|e| db_err("validate_session", e))?
        .ok_or(ApiError::Unauthorized(Some("invalid or expired session")))?;
    if !body.since_ms.is_finite() {
        return Err(ApiError::BadRequest("since_ms must be a number".into()));
    }
    #[allow(clippy::cast_possible_truncation)]
    let since = (body.since_ms as i64).max(now - MAX_SPAN_MS);
    let slots = db::get_review_activity(&state.db, user.id, since)
        .await
        .map_err(|e| db_err("get_review_activity", e))?;
    Ok(Json(ActivityResponse {
        slot_ms: db::ACTIVITY_SLOT_MS,
        slots,
    }))
}
