use std::collections::HashMap;

use dioxus::prelude::*;

use crate::components::{PAGE, ShowMore};
use crate::dict::direction_label;
use crate::icons::{Icon, IconName};
use crate::idb::{delete_card, demote_card, get_all_cards, get_cards_of, reset_card};
use crate::romaji::PreparedQuery;
use crate::srs::now_ms;
use crate::studied::{StudiedWord, studied_words};
use crate::sync::{schedule_sync, use_reload_on_sync};
use crate::types::{CardItem, CardStatus, SrsCard};
use srs_core::CardState;

/// Which words the list shows. A word matches when any of its direction
/// cards does; graduated cards never match Due/New/Review.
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
    Alpha,
    AddedNewest,
    AddedOldest,
    NextDue,
}

impl Sort {
    const ALL: [Sort; 4] = [
        Sort::Alpha,
        Sort::AddedNewest,
        Sort::AddedOldest,
        Sort::NextDue,
    ];

    fn key(self) -> &'static str {
        match self {
            Sort::Alpha => "alpha",
            Sort::AddedNewest => "added-new",
            Sort::AddedOldest => "added-old",
            Sort::NextDue => "due",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Sort::Alpha => "A–Z",
            Sort::AddedNewest => "Newest added",
            Sort::AddedOldest => "Oldest added",
            Sort::NextDue => "Next due",
        }
    }

    fn from_key(k: &str) -> Sort {
        Sort::ALL
            .into_iter()
            .find(|s| s.key() == k)
            .unwrap_or(Sort::Alpha)
    }
}

/// When the word entered the list: its earliest-added direction.
fn word_added(cs: &[SrsCard]) -> f64 {
    cs.iter().map(|c| c.added_ms).fold(f64::INFINITY, f64::min)
}

/// Its soonest active review; graduated-only words sort last.
fn word_next_due(cs: &[SrsCard]) -> f64 {
    cs.iter()
        .filter(|c| matches!(c.status, CardStatus::Active))
        .map(|c| c.due_ms)
        .fold(f64::INFINITY, f64::min)
}

/// One entry per word, both directions together, in `cards`' order.
fn group_by_word(cards: Vec<SrsCard>) -> Vec<(u32, Vec<SrsCard>)> {
    let mut words: Vec<(u32, Vec<SrsCard>)> = Vec::new();
    for c in cards {
        match words.last_mut() {
            Some((seq, cs)) if Some(*seq) == c.word_seq() => cs.push(c),
            _ => words.push((c.word_seq().unwrap_or_default(), vec![c])),
        }
    }
    words
}

#[component]
pub fn WordListTab() -> Element {
    // Each word with its direction cards, sorted by headword at load.
    let mut words = use_signal(Vec::<(u32, Vec<SrsCard>)>::new);
    // sequence -> displayed headword/reading, from the label cache at load
    // time so filtering and rendering don't need an async dict hop per row.
    let mut studied = use_signal(HashMap::<u32, StudiedWord>::new);
    let mut filter = use_signal(String::new);
    let mut state_filter = use_signal(|| Filter::All);
    let mut sort = use_signal(|| Sort::Alpha);
    let mut shown_max = use_signal(|| PAGE);
    let mut loading = use_signal(|| true);
    // The word whose Reset/Delete buttons are showing (phone layout only;
    // on wide screens they're always visible).
    let mut open = use_signal(|| None::<u32>);

    let reload = move || {
        spawn(async move {
            let all = get_all_cards().await.unwrap_or_default();
            let mut active: Vec<_> = all
                .into_iter()
                .filter(|c| {
                    c.is_word() && matches!(c.status, CardStatus::Active | CardStatus::Graduated)
                })
                .collect();
            let looked_up = studied_words(&active).await.unwrap_or_else(|e| {
                warn!("word list: looking up the words failed: {e}");
                vec![]
            });
            let map: HashMap<u32, StudiedWord> =
                looked_up.into_iter().map(|w| (w.sequence, w)).collect();
            active.sort_by(|a, b| {
                let word = |c: &SrsCard| c.word_seq().and_then(|s| map.get(&s));
                let aw = word(a).map(|w| w.headword.as_str()).unwrap_or("");
                let bw = word(b).map(|w| w.headword.as_str()).unwrap_or("");
                // Same-spelled words (上手 じょうず/うわて) apart, so each groups whole.
                aw.cmp(bw)
                    .then_with(|| a.word_seq().cmp(&b.word_seq()))
                    .then_with(|| a.direction.as_str().cmp(b.direction.as_str()))
            });
            studied.set(map);
            words.set(group_by_word(active));
            loading.set(false);
        });
    };

    // Reload on mount and whenever a sync lands.
    use_reload_on_sync(reload);

    // Indices into `words` of the rows that pass the filters, sorted.
    let filtered = use_memo(move || {
        let now = now_ms();
        let words = words.read();
        let studied = studied.read();
        let filter_s = filter.read().to_lowercase();
        let query = PreparedQuery::new(&filter_s);
        let state_f = *state_filter.read();
        let mut rows: Vec<usize> = words
            .iter()
            .enumerate()
            .filter(|(_, (_, cs))| cs.iter().any(|c| state_f.matches(c, now)))
            .filter(|(_, (seq, _))| {
                query.is_empty()
                    || studied
                        .get(seq)
                        .is_some_and(|w| query.matches(&w.headword, &w.reading))
            })
            .map(|(i, _)| i)
            .collect();
        // Stable sorts: ties keep the headword order the list was loaded in.
        let cs = |i: &usize| words.get(*i).map_or(&[][..], |w| &w.1[..]);
        match *sort.read() {
            Sort::Alpha => {}
            Sort::AddedNewest => {
                rows.sort_by(|a, b| word_added(cs(b)).total_cmp(&word_added(cs(a))))
            }
            Sort::AddedOldest => {
                rows.sort_by(|a, b| word_added(cs(a)).total_cmp(&word_added(cs(b))))
            }
            Sort::NextDue => {
                rows.sort_by(|a, b| word_next_due(cs(a)).total_cmp(&word_next_due(cs(b))))
            }
        }
        rows
    });

    // The word's cards as they are in the store now, in place of the old
    // ones; a word no longer Active or Graduated leaves the list.
    let refresh_word = move |seq: u32| {
        spawn(async move {
            let fresh = match get_cards_of(CardItem::Word(seq)).await {
                Ok(cs) => cs,
                Err(e) => {
                    warn!("word list: re-reading word {seq} failed: {e}");
                    return;
                }
            };
            let fresh: Vec<SrsCard> = fresh
                .into_iter()
                .filter(|c| matches!(c.status, CardStatus::Active | CardStatus::Graduated))
                .collect();
            words.with_mut(|ws| {
                if fresh.is_empty() {
                    ws.retain(|(s, _)| *s != seq);
                } else if let Some((_, cs)) = ws.iter_mut().find(|(s, _)| *s == seq) {
                    *cs = fresh;
                }
            });
        });
    };

    let on_delete = move |seq: u32| {
        spawn(async move {
            let confirmed =
                crate::rt::confirm("Delete this word and its SRS progress? This can't be undone.")
                    .await;
            if !confirmed {
                return;
            }
            if let Err(e) = delete_card(CardItem::Word(seq)).await {
                warn!("delete_card(seq={seq}) failed: {e}");
                return;
            }
            schedule_sync();
            refresh_word(seq);
        });
    };

    let on_reset = move |seq: u32| {
        spawn(async move {
            let confirmed =
                crate::rt::confirm("Reset this word's SRS progress? This can't be undone.").await;
            if !confirmed {
                return;
            }
            if let Err(e) = reset_card(CardItem::Word(seq), now_ms()).await {
                warn!("reset_card(seq={seq}) failed: {e}");
                return;
            }
            schedule_sync();
            refresh_word(seq);
        });
    };

    let on_demote = move |seq: u32| {
        spawn(async move {
            let confirmed =
                crate::rt::confirm("Move this word back to New Words? Its SRS progress is reset.")
                    .await;
            if !confirmed {
                return;
            }
            if let Err(e) = demote_card(CardItem::Word(seq), now_ms()).await {
                warn!("demote_card(seq={seq}) failed: {e}");
                return;
            }
            schedule_sync();
            refresh_word(seq);
        });
    };

    let now = now_ms();
    let words = words.read();
    let filtered = filtered.read();
    let total = words.len();
    let is_graduated =
        |cs: &[SrsCard]| cs.iter().all(|c| matches!(c.status, CardStatus::Graduated));
    let graduated_count = words.iter().filter(|(_, cs)| is_graduated(cs)).count();
    let active_count = total - graduated_count;
    let filter_s = filter.read().to_lowercase();
    let studied_r = studied.read();
    let state_f = *state_filter.read();
    let sort_by = *sort.read();
    let narrowed = !filter_s.is_empty() || state_f != Filter::All;
    // Due *reviews* (cards), as on the Review tab.
    let due_count = filtered
        .iter()
        .filter_map(|&i| words.get(i))
        .flat_map(|(_, cs)| cs)
        .filter(|c| matches!(c.status, CardStatus::Active) && c.due_ms <= now)
        .count();
    let visible = filtered.len();
    let more = visible.saturating_sub(*shown_max.read());
    let open_seq = *open.read();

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
                    placeholder: "Filter by word, reading, or romaji…",
                    // No `value`: echoing it back breaks Japanese IME composition on
                    // Android (see the lookup search box). The filter starts empty.
                    oninput: move |e| {
                        filter.set(e.value());
                        shown_max.set(PAGE);
                    },
                }
            }

            div { class: "toolbar list-controls",
                div { class: "seg-tabs",
                    for (f, label) in [(Filter::All, "All"), (Filter::Due, "Due"), (Filter::New, "New"), (Filter::Review, "Review")] {
                        button {
                            class: if state_f == f { "active" } else { "" },
                            onclick: move |_| {
                                state_filter.set(f);
                                shown_max.set(PAGE);
                            },
                            "{label}"
                        }
                    }
                }
                select {
                    class: "sort-select",
                    "aria-label": "Sort",
                    value: "{sort_by.key()}",
                    onchange: move |e| {
                        sort.set(Sort::from_key(&e.value()));
                        shown_max.set(PAGE);
                    },
                    for s in Sort::ALL {
                        option { value: "{s.key()}", selected: s == sort_by, "{s.label()}" }
                    }
                }
            }

            if *loading.read() {
                div { class: "loading", "Loading…" }
            } else if total == 0 {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::List, size: 44 } }
                    div { class: "headline", "No active cards yet" }
                    div { class: "helper", "Promote staged words from New to start reviewing." }
                }
            } else if visible == 0 {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Search, size: 44 } }
                    div { class: "headline", "No matches" }
                    if filter_s.is_empty() {
                        div { class: "helper", "No words match this filter." }
                    } else {
                        div { class: "helper", "Nothing here contains 「{filter_s}」." }
                    }
                }
            } else {
                div { class: "card word-list",
                    for (seq, cs) in filtered.iter().take(*shown_max.read()).filter_map(|&i| words.get(i).cloned()) {
                        {
                            let word = studied_r.get(&seq);
                            let label = word
                                .map(|w| w.headword.clone())
                                .unwrap_or_else(|| format!("(seq {seq})"));
                            let reading = word.map(|w| w.reading.clone()).unwrap_or_default();
                            let show_reading = !reading.is_empty() && reading != label;
                            let row_class = if open_seq == Some(seq) { "word-item open" } else { "word-item" };
                            rsx! {
                                div { key: "{seq}", class: "{row_class}",
                                    onclick: move |_| {
                                        let next = if open_seq == Some(seq) { None } else { Some(seq) };
                                        open.set(next);
                                    },
                                    div { class: "wi-word",
                                        span { class: "wi-head", "{label}" }
                                        if show_reading {
                                            span { class: "wi-reading", "{reading}" }
                                        }
                                    }
                                    div { class: "wi-dirs",
                                        for c in cs {
                                            {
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
                                                rsx! {
                                                    div { class: "wi-dir",
                                                        span { class: "wi-dir-name", "{direction_label(c.direction)}" }
                                                        span { class: "wi-state", "{state}" }
                                                        span { class: "{due_class}", "{due_label}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "wi-actions",
                                        button { class: "outline",
                                            title: "Back to New Words",
                                            onclick: move |e| { e.stop_propagation(); on_demote(seq) },
                                            "To New Words"
                                        }
                                        button { class: "outline",
                                            onclick: move |e| { e.stop_propagation(); on_reset(seq) },
                                            "Reset"
                                        }
                                        button { class: "danger",
                                            onclick: move |e| { e.stop_propagation(); on_delete(seq) },
                                            "Delete"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ShowMore { more, onclick: move |_| shown_max += PAGE }
            }
        }
    }
}

pub(crate) fn format_due(due_ms: f64, now: f64) -> String {
    let delta_ms = due_ms - now;
    if delta_ms <= 0.0 {
        return "due".into();
    }
    let mins = (delta_ms / 60_000.0).round() as i64;
    if mins < 60 {
        return format!("{mins} min");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{hours} hr");
    }
    let days = hours / 24;
    format!("{days} d")
}
