//! The `settings` table: each user's synced scheduler knobs, one row per
//! email, merged last-write-wins on `updated_ms`.

use std::collections::BTreeMap;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use sqlx::Row;

/// A user's synced scheduler settings. One row per email. `updated_ms` is the
/// last-write-wins merge key (wall-clock ms of the client edit that produced
/// these values). Device-local fields (server URL/email/token) are never
/// stored here — only the knobs that affect scheduling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub graduation_interval_days: i64,
    pub interval_scale: f64,
    pub max_session_cards: i64,
    /// FSRS desired retention. Defaulted so a client that predates this field
    /// can still sync its other settings without failing the whole request.
    #[serde(default = "default_request_retention")]
    pub request_retention: f64,
    /// Optimized FSRS weights, `null` for the defaults. Outer `None` = the
    /// field was absent (a client that predates it), which keeps the stored
    /// weights. Stored only when they are a valid weight set.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub fsrs_params: Option<Option<Vec<f64>>>,
    /// Weights fitted per card group (`srs_core::WeightGroup::as_str`), over
    /// `fsrs_params` for that group. Absent keeps the stored ones unless
    /// `fsrs_params` changed (an older client's reset or fit), as they were
    /// fitted with it; `null` reads as empty. Invalid sets are dropped.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub fsrs_group_params: Option<Option<GroupParams>>,
    pub updated_ms: f64,
}

/// Weight sets by group name.
pub type GroupParams = BTreeMap<String, Vec<f64>>;

fn default_request_retention() -> f64 {
    0.9
}

/// Tells a `null` field (`Some(None)`) from an absent one (`None`, via `default`).
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Upserts a user's scheduler settings, last-write-wins: the incoming row
/// replaces the stored one only if its `updated_ms` is greater than or equal
/// to what's stored (ties favor the incoming write, matching the cards merge).
pub async fn upsert_settings<'e, E>(ex: E, email: &str, s: &Settings) -> anyhow::Result<()>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    sqlx::query(
        "INSERT INTO settings
             (email, graduation_interval_days, interval_scale, max_session_cards,
              request_retention, updated_ms, fsrs_params, fsrs_group_params)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?9)
         ON CONFLICT(email) DO UPDATE SET
             graduation_interval_days = excluded.graduation_interval_days,
             interval_scale = excluded.interval_scale,
             max_session_cards = excluded.max_session_cards,
             request_retention = excluded.request_retention,
             updated_ms = excluded.updated_ms,
             fsrs_params = CASE WHEN ?8 THEN excluded.fsrs_params ELSE settings.fsrs_params END,
             fsrs_group_params = CASE
                 WHEN ?10 THEN excluded.fsrs_group_params
                 WHEN ?8 AND excluded.fsrs_params IS NOT settings.fsrs_params THEN NULL
                 ELSE settings.fsrs_group_params END
         WHERE excluded.updated_ms >= settings.updated_ms",
    )
    .bind(email)
    .bind(s.graduation_interval_days)
    .bind(s.interval_scale)
    .bind(s.max_session_cards)
    .bind(s.request_retention)
    .bind(s.updated_ms)
    .bind(encode_params(
        s.fsrs_params.as_ref().and_then(|w| w.as_deref()),
    )?)
    .bind(s.fsrs_params.is_some())
    .bind(encode_group_params(
        s.fsrs_group_params.as_ref().and_then(Option::as_ref),
    )?)
    .bind(s.fsrs_group_params.is_some())
    .execute(ex)
    .await
    .context("upsert settings")?;
    Ok(())
}

/// Returns the user's stored settings, or `Ok(None)` if they've never synced
/// any (so the client keeps its local defaults).
pub async fn get_settings<'e, E>(ex: E, email: &str) -> anyhow::Result<Option<Settings>>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row = sqlx::query(
        "SELECT graduation_interval_days, interval_scale, max_session_cards,
                request_retention, updated_ms, fsrs_params, fsrs_group_params
         FROM settings WHERE email = ?1",
    )
    .bind(email)
    .fetch_optional(ex)
    .await
    .context("query get_settings")?;
    Ok(row.map(|r| {
        // A set of another length (FSRS-5's 19, saved before FSRS-7) reads
        // as none: the clients would ignore it anyway.
        let fsrs_params = r
            .get::<Option<String>, _>("fsrs_params")
            .and_then(|j| serde_json::from_str::<Vec<f64>>(&j).ok())
            .filter(|w| valid(w));
        // Groups only refine the global set: none without it.
        let fsrs_group_params = r
            .get::<Option<String>, _>("fsrs_group_params")
            .and_then(|j| serde_json::from_str::<GroupParams>(&j).ok())
            .filter(|_| fsrs_params.is_some())
            .map(known_valid_groups)
            .filter(|g| !g.is_empty());
        Settings {
            graduation_interval_days: r.get("graduation_interval_days"),
            interval_scale: r.get("interval_scale"),
            max_session_cards: r.get("max_session_cards"),
            request_retention: r.get("request_retention"),
            fsrs_params: Some(fsrs_params),
            fsrs_group_params: Some(fsrs_group_params),
            updated_ms: r.get("updated_ms"),
        }
    }))
}

fn valid(w: &[f64]) -> bool {
    srs_core::valid_weights(w).is_some()
}

/// Weights as stored: JSON, or NULL when absent or not a valid weight set.
fn encode_params(w: Option<&[f64]>) -> anyhow::Result<Option<String>> {
    w.filter(|w| valid(w))
        .map(|w| serde_json::to_string(w).context("encode fsrs_params"))
        .transpose()
}

/// The sets of `g` under a real group's key with valid weights.
fn known_valid_groups(g: GroupParams) -> GroupParams {
    g.into_iter()
        .filter(|(k, w)| srs_core::WeightGroup::ALL.iter().any(|g| g.as_str() == k) && valid(w))
        .collect()
}

/// Group weights as stored: JSON of the known, valid sets, NULL when none
/// are.
fn encode_group_params(g: Option<&GroupParams>) -> anyhow::Result<Option<String>> {
    let valid = known_valid_groups(g.cloned().unwrap_or_default());
    (!valid.is_empty())
        .then(|| serde_json::to_string(&valid).context("encode fsrs_group_params"))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::*;

    #[tokio::test]
    async fn settings_insert_then_read_roundtrip() {
        let db = fresh_db().await;
        assert!(get_settings(&db, ALICE).await.unwrap().is_none());
        upsert_settings(&db, ALICE, &settings(100.0, 0.85))
            .await
            .unwrap();
        let got = get_settings(&db, ALICE).await.unwrap().unwrap();
        assert_eq!(got.request_retention, 0.85);
        assert_eq!(got.updated_ms, 100.0);
    }

    #[tokio::test]
    async fn group_weights_keep_known_valid_sets_only() {
        let db = fresh_db().await;
        let w = srs_core::default_weights().to_vec();
        let mut s = settings(100.0, 0.9);
        s.fsrs_params = Some(Some(w.clone()));
        s.fsrs_group_params = Some(Some(GroupParams::from([
            ("word_recall".to_string(), w.clone()),
            ("bogus".to_string(), w.clone()),
            ("grammar".to_string(), vec![1.0]),
        ])));
        upsert_settings(&db, ALICE, &s).await.unwrap();
        let got = get_settings(&db, ALICE).await.unwrap().unwrap();
        let groups = got.fsrs_group_params.flatten().unwrap();
        assert_eq!(groups.keys().collect::<Vec<_>>(), ["word_recall"]);
    }

    #[tokio::test]
    async fn group_weights_need_global_ones() {
        let db = fresh_db().await;
        let w = srs_core::default_weights().to_vec();
        let mut s = settings(100.0, 0.9);
        s.fsrs_group_params = Some(Some(GroupParams::from([("word_recall".to_string(), w)])));
        upsert_settings(&db, ALICE, &s).await.unwrap();
        let got = get_settings(&db, ALICE).await.unwrap().unwrap();
        assert_eq!(got.fsrs_group_params, Some(None));
    }

    #[tokio::test]
    async fn settings_keep_newer_updated_ms() {
        let db = fresh_db().await;
        upsert_settings(&db, ALICE, &settings(200.0, 0.90))
            .await
            .unwrap();
        // Stale write must lose.
        upsert_settings(&db, ALICE, &settings(100.0, 0.70))
            .await
            .unwrap();
        let got = get_settings(&db, ALICE).await.unwrap().unwrap();
        assert_eq!(got.updated_ms, 200.0);
        assert_eq!(got.request_retention, 0.90);
    }

    #[tokio::test]
    async fn settings_isolated_per_user() {
        let db = fresh_db().await;
        upsert_settings(&db, ALICE, &settings(100.0, 0.80))
            .await
            .unwrap();
        upsert_settings(&db, BOB, &settings(100.0, 0.95))
            .await
            .unwrap();
        assert_eq!(
            get_settings(&db, ALICE)
                .await
                .unwrap()
                .unwrap()
                .request_retention,
            0.80
        );
        assert_eq!(
            get_settings(&db, BOB)
                .await
                .unwrap()
                .unwrap()
                .request_retention,
            0.95
        );
    }
}
