//! The Stats tab's review heatmap: scheduled reviews per local day over the
//! last year, and the streaks they make.
//!
//! Devices drop their answers once a sync uploads them, so the history comes
//! from the server (`/api/stats/activity`), counted per quarter hour in UTC.
//! The rows still waiting in the outbox are added on top, so today's reviews
//! show before the next sync. Drills aren't counted: they don't move the
//! schedule.
//!
//! Quarter hours rather than days, so the device files each one under its own
//! local day, daylight saving time included: every zone's offset from UTC is a
//! whole number of quarter hours.

use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};
use serde::Deserialize;

use crate::platform::join_url;
use crate::rt;
use crate::types::{CardKind, ReviewKind, ReviewLog};

/// Columns of the heatmap: a year, plus the week it started in.
pub const WEEKS: usize = 53;

/// Scheduled reviews in one quarter hour, by card kind, as the server sends
/// them.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ActivitySlot {
    /// UTC ms the quarter hour starts at.
    pub start_ms: f64,
    pub word: u32,
    pub kanji: u32,
    pub grammar: u32,
}

impl ActivitySlot {
    pub fn count(&self, kind: CardKind) -> u32 {
        match kind {
            CardKind::Word => self.word,
            CardKind::Kanji => self.kanji,
            CardKind::Grammar => self.grammar,
        }
    }
}

/// The synced reviews from `since_ms` on. Sync first for an up-to-date count,
/// or add the outbox as [`Heatmap::build`] does.
pub async fn fetch_activity(
    server_url: &str,
    token: &str,
    since_ms: f64,
) -> Result<Vec<ActivitySlot>, String> {
    #[derive(Deserialize)]
    struct Response {
        slots: Vec<ActivitySlot>,
    }
    let res = rt::post_json(
        &join_url(server_url, "/api/stats/activity"),
        &serde_json::json!({ "since_ms": since_ms }),
        Some(token),
    )
    .await?;
    match res.status {
        200 => Ok(res.json::<Response>()?.slots),
        401 => Err("your session has expired. Sign in again first.".into()),
        404 => Err("this server is too old for review history. Update yomeru-server.".into()),
        429 => Err("too many requests. Wait a minute and retry.".into()),
        s => Err(format!("server {s}")),
    }
}

/// The local calendar day `ms` falls on.
pub fn local_date(ms: f64) -> NaiveDate {
    #[allow(clippy::cast_possible_truncation)]
    let ms = ms as i64;
    Local
        .timestamp_millis_opt(ms)
        .earliest()
        .map_or_else(NaiveDate::default, |t| t.date_naive())
}

/// UTC ms of the first moment of local day `date`. Midnight itself, unless a
/// clock change skips it.
pub fn local_day_start_ms(date: NaiveDate) -> f64 {
    let midnight = date.and_hms_opt(0, 0, 0).unwrap_or_default();
    (0..4)
        .find_map(|h| {
            Local
                .from_local_datetime(&(midnight + chrono::TimeDelta::hours(h)))
                .earliest()
        })
        .map_or_else(
            || midnight.and_utc().timestamp_millis() as f64,
            |t| t.timestamp_millis() as f64,
        )
}

/// Reviews per local day, in calendar weeks from Monday, ending today.
#[derive(Debug, Clone, PartialEq)]
pub struct Heatmap {
    /// The Monday of the first column.
    pub first: NaiveDate,
    /// Reviews per day from `first` through today: days after today, in the
    /// last column, aren't there.
    pub counts: Vec<u32>,
}

/// Consecutive days with at least one review.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Streaks {
    /// Up to today, or up to yesterday while today has none yet.
    pub current: u32,
    /// The longest within the heatmap's year.
    pub longest: u32,
}

impl Heatmap {
    /// The Monday the grid ending in `today`'s week starts on.
    pub fn first_day(today: NaiveDate) -> NaiveDate {
        let back = u64::from(today.weekday().num_days_from_monday()) + 7 * (WEEKS as u64 - 1);
        today.checked_sub_days(Days::new(back)).unwrap_or(today)
    }

    /// `kind`'s reviews: the server's `slots` plus the not yet uploaded rows
    /// of `outbox`. An undo in the outbox whose answer was already uploaded
    /// isn't subtracted (it may have been a drill); the next sync corrects it.
    pub fn build(
        today: NaiveDate,
        slots: &[ActivitySlot],
        outbox: &[ReviewLog],
        kind: CardKind,
    ) -> Self {
        let first = Self::first_day(today);
        let days = (today - first).num_days() + 1;
        let mut counts = vec![0u32; usize::try_from(days).unwrap_or(0)];
        let prefix = kind.as_str();
        let pending = outbox.iter().filter(|r| {
            r.kind == ReviewKind::Review
                && r.card_id.split_once(':').is_some_and(|(k, _)| k == prefix)
        });
        let answers = slots
            .iter()
            .map(|s| (s.start_ms, s.count(kind)))
            .chain(pending.map(|r| (r.reviewed_ms, 1)));
        for (ms, n) in answers.filter(|&(_, n)| n > 0) {
            let i = (local_date(ms) - first).num_days();
            if let Some(c) = usize::try_from(i).ok().and_then(|i| counts.get_mut(i)) {
                *c += n;
            }
        }
        Self { first, counts }
    }

    /// The day-by-day sum of `maps`, all built for the same day; `None`
    /// without any.
    pub fn sum(maps: &[Heatmap]) -> Option<Self> {
        let (first, rest) = maps.split_first()?;
        let mut out = first.clone();
        for m in rest {
            for (c, n) in out.counts.iter_mut().zip(&m.counts) {
                *c += n;
            }
        }
        Some(out)
    }

    pub fn today(&self) -> NaiveDate {
        let days = self.counts.len().saturating_sub(1) as u64;
        self.first
            .checked_add_days(Days::new(days))
            .unwrap_or(self.first)
    }

    /// The day at column `week`, row `weekday` (0 = Monday), with its count;
    /// `None` past today.
    pub fn cell(&self, week: usize, weekday: usize) -> Option<(NaiveDate, u32)> {
        let i = week * 7 + weekday;
        let n = *self.counts.get(i)?;
        let date = self.first.checked_add_days(Days::new(i as u64))?;
        Some((date, n))
    }

    /// Reviews on the last day, today.
    pub fn today_count(&self) -> u32 {
        self.counts.last().copied().unwrap_or(0)
    }

    pub fn total(&self) -> u32 {
        self.counts.iter().sum()
    }

    pub fn max(&self) -> u32 {
        self.counts.iter().copied().max().unwrap_or(0)
    }

    /// Days with at least one review.
    pub fn active_days(&self) -> usize {
        self.counts.iter().filter(|&&n| n > 0).count()
    }

    pub fn streaks(&self) -> Streaks {
        let mut longest = 0;
        let mut run = 0;
        for &n in &self.counts {
            run = if n > 0 { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        // Today isn't over: no review yet doesn't break the streak.
        let past = match self.counts.split_last() {
            Some((0, rest)) => rest,
            _ => &self.counts[..],
        };
        let current = past.iter().rev().take_while(|&&n| n > 0).count();
        Streaks {
            current: u32::try_from(current).unwrap_or(u32::MAX),
            longest,
        }
    }
}

/// Shade of a cell, 0 (none) to 4, in quarters of the busiest day.
pub fn level(count: u32, max: u32) -> u8 {
    if count == 0 || max == 0 {
        return 0;
    }
    let q = (u64::from(count) * 4).div_ceil(u64::from(max));
    u8::try_from(q.clamp(1, 4)).unwrap_or(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// Noon local time on `d`, safely inside the day in any zone.
    fn noon(d: NaiveDate) -> f64 {
        local_day_start_ms(d) + 12.0 * 3_600_000.0
    }

    fn review(id: &str, kind: ReviewKind, at: f64) -> ReviewLog {
        ReviewLog {
            card_id: id.into(),
            rating: 3,
            kind,
            reviewed_ms: at,
            undoes_ms: None,
        }
    }

    #[test]
    fn grid_starts_on_a_monday_a_year_back() {
        // 2026-12-10 is a Thursday.
        let first = Heatmap::first_day(date(2026, 12, 10));
        assert_eq!(first.weekday(), chrono::Weekday::Mon);
        assert_eq!(first, date(2025, 12, 8));
        let h = Heatmap::build(date(2026, 12, 10), &[], &[], CardKind::Word);
        assert_eq!(h.counts.len(), 52 * 7 + 4);
        assert_eq!(h.today(), date(2026, 12, 10));
        assert_eq!(h.cell(52, 3).map(|c| c.0), Some(date(2026, 12, 10)));
        assert_eq!(h.cell(52, 4), None);
    }

    #[test]
    fn adds_the_outbox_reviews_of_the_kind_to_the_server_slots() {
        let today = date(2026, 12, 10);
        let yesterday = date(2026, 12, 9);
        let slots = [
            ActivitySlot {
                start_ms: noon(yesterday),
                word: 5,
                kanji: 2,
                grammar: 0,
            },
            // Before the grid: ignored.
            ActivitySlot {
                start_ms: noon(date(2024, 1, 1)),
                word: 9,
                ..ActivitySlot::default()
            },
        ];
        let outbox = [
            review("word:1:recall", ReviewKind::Review, noon(today)),
            review("word:2:recall", ReviewKind::Drill, noon(today)),
            review("kanji:漢:meaning", ReviewKind::Review, noon(today)),
            review("word:3:recall", ReviewKind::Review, noon(yesterday)),
        ];
        let h = Heatmap::build(today, &slots, &outbox, CardKind::Word);
        assert_eq!(h.counts[h.counts.len() - 2..], [6, 1]);
        assert_eq!(h.total(), 7);
        assert_eq!(h.today_count(), 1);
        let k = Heatmap::build(today, &slots, &outbox, CardKind::Kanji);
        assert_eq!(k.counts[k.counts.len() - 2..], [2, 1]);
        let all = Heatmap::sum(&[h, k]).unwrap();
        assert_eq!(all.counts[all.counts.len() - 2..], [8, 2]);
    }

    #[test]
    fn streak_survives_a_today_without_reviews() {
        let h = Heatmap {
            first: date(2026, 12, 1),
            counts: vec![1, 1, 1, 0, 2, 3, 0],
        };
        assert_eq!(
            h.streaks(),
            Streaks {
                current: 2,
                longest: 3
            }
        );
        let h = Heatmap {
            first: date(2026, 12, 1),
            counts: vec![1, 0, 0],
        };
        assert_eq!(h.streaks().current, 0);
        let h = Heatmap {
            first: date(2026, 12, 1),
            counts: vec![0, 4, 4],
        };
        assert_eq!(h.streaks().current, 2);
    }

    #[test]
    fn levels_split_the_busiest_day_in_quarters() {
        assert_eq!(level(0, 100), 0);
        assert_eq!(level(1, 100), 1);
        assert_eq!(level(25, 100), 1);
        assert_eq!(level(26, 100), 2);
        assert_eq!(level(100, 100), 4);
        assert_eq!(level(1, 1), 4);
    }
}
