use chrono::{Datelike, NaiveDate};
use dioxus::prelude::*;

use crate::activity::{self, ActivitySlot, Heatmap, WEEKS};
use crate::idb::{get_all_cards, get_outbox};
use crate::srs::now_ms;
use crate::sync::use_reload_on_sync;
use crate::types::{CardKind, CardStatus, ReviewLog, SrsCard};

use crate::app::Route;

use super::kanji_coverage::{
    Counts, CoverageSummary, StageBar, all_banded_kanji, counts, kanji_progress,
};
use super::review_common::TabButton;
use super::word_coverage::{all_banded_words, word_progress};

/// Time window for the upcoming-reviews forecast chart.
#[derive(Clone, Copy, PartialEq)]
enum ForecastRange {
    Hour,
    Day,
    Month,
}

impl ForecastRange {
    /// Number of bars in the chart.
    fn buckets(self) -> usize {
        match self {
            Self::Hour => 12,  // 12 × 5 min
            Self::Day => 24,   // 24 × 1 hr
            Self::Month => 30, // 30 × 1 day
        }
    }

    /// Width of one bucket, in milliseconds.
    fn step_ms(self) -> f64 {
        match self {
            Self::Hour => 5.0 * 60_000.0,
            Self::Day => 60.0 * 60_000.0,
            Self::Month => 24.0 * 60.0 * 60_000.0,
        }
    }

    /// Show an axis tick label every Nth bar to avoid crowding.
    fn tick_stride(self) -> usize {
        match self {
            Self::Hour => 3,  // every 15 min
            Self::Day => 6,   // every 6 hr
            Self::Month => 5, // every 5 days
        }
    }

    /// Axis label for bucket `i` (offset from now).
    fn tick_label(self, i: usize) -> String {
        if i == 0 {
            return "now".into();
        }
        match self {
            Self::Hour => format!("{}m", i * 5),
            Self::Day => format!("{i}h"),
            Self::Month => format!("{i}d"),
        }
    }

    /// Human-readable span a single bucket covers, for the hover tooltip.
    fn bucket_span(self, i: usize) -> String {
        match self {
            Self::Hour => format!("{}–{} min", i * 5, (i + 1) * 5),
            Self::Day => format!("{i}–{} hr", i + 1),
            Self::Month => format!("day {}", i + 1),
        }
    }

    /// Noun for the summary line ("… due in the next month").
    fn window_label(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Month => "month",
        }
    }
}

/// Bucket active cards by how soon they fall due. Overdue cards (due in the
/// past) and anything beyond the window are clamped into / excluded from the
/// chart: overdue lands in the first bar, far-future cards are dropped.
fn forecast_counts<'a>(
    cards: impl IntoIterator<Item = &'a SrsCard>,
    now: f64,
    range: ForecastRange,
) -> Vec<u32> {
    let n = range.buckets();
    let step = range.step_ms();
    let mut counts = vec![0u32; n];
    for c in cards {
        if !matches!(c.status, CardStatus::Active) {
            continue;
        }
        let delta = c.due_ms - now;
        if delta > step * n as f64 {
            continue; // beyond the forecast window
        }
        let idx = if delta <= 0.0 {
            0
        } else {
            ((delta / step) as usize).min(n - 1)
        };
        if let Some(v) = counts.get_mut(idx) {
            *v += 1;
        }
    }
    counts
}

/// Active `kind` cards due by `now`.
fn due_now(cards: &[SrsCard], kind: CardKind, now: f64) -> usize {
    cards
        .iter()
        .filter(|c| c.kind() == kind && c.status == CardStatus::Active && c.due_ms <= now)
        .count()
}

/// "20 w · 9 k · 5 g", one number per kind in [`KINDS`] order.
fn split(n: [usize; 3]) -> String {
    format!("{} w · {} k · {} g", n[0], n[1], n[2])
}

const KINDS: [CardKind; 3] = [CardKind::Word, CardKind::Kanji, CardKind::Grammar];

#[component]
pub fn StatsTab() -> Element {
    let mut cards = use_signal(Vec::<SrsCard>::new);
    let mut loaded = use_signal(|| false);
    let mut range = use_signal(|| ForecastRange::Day);
    // One tab per kind, as they're reviewed in separate sessions; `None` is
    // the All tab, every kind together.
    let mut kind = use_signal(|| None::<CardKind>);
    let mut history = use_signal(|| History::Loading);
    let mut outbox = use_signal(Vec::<ReviewLog>::new);

    use_reload_on_sync(move || {
        spawn(async move {
            match get_all_cards().await {
                Ok(all) => cards.set(all),
                Err(e) => warn!("get_all_cards in StatsTab failed: {e}"),
            }
            loaded.set(true);
        });
        spawn(async move {
            match get_outbox().await {
                Ok(rows) => outbox.set(rows),
                Err(e) => warn!("get_outbox in StatsTab failed: {e}"),
            }
            history.set(load_history().await);
        });
    });

    // Built once per load, not on each render (a range or tab switch).
    let maps = use_memo(move || {
        let h = history.read();
        let slots: &[ActivitySlot] = match &*h {
            History::Synced(slots) => slots,
            _ => &[],
        };
        let today = activity::local_date(now_ms());
        KINDS.map(|k| Heatmap::build(today, slots, &outbox.read(), k))
    });
    let progress = use_memo(move || {
        let all = cards.read();
        (
            counts(&all_banded_kanji(), &kanji_progress(&all)),
            counts(&all_banded_words(), &word_progress(all.clone())),
        )
    });

    let shown = *kind.read();
    let all_cards = cards.read();
    let picked: Vec<&SrsCard> = all_cards
        .iter()
        .filter(|c| shown.is_none_or(|k| c.kind() == k))
        .collect();
    let active = picked
        .iter()
        .filter(|c| c.status == CardStatus::Active)
        .count();
    let staged = picked
        .iter()
        .filter(|c| c.status == CardStatus::Staging)
        .count();
    let now = now_ms();
    let due = KINDS.map(|k| due_now(&all_cards, k, now));

    // Review counts, from the server's log plus the outbox.
    let h = history.read();
    let history_ready = *h != History::Loading;
    let maps = maps.read();
    let map = match shown {
        Some(k) => KINDS
            .iter()
            .zip(maps.iter())
            .find(|(x, _)| **x == k)
            .map(|(_, m)| m.clone()),
        None => Heatmap::sum(&*maps),
    };
    let reviewed = maps.each_ref().map(|m| m.today_count() as usize);
    let note = match &*h {
        History::Failed(e) => Some(format!("Showing this device's unsynced reviews only: {e}")),
        _ => None,
    };
    // The shown tab's share of per-kind numbers: one kind's, or all.
    let of_shown = |v: [usize; 3]| -> usize {
        KINDS
            .iter()
            .zip(v)
            .filter(|(k, _)| shown.is_none_or(|s| s == **k))
            .map(|(_, n)| n)
            .sum()
    };
    let (due_shown, reviewed_shown) = (of_shown(due), of_shown(reviewed));
    let reviewed_label = if history_ready {
        reviewed_shown.to_string()
    } else {
        "…".to_string()
    };

    // Coverage, on the All tab only.
    let progress = (shown.is_none() && *loaded.read()).then(|| *progress.read());

    let r = *range.read();
    let forecast = forecast_counts(picked.iter().copied(), now, r);
    let max = forecast.iter().copied().max().unwrap_or(0).max(1);
    let window_total: u32 = forecast.iter().sum();
    let stride = r.tick_stride();

    rsx! {
        div {
            div { class: "subtabs", style: "margin-bottom: var(--space-4);",
                TabButton { active: shown.is_none(), onclick: move |_| kind.set(None), label: "All" }
                TabButton { active: shown == Some(CardKind::Word), onclick: move |_| kind.set(Some(CardKind::Word)), label: "Words" }
                TabButton { active: shown == Some(CardKind::Kanji), onclick: move |_| kind.set(Some(CardKind::Kanji)), label: "Kanji" }
                TabButton { active: shown == Some(CardKind::Grammar), onclick: move |_| kind.set(Some(CardKind::Grammar)), label: "Grammar" }
            }

            div { class: "stat-grid",
                div { class: "stat-card accent",
                    div { class: "stat-value", "{due_shown}" }
                    div { class: "stat-label", "Due now" }
                    if shown.is_none() {
                        div { class: "stat-sub", "{split(due)}" }
                    }
                }
                div { class: "stat-card",
                    div { class: "stat-value", "{reviewed_label}" }
                    div { class: "stat-label", "Reviewed today" }
                    if shown.is_none() && history_ready {
                        div { class: "stat-sub", "{split(reviewed)}" }
                    }
                }
                if shown.is_some() {
                    div { class: "stat-card",
                        div { class: "stat-value", "{active}" }
                        div { class: "stat-label", "Active cards" }
                    }
                }
                // Kanji cards skip staging: they start active.
                if shown.is_some() && shown != Some(CardKind::Kanji) {
                    div { class: "stat-card warn",
                        div { class: "stat-value", "{staged}" }
                        div { class: "stat-label", "Staged" }
                    }
                }
            }

            div { class: "forecast",
                div { class: "forecast-head",
                    div { class: "section-title", "Upcoming reviews" }
                    div { class: "forecast-tabs",
                        RangeButton { active: r == ForecastRange::Hour,  onclick: move |_| range.set(ForecastRange::Hour),  label: "Hour" }
                        RangeButton { active: r == ForecastRange::Day,   onclick: move |_| range.set(ForecastRange::Day),   label: "Day" }
                        RangeButton { active: r == ForecastRange::Month, onclick: move |_| range.set(ForecastRange::Month), label: "Month" }
                    }
                }

                if !*loaded.read() {
                    div { class: "loading", "Loading…" }
                } else if window_total == 0 {
                    div { class: "empty", "No reviews due in the next {r.window_label()}." }
                } else {
                    div { class: "forecast-chart",
                        for (i, c) in forecast.iter().enumerate() {
                            div { class: "forecast-bar-wrap",
                                div { class: "forecast-tip",
                                    strong { "{c}" }
                                    " card(s)"
                                    span { class: "tip-span", "{r.bucket_span(i)}" }
                                }
                                div {
                                    class: "forecast-bar",
                                    style: "height: {(*c as f64 / max as f64 * 100.0):.1}%;",
                                }
                            }
                        }
                    }
                    div { class: "forecast-axis",
                        for i in 0..forecast.len() {
                            div { class: "tick",
                                if i % stride == 0 { "{r.tick_label(i)}" }
                            }
                        }
                    }
                    div { class: "forecast-total",
                        strong { "{window_total}" }
                        " card(s) due in the next {r.window_label()}"
                    }
                }
            }

            if let (true, Some(map)) = (history_ready, map) {
                ReviewHeatmap { map, note }
            }

            if let Some((kanji, words)) = progress {
                CoverageProgress { kanji, words }
            }
        }
    }
}

/// The server's review log, or why there's none.
async fn load_history() -> History {
    let s = crate::settings::load();
    let (url, token) = (s.server_url.trim(), s.server_token.as_str());
    if url.is_empty() || token.is_empty() {
        return History::Local;
    }
    let today = activity::local_date(now_ms());
    let since = activity::local_day_start_ms(Heatmap::first_day(today));
    match activity::fetch_activity(url, token, since).await {
        Ok(slots) => History::Synced(slots),
        Err(e) => History::Failed(e),
    }
}

/// How much of the kanji and words the coverage pages track the deck
/// knows, each linking to its page.
#[component]
fn CoverageProgress(kanji: Counts, words: Counts) -> Element {
    rsx! {
        div { class: "stats-progress",
            div { class: "section-title", "Progress" }
            for (title, c, to) in [
                (format!("Kanji · the {} most frequent", kanji.total), kanji, Route::KanjiCoverage {}),
                (format!("Words · the {} JLPT words", words.total), words, Route::WordCoverage {}),
            ] {
                div { class: "stats-progress-row",
                    CoverageSummary { title, counts: c }
                    StageBar { counts: c }
                    Link { class: "link", to, "See coverage →" }
                }
            }
        }
    }
}

/// Where the heatmap's history comes from.
#[derive(Clone, PartialEq)]
enum History {
    Loading,
    /// The server's log; the outbox holds only what it hasn't got yet.
    Synced(Vec<ActivitySlot>),
    /// Not signed in: the outbox is never emptied, so it is the whole history.
    Local,
    /// Signed in but the server couldn't be read: the outbox alone.
    Failed(String),
}

/// Reviews per day over the last year, GitHub-style: one column a week,
/// Monday on top, today's week on the right.
#[component]
fn ReviewHeatmap(map: Heatmap, note: Option<String>) -> Element {
    // The tapped day, since a phone has no hover to show a cell's count.
    let mut picked = use_signal(|| None::<NaiveDate>);
    let max = map.max();
    let streaks = map.streaks();
    let total = map.total();
    let active_days = map.active_days();
    let picked_day = (*picked.read()).and_then(|d| {
        let i = usize::try_from((d - map.first).num_days()).ok()?;
        Some((d, *map.counts.get(i)?))
    });

    rsx! {
        div { class: "heatmap",
            div { class: "forecast-head",
                div { class: "section-title", "Review history" }
            }
            div { class: "heatmap-streaks",
                div { class: "heatmap-streak",
                    span { class: "heatmap-streak-value", "{streaks.current}" }
                    " day streak"
                }
                div { class: "heatmap-streak",
                    span { class: "heatmap-streak-value", "{streaks.longest}" }
                    " longest"
                }
                div { class: "heatmap-streak",
                    span { class: "heatmap-streak-value", "{active_days}" }
                    " days reviewed"
                }
            }
            // Right to left, so a narrow screen starts scrolled to today.
            div { class: "heatmap-scroll",
                div { class: "heatmap-grid",
                    for week in 0..WEEKS {
                        if let Some(label) = month_label(&map, week) {
                            div {
                                class: "heatmap-month",
                                style: "grid-column: {week + 2}; grid-row: 1;",
                                "{label}"
                            }
                        }
                    }
                    for (row, name) in [(0, "Mon"), (2, "Wed"), (4, "Fri")] {
                        div {
                            class: "heatmap-weekday",
                            style: "grid-column: 1; grid-row: {row + 2};",
                            "{name}"
                        }
                    }
                    for week in 0..WEEKS {
                        for weekday in 0..7 {
                            if let Some((date, n)) = map.cell(week, weekday) {
                                div {
                                    key: "{date}",
                                    class: if picked_day.is_some_and(|(d, _)| d == date) {
                                        "heatmap-cell picked"
                                    } else {
                                        "heatmap-cell"
                                    },
                                    "data-level": "{activity::level(n, max)}",
                                    style: "grid-column: {week + 2}; grid-row: {weekday + 2};",
                                    title: "{day_line(date, n)}",
                                    onclick: move |_| picked.set(Some(date)),
                                }
                            }
                        }
                    }
                }
            }
            div { class: "heatmap-foot",
                div { class: "forecast-total",
                    match picked_day {
                        Some((d, n)) => rsx! { "{day_line(d, n)}" },
                        None => rsx! {
                            strong { "{total}" }
                            " review(s) in the last year"
                        },
                    }
                }
                div { class: "heatmap-legend",
                    "Less"
                    for level in 0..=4 {
                        div { class: "heatmap-cell", "data-level": "{level}" }
                    }
                    "More"
                }
            }
            if let Some(n) = note {
                div { class: "heatmap-note", "{n}" }
            }
        }
    }
}

/// The month to write above column `week`: the one its Monday is in, when
/// that month starts in this column. The first column is skipped unless it
/// holds the 1st, since its month mostly lies before the grid.
fn month_label(map: &Heatmap, week: usize) -> Option<&'static str> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let monday = map.first + chrono::Days::new(7 * week as u64);
    let sunday = monday + chrono::Days::new(6);
    let starts_here = monday.day() == 1 || sunday.month() != monday.month();
    // The month the 1st in this column belongs to.
    let month = if monday.day() == 1 {
        monday.month()
    } else {
        sunday.month()
    };
    (starts_here && (week > 0 || monday.day() == 1))
        .then(|| MONTHS.get(month as usize - 1).copied())
        .flatten()
}

/// "Tue 9 Dec 2025 · 48 reviews"
fn day_line(date: NaiveDate, n: u32) -> String {
    let noun = if n == 1 { "review" } else { "reviews" };
    format!("{} · {n} {noun}", date.format("%a %-d %b %Y"))
}

#[component]
fn RangeButton(active: bool, onclick: EventHandler<MouseEvent>, label: &'static str) -> Element {
    let class = if active { "active" } else { "" };
    rsx! {
        button { class: "{class}", onclick: move |e| onclick.call(e), "{label}" }
    }
}
