//! The Kanji coverage tab: kanji as grids marked mature, young,
//! learning or not started from the kanji deck. Grouped by school grade (then
//! name kanji, and Other for deck kanji on neither list), or by everyday
//! frequency.

use std::collections::HashMap;
use std::hash::Hash;

use dioxus::prelude::*;
use kanjidic_types::KanjiEntry;

use crate::app::Route;
use crate::kanji_groups::{Grade, band, band_count, grade_of, kanji_at};
use crate::routes::lookup::{back_on_lookup, search_on_open};
use crate::studied::StudiedWord;
use crate::types::{CardItem, CardStatus, SrsCard};
use srs_core::CardState;

use super::kanji_data::{KanjiDeckError, use_kanji_deck};
use super::review_kanji::KanjiDetail;

/// How the coverage view groups kanji.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Grade,
    Frequency,
}

/// A tab of the coverage view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Group {
    Grade(Grade),
    /// Deck kanji neither jōyō nor name kanji.
    Other,
    /// A frequency band, by index.
    Band(usize),
}

impl Group {
    /// The tabs of `mode`. Other only shows when the deck has such kanji.
    fn all(mode: Mode, progress: &HashMap<char, Progress>) -> Vec<Group> {
        match mode {
            Mode::Grade => {
                let mut v: Vec<Group> = Grade::ALL.into_iter().map(Group::Grade).collect();
                if !Group::Other.kanji(progress).is_empty() {
                    v.push(Group::Other);
                }
                v
            }
            Mode::Frequency => (0..band_count()).map(Group::Band).collect(),
        }
    }

    /// The group's kanji, most frequent first; Other's are the deck's.
    fn kanji(self, progress: &HashMap<char, Progress>) -> Vec<char> {
        match self {
            Group::Grade(g) => kanji_at(g).to_vec(),
            Group::Band(i) => band(i).1.to_vec(),
            Group::Other => {
                let mut v: Vec<char> = progress
                    .keys()
                    .copied()
                    .filter(|&k| grade_of(k).is_none())
                    .collect();
                v.sort_unstable();
                v
            }
        }
    }

    /// Ranks covered by band `i`, as "1–500".
    fn ranks(i: usize) -> String {
        let (first, kanji) = band(i);
        format!("{first}–{}", first + kanji.len().saturating_sub(1))
    }

    fn short(self) -> String {
        match self {
            Group::Grade(g) => g.short().to_string(),
            Group::Other => "Other".to_string(),
            Group::Band(i) => Self::ranks(i),
        }
    }

    fn label(self) -> String {
        match self {
            Group::Grade(g) => g.label().to_string(),
            Group::Other => "Other kanji in your deck".to_string(),
            Group::Band(i) => format!("Most frequent in everyday Japanese, {}", Self::ranks(i)),
        }
    }
}

/// The grouping and the group shown, kept across visits.
static MODE: GlobalSignal<Mode> = Signal::global(|| Mode::Frequency);
static GROUP: GlobalSignal<Group> = Signal::global(|| Group::Band(0));
/// The kanji whose detail is open, kept for a trip to the lookup and back.
static SELECTED: GlobalSignal<Option<char>> = Signal::global(|| None);

/// FSRS stability, in days, from which a kanji counts as mature.
const MATURE_DAYS: f64 = 60.0;

/// Where a kanji or word card stands, least known first. No card means not
/// started.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Progress {
    /// New, or in its learning steps.
    Learning,
    /// In review, not yet stable.
    Young,
    /// Remembered for [`MATURE_DAYS`] or more, graduated, or known.
    Mature,
}

impl Progress {
    pub fn of(c: &SrsCard) -> Self {
        if matches!(c.status, CardStatus::Graduated | CardStatus::Known)
            || c.stability >= MATURE_DAYS
        {
            Progress::Mature
        } else if c.state == CardState::Review {
            Progress::Young
        } else {
            Progress::Learning
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Progress::Learning => "learning",
            Progress::Young => "young",
            Progress::Mature => "mature",
        }
    }
}

/// How many of a group's kanji or words are at each stage.
#[derive(Default, Clone, Copy, PartialEq)]
pub(crate) struct Counts {
    pub learning: usize,
    pub young: usize,
    pub mature: usize,
    pub total: usize,
}

pub(crate) fn counts<K: Eq + Hash>(all: &[K], progress: &HashMap<K, Progress>) -> Counts {
    let mut c = Counts {
        total: all.len(),
        ..Counts::default()
    };
    for p in all.iter().filter_map(|k| progress.get(k)) {
        match p {
            Progress::Learning => c.learning += 1,
            Progress::Young => c.young += 1,
            Progress::Mature => c.mature += 1,
        }
    }
    c
}

/// The Coverage tab: [`KanjiCoverage`] over the kanji being learned.
#[component]
pub fn KanjiCoverageTab() -> Element {
    let deck = use_kanji_deck();
    let progress: HashMap<char, Progress> = deck
        .cards
        .read()
        .iter()
        .filter_map(|c| Some((c.kanji_char()?, Progress::of(c))))
        .collect();
    rsx! {
        KanjiDeckError { deck }
        KanjiCoverage {
            progress,
            used_in: deck.used_in.read().clone(),
            on_change: move |_| deck.reload.call(()),
        }
    }
}

#[component]
pub fn KanjiCoverage(
    progress: HashMap<char, Progress>,
    used_in: HashMap<char, Vec<StudiedWord>>,
    /// Called after the deck changes from here.
    on_change: EventHandler<()>,
) -> Element {
    let mode = *MODE.read();
    let groups = Group::all(mode, &progress);
    // The saved group, unless it belongs to the other mode.
    let group = Some(*GROUP.read())
        .filter(|g| groups.contains(g))
        .or(groups.first().copied())
        .unwrap_or(Group::Band(0));
    let kanji = group.kanji(&progress);
    let nav = use_navigator();

    let info = use_resource(move || async move {
        let k = (*SELECTED.read())?;
        crate::dict::kanji_for(&k.to_string())
            .await
            .ok()?
            .into_iter()
            .find(|e: &KanjiEntry| e.literal == k)
    });

    let c = counts(&kanji, &progress);
    let sel = *SELECTED.read();
    let sel_at = sel.and_then(|k| kanji.iter().position(|&x| x == k));

    rsx! {
        div { class: "coverage",
            div { class: "seg-tabs coverage-modes",
                for (m, label) in [(Mode::Frequency, "By frequency"), (Mode::Grade, "By school grade")] {
                    button {
                        class: if m == mode { "active" } else { "" },
                        onclick: move |_| {
                            *MODE.write() = m;
                            *SELECTED.write() = None;
                        },
                        "{label}"
                    }
                }
            }
            BandBar {
                cells: groups
                    .iter()
                    .map(|&g| {
                        let gc = counts(&g.kanji(&progress), &progress);
                        BandCell {
                            tick: match g {
                                Group::Band(i) => rank_tick(band(i).0 + gc.total - 1),
                                _ => g.short(),
                            },
                            title: format!("{}: {}/{} mature", g.label(), gc.mature, gc.total),
                            counts: gc,
                        }
                    })
                    .collect(),
                active: groups.iter().position(|&g| g == group).unwrap_or(0),
                onselect: move |i| {
                    if let Some(&g) = groups.get(i) {
                        *GROUP.write() = g;
                    }
                    *SELECTED.write() = None;
                },
            }

            CoverageSummary { title: group.label(), counts: c }

            div { class: "coverage-grid",
                for (i, k) in kanji.iter().copied().enumerate() {
                    {
                        let state = progress.get(&k).map_or("missing", |p| p.name());
                        let class = match sel_at {
                            Some(at) if i == at => format!("cov-tile {state} selected"),
                            Some(at) if i > at => format!("cov-tile {state} after"),
                            _ => format!("cov-tile {state}"),
                        };
                        rsx! {
                            button {
                                key: "{k}",
                                class: "{class}",
                                onclick: move |_| *SELECTED.write() = if sel == Some(k) { None } else { Some(k) },
                                "{k}"
                            }
                        }
                    }
                }
                if let Some(k) = sel {
                    // Last in the grid but ordered after the selected tile, so
                    // it opens under that tile's row.
                    div {
                        key: "detail-{k}",
                        class: "card coverage-detail",
                        onmounted: move |e| async move {
                            let opts = ScrollToOptions {
                                behavior: ScrollBehavior::Smooth,
                                vertical: ScrollLogicalPosition::Nearest,
                                horizontal: ScrollLogicalPosition::Nearest,
                            };
                            if let Err(err) = e.scroll_to_with_options(opts).await {
                                warn!("kanji coverage: scrolling to the detail failed: {err:?}");
                            }
                        },
                        div { class: "coverage-detail-head",
                            span { class: "ki-kanji", "{k}" }
                            match progress.get(&k) {
                                Some(p) => rsx! { span { class: "badge {p.name()}", "{p.name()}" } },
                                None => rsx! { span { class: "badge", "not started" } },
                            }
                            button {
                                class: "outline",
                                title: "Find words written with this kanji",
                                onclick: move |_| {
                                    search_on_open(k.to_string());
                                    back_on_lookup(Route::KanjiCoverage {}, "Kanji coverage");
                                    nav.push(Route::Lookup {});
                                },
                                "Look up {k}"
                            }
                            if !progress.contains_key(&k) {
                                crate::components::DeckButton {
                                    key: "{k}",
                                    item: CardItem::Kanji(k),
                                    noun: "kanji",
                                    class: "kanji-deck",
                                    on_change,
                                }
                            }
                        }
                        match info.read().clone() {
                            Some(entry) => rsx! {
                                KanjiDetail {
                                    key: "{k}",
                                    kanji: k,
                                    info: entry,
                                    used_in: used_in.get(&k).cloned().unwrap_or_default(),
                                }
                            },
                            None => rsx! { div { class: "loading", "Loading…" } },
                        }
                    }
                }
            }
        }
    }
}

/// A group's title and its stage counts.
#[component]
pub(crate) fn CoverageSummary(title: String, counts: Counts) -> Element {
    let c = counts;
    let not_started = c.total - c.learning - c.young - c.mature;
    rsx! {
        div { class: "coverage-summary",
            div { class: "coverage-title", "{title}" }
            div { class: "coverage-legend muted",
                span { i { class: "dot mature" } "{c.mature} mature" }
                span { i { class: "dot young" } "{c.young} young" }
                span { i { class: "dot learning" } "{c.learning} learning" }
                span { i { class: "dot" } "{not_started} not started" }
            }
        }
    }
}

/// A group of a [`BandBar`]: its tick label, tooltip and stage counts.
#[derive(Clone, PartialEq)]
pub(crate) struct BandCell {
    pub tick: String,
    pub title: String,
    pub counts: Counts,
}

/// The groups as one row of cells, each filled by stage. When narrow,
/// only the active cell keeps its label.
#[component]
pub(crate) fn BandBar(
    cells: Vec<BandCell>,
    active: usize,
    onselect: EventHandler<usize>,
) -> Element {
    rsx! {
        div { class: "band-picker",
            div { class: "band-bar",
                for (i, cell) in cells.into_iter().enumerate() {
                    button {
                        key: "{i}",
                        class: if i == active { "band-cell active" } else { "band-cell" },
                        title: "{cell.title}",
                        "aria-pressed": i == active,
                        onclick: move |_| onselect.call(i),
                        div { class: "band-track coverage-bar",
                            for (stage, n) in [
                                ("mature", cell.counts.mature),
                                ("young", cell.counts.young),
                                ("learning", cell.counts.learning),
                            ] {
                                div {
                                    class: "{stage}",
                                    style: "width: {n as f64 * 100.0 / cell.counts.total.max(1) as f64}%;",
                                }
                            }
                        }
                        span { class: "band-tick", "{cell.tick}" }
                    }
                }
            }
        }
    }
}

/// A band's last rank, compact: 500, 1k, 1.5k, 7.3k.
pub(crate) fn rank_tick(last: usize) -> String {
    if last < 1000 {
        return last.to_string();
    }
    let k = format!("{:.1}", last as f64 / 1000.0);
    format!("{}k", k.trim_end_matches(".0"))
}
