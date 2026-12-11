//! The Kanji List's coverage view: each JLPT level's kanji as a grid, marked
//! known, learning or not started from the kanji deck.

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

/// Where a kanji card stands. No card means not started.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Progress {
    Learning,
    /// Past its learning steps, or graduated.
    Known,
}

impl Progress {
    pub fn of(c: &SrsCard) -> Self {
        if matches!(c.status, CardStatus::Graduated) || c.state == CardState::Review {
            Progress::Known
        } else {
            Progress::Learning
        }
    }
}

fn counts(level: Jlpt, progress: &HashMap<char, Progress>) -> (usize, usize, usize) {
    let all = kanji_at(level);
    let known = all
        .iter()
        .filter(|k| progress.get(k) == Some(&Progress::Known))
        .count();
    let learning = all
        .iter()
        .filter(|k| progress.get(k) == Some(&Progress::Learning))
        .count();
    (known, learning, all.len())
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

    let (known, learning, total) = counts(level, &progress);
    let pct = |n: usize| n as f64 * 100.0 / total.max(1) as f64;
    let sel = *selected.read();

    rsx! {
        div { class: "coverage",
            div { class: "seg-tabs coverage-levels",
                for l in LEVELS {
                    {
                        let (k, _, t) = counts(l, &progress);
                        rsx! {
                            button {
                                key: "{l}",
                                class: if l == level { "active" } else { "" },
                                onclick: move |_| {
                                    *LEVEL.write() = l;
                                    selected.set(None);
                                },
                                "{l} "
                                span { class: "muted", "{k}/{t}" }
                            }
                        }
                    }
                }
            }

            div { class: "coverage-summary",
                div { class: "coverage-bar",
                    div { class: "known", style: "width: {pct(known)}%;" }
                    div { class: "learning", style: "width: {pct(learning)}%;" }
                }
                div { class: "muted",
                    "{known} known · {learning} learning · {total - known - learning} not started"
                }
            }

            if let Some(k) = sel {
                div { class: "card coverage-detail",
                    div { class: "coverage-detail-head",
                        span { class: "ki-kanji", "{k}" }
                        match progress.get(&k) {
                            Some(Progress::Known) => rsx! { span { class: "badge known", "known" } },
                            Some(Progress::Learning) => rsx! { span { class: "badge", "learning" } },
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
                        let state = match progress.get(&k) {
                            Some(Progress::Known) => "known",
                            Some(Progress::Learning) => "learning",
                            None => "missing",
                        };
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
