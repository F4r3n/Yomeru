//! FSRS weights fitted by the server: [`optimize_fsrs`] starts the fit and
//! polls until it ends.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::join_url;
use crate::rt;
use tracing::warn;

/// FSRS weights the server fitted to this account's review log.
#[derive(Debug, Clone, Deserialize)]
pub struct OptimizedParams {
    pub params: Vec<f64>,
    /// The groups' own weights, by `srs_core::WeightGroup::as_str`. Empty
    /// from a server that predates them.
    #[serde(default)]
    pub group_params: BTreeMap<String, Vec<f64>>,
    /// How many reviews they were fitted on.
    pub reviews: usize,
}

/// Where the server's fit stands (`/api/fsrs/optimize/status`).
#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum FitStatus {
    /// The server restarted since the fit began.
    None,
    Running,
    Done(OptimizedParams),
    Failed {
        error: String,
    },
}

/// Time between two status checks of a running fit.
const FIT_POLL_MS: u32 = 3_000;
/// How long to wait for a fit before giving up: ten minutes.
const FIT_TIMEOUT_MS: f64 = 10.0 * 60_000.0;

/// Asks the server to fit FSRS weights to the synced review log, then waits
/// for the fit, which runs in the background there. Sync first, so the
/// latest answers are part of it.
pub async fn optimize_fsrs(server_url: &str, token: &str) -> Result<OptimizedParams, String> {
    #[derive(Deserialize)]
    struct ErrorBody {
        error: String,
    }
    let res = rt::post_json(
        &join_url(server_url, "/api/fsrs/optimize"),
        &serde_json::json!({}),
        Some(token),
    )
    .await?;
    match res.status {
        202 => wait_for_fit(server_url, token).await,
        400 => Err(res
            .json::<ErrorBody>()
            .map(|b| b.error)
            .unwrap_or_else(|_| "not enough review history yet".into())),
        401 => Err("your session has expired. Sign in again first.".into()),
        404 => Err("this server is too old to optimize. Update yomeru-server.".into()),
        429 => Err("too many requests. Wait a minute and retry.".into()),
        s => Err(format!("server {s}")),
    }
}

/// Polls the fit [`optimize_fsrs`] started until it ends. A failed check
/// (a dropped connection on a phone) is retried, not fatal.
async fn wait_for_fit(server_url: &str, token: &str) -> Result<OptimizedParams, String> {
    let url = join_url(server_url, "/api/fsrs/optimize/status");
    let deadline = rt::now_ms() + FIT_TIMEOUT_MS;
    while rt::now_ms() < deadline {
        rt::sleep_ms(FIT_POLL_MS).await;
        let res = match rt::post_json(&url, &serde_json::json!({}), Some(token)).await {
            Ok(res) if res.status == 200 => res,
            Ok(res) => {
                warn!("[yomeru] fit status: server {}", res.status);
                continue;
            }
            Err(e) => {
                warn!("[yomeru] fit status: {e}");
                continue;
            }
        };
        match res.json::<FitStatus>()? {
            FitStatus::Running => {}
            FitStatus::Done(mut p) => {
                srs_core::valid_weights(&p.params)
                    .ok_or_else(|| format!("server sent {} weights", p.params.len()))?;
                // A bad group set only loses that group to the global weights.
                p.group_params
                    .retain(|_, w| srs_core::valid_weights(w).is_some());
                return Ok(p);
            }
            FitStatus::Failed { error } => return Err(format!("the server's fit failed: {error}")),
            FitStatus::None => {
                return Err("the server restarted during the fit. Optimize again.".into());
            }
        }
    }
    Err("the fit is taking too long. Try again later.".into())
}
