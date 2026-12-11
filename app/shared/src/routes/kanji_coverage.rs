//! The Kanji List's coverage view: each JLPT level's kanji as a grid, marked
//! mature, young, learning or not started from the kanji deck.

use std::collections::HashMap;

use dioxus::prelude::*;
use kanjidic_types::KanjiEntry;

use crate::app::Route;
use crate::grammar::Jlpt;
use crate::kanji_deck::StudiedWord;
use crate::kanji_levels::{LEVELS, kanji_at};
use crate::routes::lookup::search_on_open;
use crate::types::{CardStatus, SrsCard};
use srs_core::CardState;

use super::review_kanji::KanjiBack;

/// The level shown, kept across visits like the grammar page's.
static LEVEL: GlobalSignal<Jlpt> = Signal::global(|| Jlpt::N5);

/// FSRS stability, in days, from which a kanji counts as mature.
const MATURE_DAYS: f64 = 60.0;

/// Where a kanji card stands. No card means not started.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Progress {
    /// New, or in its learning steps.
    Learning,
    /// In review, not yet stable.
    Young,
    /// Remembered for [`MATURE_DAYS`] or more, or graduated.
    Mature,
}

impl Progress {
    pub fn of(c: &SrsCard) -> Self {
        if matches!(c.status, CardStatus::Graduated) || c.stability >= MATURE_DAYS {
            Progress::Mature
        } else if c.state == CardState::Review {
            Progress::Young
        } else {
            Progress::Learning
        }
    }

    fn name(self) -> &'static str {
        match self {
            Progress::Learning => "learning",
            Progress::Young => "young",
            Progress::Mature => "mature",
        }
    }
}

/// How many of `level`'s kanji are at each stage.
#[derive(Default)]
struct Counts {
    learning: usize,
    young: usize,
    mature: usize,
    total: usize,
}

fn counts(level: Jlpt, progress: &HashMap<char, Progress>) -> Counts {
    let all = kanji_at(level);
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

#[component]
pub fn KanjiCoverage(
    progress: HashMap<char, Progress>,
    used_in: HashMap<char, Vec<StudiedWord>>,
) -> Element {
    let level = *LEVEL.read();
    let mut selected = use_signal(|| None::<char>);
    let nav = use_navigator();

    let info = use_resource(move || async move {
        let k = (*selected.read())?;
        crate::dict::kanji_for(&k.to_string())
            .await
            .ok()?
            .into_iter()
            .find(|e: &KanjiEntry| e.literal == k)
    });

    let c = counts(level, &progress);
    let pct = |n: usize| n as f64 * 100.0 / c.total.max(1) as f64;
    let not_started = c.total - c.learning - c.young - c.mature;
    let sel = *selected.read();

    rsx! {
        div { class: "coverage",
            div { class: "seg-tabs coverage-levels",
                for l in LEVELS {
                    {
                        let lc = counts(l, &progress);
                        rsx! {
                            button {
                                key: "{l}",
                                class: if l == level { "active" } else { "" },
                                title: "Mature kanji out of the level's",
                                onclick: move |_| {
                                    *LEVEL.write() = l;
                                    selected.set(None);
                                },
                                "{l} "
                                span { class: "muted", "{lc.mature}/{lc.total}" }
                            }
                        }
                    }
                }
            }

            div { class: "coverage-summary",
                div { class: "coverage-bar",
                    div { class: "mature", style: "width: {pct(c.mature)}%;" }
                    div { class: "young", style: "width: {pct(c.young)}%;" }
                    div { class: "learning", style: "width: {pct(c.learning)}%;" }
                }
                div { class: "coverage-legend muted",
                    span { i { class: "dot mature" } "{c.mature} mature" }
                    span { i { class: "dot young" } "{c.young} young" }
                    span { i { class: "dot learning" } "{c.learning} learning" }
                    span { i { class: "dot" } "{not_started} not started" }
                }
            }

            if let Some(k) = sel {
                div { class: "card coverage-detail",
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
                                nav.push(Route::Lookup {});
                            },
                            "Look up {k}"
                        }
                    }
                    match info.read().clone() {
                        Some(entry) => rsx! {
                            KanjiBack {
                                key: "{k}",
                                info: entry,
                                used_in: used_in.get(&k).cloned().unwrap_or_default(),
                            }
                        },
                        None => rsx! { div { class: "loading", "Loading…" } },
                    }
                }
            }

            div { class: "coverage-grid",
                for k in kanji_at(level).iter().copied() {
                    {
                        let state = progress.get(&k).map_or("missing", |p| p.name());
                        let class = if sel == Some(k) {
                            format!("cov-tile {state} selected")
                        } else {
                            format!("cov-tile {state}")
                        };
                        rsx! {
                            button {
                                key: "{k}",
                                class: "{class}",
                                onclick: move |_| selected.set(if sel == Some(k) { None } else { Some(k) }),
                                "{k}"
                            }
                        }
                    }
                }
            }
        }
    }
}
