//! The `reviews` table: an append-only log of every answer a user gave, real
//! reviews and drills alike.
//!
//! Clients upload the rows they've logged since their last successful sync and
//! drop them locally once acknowledged; nothing is ever downloaded back. The
//! log is the server's to aggregate — today only into per-card drill counts,
//! which decide the order drill sessions rotate through trouble cards.
//!
//! Rows are never updated, so there is no merge rule: a row is identified by
//! `(card_id, reviewed_ms)` and a re-sent one is simply ignored.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::collections::HashMap;

#[cfg(test)]
use super::Db;

/// One logged answer, as clients put it on the wire.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewLog {
    pub card_id: String,
    /// The button pressed: 1 = Again … 4 = Easy.
    pub rating: u8,
    /// `"review"` for a scheduled review, `"drill"` for a drill answer that
    /// left the schedule untouched, `"undo"` to retract the answer at
    /// `undoes_ms`. An undo deletes its target and is stored as a marker.
    pub kind: String,
    /// Client wall-clock ms of the answer. `f64` like every other timestamp in
    /// this API, since that is what JS `Date.now()` serializes as.
    pub reviewed_ms: f64,
    /// For `"undo"`: `reviewed_ms` of the answer being retracted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoes_ms: Option<f64>,
}

const UNDO: &str = "undo";

/// Wire `kind` → stored code. `None` for an unknown kind.
fn kind_code(kind: &str) -> Option<i64> {
    match kind {
        "review" => Some(0),
        "drill" => Some(1),
        _ => None,
    }
}

const REVIEW: i64 = 0;
const DRILL: i64 = 1;
/// Marks a retraction, so delta syncs see the card's drill count change.
const UNDONE: i64 = 2;

/// Whether a row is worth storing. A malformed row is dropped rather than
/// failing the whole sync: the cards and tombstones in the same request still
/// matter, and a client bug in the log shouldn't wedge them.
fn is_valid(r: &ReviewLog) -> bool {
    !r.card_id.is_empty()
        && (1..=4).contains(&r.rating)
        && kind_code(&r.kind).is_some()
        && r.reviewed_ms.is_finite()
        && r.reviewed_ms >= 0.0
}

/// The `reviewed_ms` an undo row retracts, or `None` if `r` isn't a
/// well-formed undo.
fn undo_target(r: &ReviewLog) -> Option<i64> {
    if r.kind != UNDO || r.card_id.is_empty() {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    r.undoes_ms
        .filter(|t| t.is_finite() && *t >= 0.0)
        .map(|t| t as i64)
}

/// Appends `rows` to the user's log inside the caller's transaction. A row
/// already stored (same card, same ms — a retried upload) is ignored and keeps
/// the revision it was first stored with; new rows are stamped with `rev`.
///
/// Times are stored exactly as sent, never clamped: they are part of the row's
/// identity, so rewriting one would make a retried upload look new. Nothing is
/// ordered against them either, unlike tombstones. A future time — a device
/// with a wrong date — is kept too: the client deletes whatever the server
/// acknowledges, so rejecting the row would lose the answer on both sides.
pub async fn insert_reviews_tx(
    conn: &mut sqlx::SqliteConnection,
    user_id: i64,
    rows: &[ReviewLog],
    rev: i64,
) -> anyhow::Result<()> {
    for r in rows {
        if let Some(target) = undo_target(r) {
            // Rows arrive in outbox order, so the answer is already stored.
            sqlx::query(
                "DELETE FROM reviews
                 WHERE user_id = ?1 AND card_id = ?2 AND reviewed_ms = ?3 AND kind IN (?4, ?5)",
            )
            .bind(user_id)
            .bind(&r.card_id)
            .bind(target)
            .bind(REVIEW)
            .bind(DRILL)
            .execute(&mut *conn)
            .await
            .context("delete undone review")?;
            #[allow(clippy::cast_possible_truncation)]
            let undo_ms = r.reviewed_ms as i64;
            sqlx::query(
                "INSERT OR IGNORE INTO reviews (user_id, kind, card_id, reviewed_ms, rating, rev)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
            )
            .bind(user_id)
            .bind(UNDONE)
            .bind(&r.card_id)
            .bind(undo_ms)
            .bind(rev)
            .execute(&mut *conn)
            .await
            .context("insert undo marker")?;
            continue;
        }
        if !is_valid(r) {
            continue;
        }
        // Whole ms, as every client produces (`Date.now()`). The cast saturates
        // rather than overflowing on a nonsense value.
        #[allow(clippy::cast_possible_truncation)]
        let reviewed_ms = r.reviewed_ms as i64;
        sqlx::query(
            "INSERT OR IGNORE INTO reviews (user_id, kind, card_id, reviewed_ms, rating, rev)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(user_id)
        .bind(kind_code(&r.kind))
        .bind(&r.card_id)
        .bind(reviewed_ms)
        .bind(i64::from(r.rating))
        .bind(rev)
        .execute(&mut *conn)
        .await
        .context("insert review log row")?;
    }
    Ok(())
}

/// Every scheduled-review answer the user logged, per card id. Drills are
/// left out: they never touch the schedule, so they aren't FSRS history.
pub async fn get_review_answers<'e, E>(
    ex: E,
    user_id: i64,
) -> anyhow::Result<HashMap<String, Vec<crate::optimize::Answer>>>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows = sqlx::query(
        "SELECT card_id, reviewed_ms, rating FROM reviews
         WHERE user_id = ?1 AND kind = ?2",
    )
    .bind(user_id)
    .bind(REVIEW)
    .fetch_all(ex)
    .await
    .context("read review answers")?;
    let mut by_card: HashMap<String, Vec<crate::optimize::Answer>> = HashMap::new();
    for r in &rows {
        let rating: i64 = r.get("rating");
        by_card
            .entry(r.get("card_id"))
            .or_default()
            .push(crate::optimize::Answer {
                reviewed_ms: r.get("reviewed_ms"),
                rating: u8::try_from(rating).unwrap_or(3),
            });
    }
    Ok(by_card)
}

/// Width of one [`ActivitySlot`]. A quarter hour, because every time zone's
/// offset from UTC is a whole number of them: the client can file each slot
/// under the right local day, daylight saving time included, without the
/// server knowing the zone.
pub const ACTIVITY_SLOT_MS: i64 = 15 * 60_000;

/// Scheduled-review answers in one quarter hour, by card kind.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActivitySlot {
    /// UTC ms the slot starts at, a multiple of [`ACTIVITY_SLOT_MS`].
    pub start_ms: i64,
    pub word: u32,
    pub kanji: u32,
    pub grammar: u32,
}

/// The user's scheduled-review answers from `since_ms` on, counted per
/// quarter hour and card kind, oldest first. Slots with none are left out, and
/// so are drills: they don't count as reviewing.
pub async fn get_review_activity<'e, E>(
    ex: E,
    user_id: i64,
    since_ms: i64,
) -> anyhow::Result<Vec<ActivitySlot>>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows = sqlx::query(
        "SELECT reviewed_ms / ?3 AS slot,
                substr(card_id, 1, instr(card_id, ':') - 1) AS card_kind,
                COUNT(*) AS n
         FROM reviews
         WHERE user_id = ?1 AND kind = ?2 AND reviewed_ms >= ?4
         GROUP BY slot, card_kind
         ORDER BY slot",
    )
    .bind(user_id)
    .bind(REVIEW)
    .bind(ACTIVITY_SLOT_MS)
    .bind(since_ms)
    .fetch_all(ex)
    .await
    .context("count review activity")?;
    let mut slots: Vec<ActivitySlot> = Vec::new();
    for r in &rows {
        let start_ms = r.get::<i64, _>("slot") * ACTIVITY_SLOT_MS;
        let n = u32::try_from(r.get::<i64, _>("n")).unwrap_or(u32::MAX);
        if slots.last().is_none_or(|s| s.start_ms != start_ms) {
            slots.push(ActivitySlot {
                start_ms,
                ..ActivitySlot::default()
            });
        }
        let Some(slot) = slots.last_mut() else {
            continue;
        };
        match r.get::<&str, _>("card_kind") {
            "word" => slot.word += n,
            "kanji" => slot.kanji += n,
            "grammar" => slot.grammar += n,
            _ => {}
        }
    }
    Ok(slots)
}

/// Number of drill answers logged per card id. Cards never drilled are absent.
pub async fn get_drill_counts<'e, E>(ex: E, user_id: i64) -> anyhow::Result<HashMap<String, u32>>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows = sqlx::query(
        "SELECT card_id, COUNT(*) AS n FROM reviews
         WHERE user_id = ?1 AND kind = ?2
         GROUP BY card_id",
    )
    .bind(user_id)
    .bind(DRILL)
    .fetch_all(ex)
    .await
    .context("count drills")?;
    Ok(rows
        .iter()
        .map(|r| {
            let n: i64 = r.get("n");
            (r.get("card_id"), u32::try_from(n).unwrap_or(u32::MAX))
        })
        .collect())
}

/// Drill counts for a delta sync: the full per-card totals, but only for cards
/// whose count may have changed since the client's cursor — those with a
/// drill or undo logged after `since`, and those in `echo` (the cards of the rows the
/// client just sent; a retried row keeps its first revision, which can
/// predate the cursor, yet the client still needs the count to settle it).
/// The client merges these into its cache rather than replacing the cache.
pub async fn get_drill_counts_since<'e, E>(
    ex: E,
    user_id: i64,
    since: i64,
    echo: &[&str],
) -> anyhow::Result<HashMap<String, u32>>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows = sqlx::query(
        "SELECT card_id, SUM(kind = ?2) AS n FROM reviews
         WHERE user_id = ?1 AND kind IN (?2, ?5)
         GROUP BY card_id
         HAVING MAX(rev) > ?3 OR card_id IN (SELECT value FROM json_each(?4))",
    )
    .bind(user_id)
    .bind(DRILL)
    .bind(since)
    .bind(serde_json::to_string(echo).context("encode echo ids")?)
    .bind(UNDONE)
    .fetch_all(ex)
    .await
    .context("count drills since")?;
    Ok(rows
        .iter()
        .map(|r| {
            let n: i64 = r.get("n");
            (r.get("card_id"), u32::try_from(n).unwrap_or(u32::MAX))
        })
        .collect())
}

/// [`insert_reviews_tx`] in its own transaction. Test-only, like
/// `upsert_cards`: production always enlists in the sync handler's.
#[cfg(test)]
pub async fn insert_reviews(db: &Db, user_id: i64, rows: &[ReviewLog]) -> anyhow::Result<()> {
    let mut tx = db.begin().await.context("begin reviews tx")?;
    let clock = super::sync_meta::next_rev_tx(&mut tx).await?;
    insert_reviews_tx(&mut tx, user_id, rows, clock.rev).await?;
    tx.commit().await.context("commit reviews tx")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::auth::get_or_create_user;
    use crate::db::test_support::*;

    async fn user(db: &Db, email: &str) -> i64 {
        let mut conn = db.acquire().await.unwrap();
        get_or_create_user(&mut conn, email).await.unwrap()
    }

    fn row(card_id: &str, kind: &str, rating: u8, at: f64) -> ReviewLog {
        ReviewLog {
            card_id: card_id.to_string(),
            rating,
            kind: kind.to_string(),
            reviewed_ms: at,
            undoes_ms: None,
        }
    }

    fn undo(card_id: &str, target: f64, at: f64) -> ReviewLog {
        ReviewLog {
            undoes_ms: Some(target),
            ..row(card_id, "undo", 3, at)
        }
    }

    #[tokio::test]
    async fn activity_counts_reviews_per_quarter_hour_and_kind() {
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        let bob = user(&db, "bob@example.com").await;
        let q = ACTIVITY_SLOT_MS as f64;
        insert_reviews(
            &db,
            alice,
            &[
                row("word:1:recall", "review", 3, 0.5 * q),
                row("word:2:recall", "review", 1, 0.9 * q),
                row("kanji:漢:meaning", "review", 3, 0.7 * q),
                row("grammar:4:recognition", "review", 3, 3.0 * q),
                // Drills, old answers and other users' are left out.
                row("word:1:recall", "drill", 3, 0.6 * q),
                row("word:3:recall", "review", 3, 10.0),
                // An undone review isn't counted.
                row("word:5:recall", "review", 3, 3.5 * q),
                undo("word:5:recall", 3.5 * q, 3.6 * q),
            ],
        )
        .await
        .unwrap();
        insert_reviews(&db, bob, &[row("word:1:recall", "review", 3, 0.5 * q)])
            .await
            .unwrap();
        let since = ACTIVITY_SLOT_MS / 4;
        assert_eq!(
            get_review_activity(&db, alice, since).await.unwrap(),
            vec![
                ActivitySlot {
                    start_ms: 0,
                    word: 2,
                    kanji: 1,
                    grammar: 0
                },
                ActivitySlot {
                    start_ms: 3 * ACTIVITY_SLOT_MS,
                    word: 0,
                    kanji: 0,
                    grammar: 1
                },
            ]
        );
    }

    #[tokio::test]
    async fn undo_deletes_its_answer_in_the_same_or_a_later_upload() {
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        insert_reviews(
            &db,
            alice,
            &[
                row("1::recall", "drill", 3, 10.0),
                row("1::recall", "drill", 3, 20.0),
                undo("1::recall", 20.0, 21.0),
            ],
        )
        .await
        .unwrap();
        assert_eq!(get_drill_counts(&db, alice).await.unwrap()["1::recall"], 1);
        insert_reviews(&db, alice, &[undo("1::recall", 10.0, 22.0)])
            .await
            .unwrap();
        assert!(get_drill_counts(&db, alice).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn undo_of_a_missing_row_or_another_card_is_harmless() {
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        insert_reviews(&db, alice, &[row("1::recall", "drill", 3, 10.0)])
            .await
            .unwrap();
        insert_reviews(
            &db,
            alice,
            &[
                undo("2::recall", 10.0, 11.0),
                undo("1::recall", 99.0, 100.0),
            ],
        )
        .await
        .unwrap();
        assert_eq!(get_drill_counts(&db, alice).await.unwrap()["1::recall"], 1);
    }

    #[tokio::test]
    async fn counts_drills_per_card_and_ignores_reviews() {
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        let rows = [
            row("1::recall", "drill", 1, 10.0),
            row("1::recall", "drill", 3, 20.0),
            row("1::recognition", "drill", 3, 30.0),
            row("1::recall", "review", 3, 40.0),
        ];
        insert_reviews(&db, alice, &rows).await.unwrap();
        let counts = get_drill_counts(&db, alice).await.unwrap();
        assert_eq!(counts.len(), 2);
        assert_eq!(counts["1::recall"], 2);
        assert_eq!(counts["1::recognition"], 1);
    }

    #[tokio::test]
    async fn a_resent_row_is_stored_once() {
        // Clients re-send their outbox until a sync succeeds, so an upload whose
        // response was lost arrives twice.
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        let rows = [row("1::recall", "drill", 3, 10.0)];
        insert_reviews(&db, alice, &rows).await.unwrap();
        insert_reviews(&db, alice, &rows).await.unwrap();
        assert_eq!(get_drill_counts(&db, alice).await.unwrap()["1::recall"], 1);
    }

    #[tokio::test]
    async fn a_future_dated_row_is_kept_and_deduplicated_on_resend() {
        // The time is part of the row's key. Clamping it to server time would
        // store each resend under a different `now`, counting it again; and
        // dropping it would lose it, since the client deletes what we ack.
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        let rows = [row(
            "1::recall",
            "drill",
            3,
            NOW as f64 + 30.0 * 86_400_000.0,
        )];
        insert_reviews(&db, alice, &rows).await.unwrap();
        insert_reviews(&db, alice, &rows).await.unwrap();
        assert_eq!(get_drill_counts(&db, alice).await.unwrap()["1::recall"], 1);
    }

    #[tokio::test]
    async fn malformed_rows_are_dropped() {
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        let rows = [
            row("1::recall", "drill", 0, 10.0),
            row("1::recall", "drill", 5, 11.0),
            row("1::recall", "cram", 3, 12.0),
            row("", "drill", 3, 13.0),
            row("1::recall", "drill", 3, f64::NAN),
            row("1::recall", "drill", 3, -1.0),
        ];
        insert_reviews(&db, alice, &rows).await.unwrap();
        assert!(get_drill_counts(&db, alice).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn counts_are_per_user() {
        let db = fresh_db().await;
        let alice = user(&db, ALICE).await;
        insert_reviews(&db, alice, &[row("1::recall", "drill", 3, 10.0)])
            .await
            .unwrap();
        assert!(
            get_drill_counts(&db, user(&db, BOB).await)
                .await
                .unwrap()
                .is_empty()
        );
    }
}
