//! Every kanji in the deck with its progress. A row opens to the kanji's
//! meanings, readings and parts, and the words under review that use it.

use std::collections::HashMap;

use dioxus::prelude::*;
use kanjidic_types::KanjiEntry;
use srs_core::CardState;

use crate::icons::{Icon, IconName};
use crate::idb::{Deck, reset_card};
use crate::kanji_deck::ensure_kanji_cards;
use crate::romaji::PreparedQuery;
use crate::srs::now_ms;
use crate::studied::StudiedWord;
use crate::sync::{schedule_sync, use_reload_on_sync};
use crate::types::{CardItem, CardStatus, SrsCard};

use super::kanji_coverage::{KanjiCoverage, Progress};
use super::review_kanji::{KanjiBack, kanji_entries};
use super::word_list::format_due;

/// List or coverage, kept across visits.
#[derive(Clone, Copy, PartialEq)]
enum View {
    List,
    Coverage,
}

static VIEW: GlobalSignal<View> = Signal::global(|| View::List);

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

fn readings(k: &KanjiEntry) -> String {
    k.on_readings
        .iter()
        .chain(&k.kun_readings)
        .cloned()
        .collect::<Vec<_>>()
        .join("、")
}

#[component]
pub fn KanjiListTab() -> Element {
    let mut cards = use_signal(Vec::<SrsCard>::new);
    let mut entries = use_signal(HashMap::<char, KanjiEntry>::new);
    let mut words = use_signal(HashMap::<char, Vec<StudiedWord>>::new);
    let mut filter = use_signal(String::new);
    let mut state_filter = use_signal(|| Filter::All);
    let mut sort = use_signal(|| Sort::AddedOldest);
    let mut loading = use_signal(|| true);
    let mut load_error = use_signal(|| Option::<String>::None);
    let mut open = use_signal(|| None::<char>);

    let reload = move || {
        spawn(async move {
            let mut deck = match Deck::load().await {
                Ok(deck) => deck,
                Err(e) => {
                    warn!("kanji list: reading the deck failed: {e}");
                    load_error.set(Some(e));
                    loading.set(false);
                    return;
                }
            };
            // Same reconciliation the Kanji review runs, so the list holds
            // the kanji of words promoted since.
            match ensure_kanji_cards(&mut deck).await {
                Ok(map) => words.set(map),
                Err(e) => {
                    warn!("kanji list: ensure_kanji_cards failed: {e}");
                    load_error.set(Some(e));
                }
            }
            let mut kanji: Vec<SrsCard> = deck
                .cards()
                .iter()
                .filter(|c| {
                    c.is_kanji() && matches!(c.status, CardStatus::Active | CardStatus::Graduated)
                })
                .cloned()
                .collect();
            kanji.sort_by(|a, b| a.added_ms.total_cmp(&b.added_ms));
            entries.set(kanji_entries(kanji.iter().filter_map(SrsCard::kanji_char)).await);
            cards.set(kanji);
            loading.set(false);
        });
    };

    use_reload_on_sync(reload);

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
            reload();
        });
    };

    let now = now_ms();
    let all = cards.read();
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
    let ents = entries.read();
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
                .map(|e| (e.meanings.join(" "), readings(e)))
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
    let used_in = words.read();
    let view = *VIEW.read();
    let view_tabs = rsx! {
        div { class: "page-tabs",
            for (v, label) in [(View::List, "List"), (View::Coverage, "Coverage")] {
                button {
                    class: if view == v { "active" } else { "" },
                    onclick: move |_| *VIEW.write() = v,
                    "{label}"
                }
            }
        }
    };

    if view == View::Coverage {
        let progress: HashMap<char, Progress> = all
            .iter()
            .filter_map(|c| Some((c.kanji_char()?, Progress::of(c))))
            .collect();
        return rsx! {
            div {
                {view_tabs}
                if let Some(e) = load_error.read().as_ref() {
                    div { class: "muted", "Couldn't load the kanji deck: {e}" }
                }
                KanjiCoverage { progress, used_in: used_in.clone() }
            }
        };
    }

    rsx! {
        div {
            {view_tabs}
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

            if let Some(e) = load_error.read().as_ref() {
                div { class: "muted", "Couldn't load the kanji deck: {e}" }
            }

            if *loading.read() {
                div { class: "loading", "Loading…" }
            } else if total == 0 {
                div { class: "empty-state",
                    div { class: "glyph",
                        span { class: "glyph-kanji", "字" }
                    }
                    div { class: "headline", "No kanji yet" }
                    div { class: "helper", "Kanji join this list from the words you review." }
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
                                .map(|e| (
                                    e
                                        .on_readings
                                        .iter()
                                        .chain(&e.kun_readings)
                                        .take(2)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join("、"),
                                    e.meanings.iter().take(3).cloned().collect::<Vec<_>>().join(", "),
                                ))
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
                                            KanjiBack { info: entry, used_in: words_for }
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
