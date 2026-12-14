//! Every kanji in the deck with its progress. A row opens to the kanji's
//! meanings, readings and parts, and the words under review that use it.

use dioxus::prelude::*;
use srs_core::CardState;

use crate::app::Route;
use crate::icons::{Icon, IconName};
use crate::idb::reset_card;
use crate::romaji::PreparedQuery;
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardItem, CardStatus, SrsCard};

use super::kanji_data::{KanjiDeckError, use_kanji_deck};
use super::review_kanji::KanjiDetail;
use super::word_list::format_due;

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Due,
    New,
    Review,
}

impl Filter {
    fn matches(self, c: &SrsCard, now: f64) -> bool {
        let active = matches!(c.status, CardStatus::Active);
        match self {
            Filter::All => true,
            Filter::Due => active && c.due_ms <= now,
            Filter::New => active && c.state == CardState::New,
            Filter::Review => active && c.state == CardState::Review,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    AddedOldest,
    AddedNewest,
    NextDue,
}

impl Sort {
    const ALL: [Sort; 3] = [Sort::AddedOldest, Sort::AddedNewest, Sort::NextDue];

    fn key(self) -> &'static str {
        match self {
            Sort::AddedOldest => "added-old",
            Sort::AddedNewest => "added-new",
            Sort::NextDue => "due",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Sort::AddedOldest => "Oldest added",
            Sort::AddedNewest => "Newest added",
            Sort::NextDue => "Next due",
        }
    }

    fn from_key(k: &str) -> Sort {
        Sort::ALL
            .into_iter()
            .find(|s| s.key() == k)
            .unwrap_or(Sort::AddedOldest)
    }
}

/// Graduated cards sort after every active one.
fn sort_due(c: &SrsCard) -> f64 {
    if matches!(c.status, CardStatus::Active) {
        c.due_ms
    } else {
        f64::INFINITY
    }
}

#[component]
pub fn KanjiListTab() -> Element {
    let deck = use_kanji_deck();
    let reload = deck.reload;
    let mut filter = use_signal(String::new);
    let mut state_filter = use_signal(|| Filter::All);
    let mut sort = use_signal(|| Sort::AddedOldest);
    let mut open = use_signal(|| None::<char>);

    let on_reset = move |k: char| {
        spawn(async move {
            let confirmed =
                crate::rt::confirm("Reset this kanji's SRS progress? This can't be undone.").await;
            if !confirmed {
                return;
            }
            if let Err(e) = reset_card(CardItem::Kanji(k), now_ms()).await {
                warn!("reset_card(kanji={k}) failed: {e}");
                return;
            }
            schedule_sync();
            reload.call(());
        });
    };

    let now = now_ms();
    let all = deck.cards.read();
    let total = all.len();
    let graduated_count = all
        .iter()
        .filter(|c| matches!(c.status, CardStatus::Graduated))
        .count();
    let active_count = total - graduated_count;
    let filter_s = filter.read().trim().to_lowercase();
    let query = PreparedQuery::new(&filter_s);
    let state_f = *state_filter.read();
    let sort_by = *sort.read();
    let ents = deck.entries.read();
    let mut shown: Vec<&SrsCard> = all
        .iter()
        .filter(|c| state_f.matches(c, now))
        .filter(|c| {
            if query.is_empty() {
                return true;
            }
            let Some(k) = c.kanji_char() else {
                return false;
            };
            let (meanings, reading) = ents
                .get(&k)
                .map(|e| (e.meanings.join(" "), e.readings(usize::MAX)))
                .unwrap_or_default();
            query.matches(&format!("{k} {meanings}"), &reading)
        })
        .collect();
    // Stable sorts over the oldest-first load order.
    match sort_by {
        Sort::AddedOldest => {}
        Sort::AddedNewest => shown.reverse(),
        Sort::NextDue => shown.sort_by(|a, b| sort_due(a).total_cmp(&sort_due(b))),
    }
    let narrowed = !filter_s.is_empty() || state_f != Filter::All;
    let due_count = shown
        .iter()
        .filter(|c| matches!(c.status, CardStatus::Active) && c.due_ms <= now)
        .count();
    let visible = shown.len();
    let open_k = *open.read();
    let used_in = deck.used_in.read();

    rsx! {
        div {
            div { class: "page-header",
                div { class: "actions",
                    span { class: "pill", "{active_count} active" }
                    span { class: "pill", "{graduated_count} graduated" }
                    if narrowed {
                        span { class: "pill", "{visible} match · {due_count} due" }
                    } else {
                        span { class: "pill", "{due_count} due" }
                    }
                }
            }

            div { class: "toolbar",
                input {
                    r#type: "search",
                    placeholder: "Filter by kanji, meaning, or reading…",
                    // No `value`: it breaks IME composition on Android.
                    oninput: move |e| filter.set(e.value()),
                }
            }

            div { class: "toolbar list-controls",
                div { class: "seg-tabs",
                    for (f, label) in [
                        (Filter::All, "All"),
                        (Filter::Due, "Due"),
                        (Filter::New, "New"),
                        (Filter::Review, "Review"),
                    ]
                    {
                        button {
                            class: if state_f == f { "active" } else { "" },
                            onclick: move |_| state_filter.set(f),
                            "{label}"
                        }
                    }
                }
                select {
                    class: "sort-select",
                    "aria-label": "Sort",
                    value: "{sort_by.key()}",
                    onchange: move |e| sort.set(Sort::from_key(&e.value())),
                    for s in Sort::ALL {
                        option { value: "{s.key()}", selected: s == sort_by, "{s.label()}" }
                    }
                }
            }

            KanjiDeckError { deck }

            if *deck.loading.read() {
                div { class: "loading", "Loading…" }
            } else if total == 0 {
                div { class: "empty-state",
                    div { class: "glyph",
                        span { class: "glyph-kanji", "字" }
                    }
                    div { class: "headline", "No kanji yet" }
                    div { class: "helper", "Kanji join this list once accepted in New." }
                }
            } else if shown.is_empty() {
                div { class: "empty-state",
                    div { class: "glyph",
                        Icon { name: IconName::Search, size: 44 }
                    }
                    div { class: "headline", "No matches" }
                    div { class: "helper", "No kanji match this filter." }
                }
            } else {
                div { class: "card word-list kanji-list",
                    for c in shown {
                        {
                            let k = c.kanji_char().unwrap_or('?');
                            let entry = ents.get(&k).cloned();
                            let (reading, gloss) = entry
                                .as_ref()
                                .map(|e| (e.readings(2), e.gloss(3)))
                                .unwrap_or_default();
                            let graduated = matches!(c.status, CardStatus::Graduated);
                            let due_label = if graduated {
                                "graduated".to_string()
                            } else {
                                format_due(c.due_ms, now)
                            };
                            let due_class = if !graduated && c.due_ms <= now {
                                "badge due"
                            } else {
                                "badge"
                            };
                            let state = format!("{:?}", c.state).to_lowercase();
                            let is_open = open_k == Some(k);
                            let words_for = used_in.get(&k).cloned().unwrap_or_default();
                            rsx! {
                                div { key: "{k}", class: if is_open { "kanji-item open" } else { "kanji-item" },
                                    div {
                                        class: "ki-row",
                                        onclick: move |_| open.set(if is_open { None } else { Some(k) }),
                                        span { class: "ki-kanji", "{k}" }
                                        div { class: "ki-info",
                                            span { class: "ki-gloss", title: "{gloss}", "{gloss}" }
                                            if !reading.is_empty() {
                                                span { class: "ki-reading", "{reading}" }
                                            }
                                        }
                                        span { class: "wi-state", "{state}" }
                                        span { class: "{due_class}", "{due_label}" }
                                    }
                                    if is_open {
                                        div { class: "ki-detail",
                                            KanjiDetail {
                                                kanji: k,
                                                info: entry,
                                                used_in: words_for,
                                                lookup_from: (Route::KanjiList {}, "Kanji list"),
                                            }
                                            div { class: "ki-actions",
                                                button { class: "outline", onclick: move |_| on_reset(k), "Reset" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
