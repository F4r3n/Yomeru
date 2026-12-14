//! `/api/fsrs/optimize`: fits FSRS weights to the user's review log, globally
//! and per [`WeightGroup`].
//!
//! A fit takes longer than a request should wait, so it runs in the
//! background: `optimize` starts it, `optimize/status` is polled for it. The
//! weights go back to the client, which saves them in its settings, and
//! settings sync carries them to the other devices. Only each user's latest
//! fit is kept, in memory: a restart forgets it.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::sync::{LazyLock, Mutex};

use axum::{
    extract::{ConnectInfo, Json, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use governor::DefaultKeyedRateLimiter;
use serde::Serialize;
use srs_core::WeightGroup;
use tokio::sync::Semaphore;

use super::{ApiError, db_err, extract_bearer, now_ms, rate_limit, run_blocking};
use crate::AppState;
use crate::db;
use crate::optimize::{CardHistory, Fit, MIN_ITEMS, build_items, optimize_groups};

#[derive(Clone, Serialize)]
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

/// Where a user's latest fit stands, as `optimize/status` answers.
#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum FitStatus {
    /// None started since the server did.
    None,
    Running,
    Done(OptimizeResponse),
    Failed {
        error: String,
    },
}

/// Each user's latest fit, by user id.
static FITS: LazyLock<Mutex<HashMap<i64, FitStatus>>> = LazyLock::new(Default::default);

/// The signed-in user, after spending a unit of `limiter`.
async fn authed_user(
    state: &AppState,
    limiter: &DefaultKeyedRateLimiter<IpAddr>,
    addr: SocketAddr,
    headers: &HeaderMap,
) -> Result<db::SessionUser, ApiError> {
    rate_limit(state, limiter, addr, headers)?;
    let token = extract_bearer(headers).ok_or(ApiError::Unauthorized(Some("missing token")))?;
    db::validate_session(&state.db, token, now_ms())
        .await
        .map_err(|e| db_err("validate_session", e))?
        .ok_or(ApiError::Unauthorized(Some("invalid or expired session")))
}

fn set_fit(user: i64, status: FitStatus) {
    FITS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(user, status);
}

/// `POST /api/fsrs/optimize`, Bearer token: starts a fit and answers 202
/// at once. 400 with a message when the log is too short to beat the
/// defaults, 429 while another fit is running.
pub async fn optimize_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let user = authed_user(&state, &state.optimize_limiter, addr, &headers).await?;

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
    set_fit(user.id, FitStatus::Running);
    tokio::spawn(async move {
        let fit = run_blocking("fsrs optimize", move || {
            let _permit = permit;
            optimize_groups(set)
        })
        .await;
        set_fit(
            user.id,
            match fit {
                Ok(Fit { params, groups }) => FitStatus::Done(OptimizeResponse {
                    params,
                    group_params: groups,
                    reviews,
                }),
                // The cause is logged by run_blocking.
                Err(_) => FitStatus::Failed {
                    error: "training failed".into(),
                },
            },
        );
    });
    Ok((StatusCode::ACCEPTED, Json(FitStatus::Running)))
}

/// `POST /api/fsrs/optimize/status`, Bearer token: the user's latest fit.
/// Polled, so on the sync quota rather than the optimize one.
pub async fn optimize_status_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<FitStatus>, ApiError> {
    let user = authed_user(&state, &state.sync_limiter, addr, &headers).await?;
    let status = FITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&user.id)
        .cloned()
        .unwrap_or(FitStatus::None);
    Ok(Json(status))
}
