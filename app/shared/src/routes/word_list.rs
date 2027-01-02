//! Words → List and Grammar → List: the words or grammar points under review,
//! with where each of their cards stands.

use std::collections::HashMap;

use dioxus::prelude::*;

use crate::components::{PAGE, ShowMore};
use crate::dict::{direction_label, grammar_by_seq};
use crate::grammar::GrammarSummary;
use crate::icons::{Icon, IconName};
use crate::idb::{delete_card, demote_card, get_all_cards, get_cards_of, reset_card};
use crate::romaji::PreparedQuery;
use crate::routes::grammar_search::{ElsewhereResults, FoundBy, SEARCH, Searched};
use crate::srs::now_ms;
use crate::studied::studied_words;
use crate::sync::{schedule_sync, use_reload_on_sync};
use crate::types::{CardItem, CardKind, CardStatus, SrsCard};
use srs_core::CardState;

/// Which items the list shows. An item matches when any of its direction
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

/// When the item entered the list: its earliest-added direction.
fn item_added(cs: &[SrsCard]) -> f64 {
    cs.iter().map(|c| c.added_ms).fold(f64::INFINITY, f64::min)
}

/// Its soonest active review; graduated-only items sort last.
fn item_next_due(cs: &[SrsCard]) -> f64 {
    cs.iter()
        .filter(|c| matches!(c.status, CardStatus::Active))
        .map(|c| c.due_ms)
        .fold(f64::INFINITY, f64::min)
}

/// One entry per item, both directions together, in `cards`' order.
fn group_by_item(cards: Vec<SrsCard>) -> Vec<(CardItem, Vec<SrsCard>)> {
    let mut items: Vec<(CardItem, Vec<SrsCard>)> = Vec::new();
    for c in cards {
        match items.last_mut() {
            Some((item, cs)) if *item == c.item => cs.push(c),
            _ => items.push((c.item, vec![c])),
        }
    }
    items
}

/// How a row names its item.
#[derive(Clone, PartialEq)]
struct Label {
    /// The word's headword, or the point's pattern.
    head: String,
    /// Empty when `head` is already kana.
    reading: String,
    /// The point itself, for the filter to look in.
    point: Option<GrammarSummary>,
}

impl Label {
    /// What `query` finds the item by.
    fn find(&self, query: &PreparedQuery<'_>) -> Option<FoundBy<'_>> {
        match &self.point {
            Some(p) => Searched::from(p).find(query),
            None => {
                // A kana label has no reading of its own.
                let reading = if self.reading.is_empty() {
                    &self.head
                } else {
                    &self.reading
                };
                query.matches(&self.head, reading).then_some(FoundBy::Name)
            }
        }
    }
}

/// The labels of the items of `cards`, all of one `kind`.
async fn labels_of(kind: CardKind, cards: &[SrsCard]) -> Result<HashMap<CardItem, Label>, String> {
    if kind != CardKind::Grammar {
        let label = |head, reading| Label {
            head,
            reading,
            point: None,
        };
        return Ok(studied_words(cards)
            .await?
            .into_iter()
            .map(|w| (CardItem::Word(w.sequence), label(w.headword, w.reading)))
            .collect());
    }
    let mut seqs: Vec<u32> = cards.iter().filter_map(SrsCard::grammar_seq).collect();
    seqs.sort_unstable();
    seqs.dedup();
    let found = grammar_by_seq(&seqs).await?;
    Ok(found
        .into_iter()
        .flatten()
        .map(|p| {
            let label = Label {
                head: p.name().to_owned(),
                reading: p.reading.clone(),
                point: Some(GrammarSummary::from(&p)),
            };
            (CardItem::Grammar(p.seq), label)
        })
        .collect())
}

/// The cards of `kind` under review, words or grammar; kanji have their own
/// list ([`super::kanji_list`]).
#[component]
pub fn DeckListTab(kind: CardKind) -> Element {
    let grammar_tab = kind == CardKind::Grammar;
    let noun = if grammar_tab { "grammar point" } else { "word" };
    // Each item with its direction cards, sorted by label at load.
    let mut items = use_signal(Vec::<(CardItem, Vec<SrsCard>)>::new);
    // Looked up at load time so filtering and rendering don't need an async
    // dict hop per row.
    let mut labels = use_signal(HashMap::<CardItem, Label>::new);
    let own_filter = use_signal(String::new);
    // Grammar's search box is above its tabs, and shared by them.
    let mut filter = if grammar_tab {
        SEARCH.resolve()
    } else {
        own_filter
    };
    let mut state_filter = use_signal(|| Filter::All);
    let mut sort = use_signal(|| Sort::Alpha);
    let mut shown_max = use_signal(|| PAGE);
    use_effect(move || {
        let _ = filter.read();
        shown_max.set(PAGE);
    });
    let mut loading = use_signal(|| true);
    // The item whose Reset/Delete buttons are showing (phone layout only;
    // on wide screens they're always visible).
    let mut open = use_signal(|| None::<CardItem>);

    let reload = move || {
        spawn(async move {
            let all = get_all_cards().await.unwrap_or_default();
            let mut active: Vec<_> = all
                .into_iter()
                .filter(|c| {
                    c.kind() == kind
                        && matches!(c.status, CardStatus::Active | CardStatus::Graduated)
                })
                .collect();
            let map = match labels_of(kind, &active).await {
                Ok(map) => {
                    // A grammar point that left the dictionary stays out of
                    // sight, its card kept, as in Grammar → Staged.
                    active.retain(|c| !c.is_grammar() || map.contains_key(&c.item));
                    map
                }
                Err(e) => {
                    warn!("{} list: looking up the labels failed: {e}", kind.as_str());
                    HashMap::new()
                }
            };
            active.sort_by(|a, b| {
                let head = |c: &SrsCard| map.get(&c.item).map_or("", |l| l.head.as_str());
                // Same-spelled words (上手 じょうず/うわて) apart, so each groups whole.
                head(a)
                    .cmp(head(b))
                    .then_with(|| a.item.cmp(&b.item))
                    .then_with(|| a.direction.as_str().cmp(b.direction.as_str()))
            });
            labels.set(map);
            items.set(group_by_item(active));
            loading.set(false);
        });
    };

    // Reload on mount and whenever a sync lands.
    use_reload_on_sync(reload);

    // Indices into `items` of the rows that pass the filters, sorted.
    let filtered = use_memo(move || {
        let now = now_ms();
        let items = items.read();
        let labels = labels.read();
        let filter_s = filter.read().trim().to_lowercase();
        let query = PreparedQuery::new(&filter_s);
        let state_f = *state_filter.read();
        let mut rows: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, (_, cs))| cs.iter().any(|c| state_f.matches(c, now)))
            .filter(|(_, (item, _))| {
                query.is_empty() || labels.get(item).is_some_and(|l| l.find(&query).is_some())
            })
            .map(|(i, _)| i)
            .collect();
        // Stable sorts: ties keep the label order the list was loaded in.
        let cs = |i: &usize| items.get(*i).map_or(&[][..], |(_, cs)| &cs[..]);
        match *sort.read() {
            Sort::Alpha => {}
            Sort::AddedNewest => {
                rows.sort_by(|a, b| item_added(cs(b)).total_cmp(&item_added(cs(a))))
            }
            Sort::AddedOldest => {
                rows.sort_by(|a, b| item_added(cs(a)).total_cmp(&item_added(cs(b))))
            }
            Sort::NextDue => {
                rows.sort_by(|a, b| item_next_due(cs(a)).total_cmp(&item_next_due(cs(b))))
            }
        }
        rows
    });

    // The item's cards as they are in the store now, in place of the old
    // ones; an item no longer Active or Graduated leaves the list.
    let refresh_item = move |item: CardItem| {
        spawn(async move {
            let fresh = match get_cards_of(item).await {
                Ok(cs) => cs,
                Err(e) => {
                    warn!("list: re-reading {item:?} failed: {e}");
                    return;
                }
            };
            let fresh: Vec<SrsCard> = fresh
                .into_iter()
                .filter(|c| matches!(c.status, CardStatus::Active | CardStatus::Graduated))
                .collect();
            items.with_mut(|all| {
                if fresh.is_empty() {
                    all.retain(|(i, _)| *i != item);
                } else if let Some((_, cs)) = all.iter_mut().find(|(i, _)| *i == item) {
                    *cs = fresh;
                }
            });
        });
    };

    let on_delete = move |item: CardItem| {
        spawn(async move {
            let confirmed = crate::rt::confirm(&format!(
                "Delete this {noun} and its SRS progress? This can't be undone."
            ))
            .await;
            if !confirmed {
                return;
            }
            if let Err(e) = delete_card(item).await {
                warn!("delete_card({item:?}) failed: {e}");
                return;
            }
            schedule_sync();
            refresh_item(item);
        });
    };

    let on_reset = move |item: CardItem| {
        spawn(async move {
            let confirmed = crate::rt::confirm(&format!(
                "Reset this {noun}'s SRS progress? This can't be undone."
            ))
            .await;
            if !confirmed {
                return;
            }
            if let Err(e) = reset_card(item, now_ms()).await {
                warn!("reset_card({item:?}) failed: {e}");
                return;
            }
            schedule_sync();
            refresh_item(item);
        });
    };

    let on_demote = move |item: CardItem| {
        spawn(async move {
            let confirmed = crate::rt::confirm(&format!(
                "Move this {noun} back to Staged? Its SRS progress is reset."
            ))
            .await;
            if !confirmed {
                return;
            }
            if let Err(e) = demote_card(item, now_ms()).await {
                warn!("demote_card({item:?}) failed: {e}");
                return;
            }
            schedule_sync();
            refresh_item(item);
        });
    };

    let now = now_ms();
    let items = items.read();
    let filtered = filtered.read();
    let total = items.len();
    let is_graduated =
        |cs: &[SrsCard]| cs.iter().all(|c| matches!(c.status, CardStatus::Graduated));
    let graduated_count = items.iter().filter(|(_, cs)| is_graduated(cs)).count();
    let active_count = total - graduated_count;
    let filter_s = filter.read().trim().to_lowercase();
    let labels_r = labels.read();
    let state_f = *state_filter.read();
    let sort_by = *sort.read();
    let narrowed = !filter_s.is_empty() || state_f != Filter::All;
    // Due *reviews* (cards), as on the Review tab.
    let due_count = filtered
        .iter()
        .filter_map(|&i| items.get(i))
        .flat_map(|(_, cs)| cs)
        .filter(|c| matches!(c.status, CardStatus::Active) && c.due_ms <= now)
        .count();
    let visible = filtered.len();
    let more = visible.saturating_sub(*shown_max.read());
    let open_item = *open.read();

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

            if !grammar_tab {
                div { class: "toolbar",
                    input {
                        r#type: "search",
                        placeholder: "Filter by word, reading, or romaji…",
                        // No `value`: echoing it back breaks Japanese IME composition on
                        // Android (see the lookup search box). The filter starts empty.
                        oninput: move |e| {
                            filter.set(e.value());
                        },
                    }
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
            } else if grammar_tab && visible == 0 && !filter_s.is_empty() {
                div { class: "muted",
                    if state_f == Filter::All { "No matches in your list." } else { "No matches under this filter." }
                }
            } else if total == 0 {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::List, size: 44 } }
                    div { class: "headline", "No active cards yet" }
                    div { class: "helper", "Accept {noun}s from Staged to start reviewing." }
                }
            } else if visible == 0 {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Search, size: 44 } }
                    div { class: "headline", "No matches" }
                    if filter_s.is_empty() {
                        div { class: "helper", "No {noun}s match this filter." }
                    } else {
                        div { class: "helper", "Nothing here contains 「{filter_s}」." }
                    }
                }
            } else {
                div { class: "card word-list",
                    for (item, cs) in filtered.iter().take(*shown_max.read()).filter_map(|&i| items.get(i).cloned()) {
                        {
                            let (label, reading) = labels_r
                                .get(&item)
                                .map(|l| (l.head.clone(), l.reading.clone()))
                                .unwrap_or_else(|| (format!("({})", item.key()), String::new()));
                            let show_reading = !reading.is_empty() && reading != label;
                            // Found by another spelling or the meaning only:
                            // show it.
                            let row_label = labels_r.get(&item);
                            let found_by = row_label.and_then(|l| l.find(&PreparedQuery::new(&filter_s)));
                            let also = found_by.and_then(FoundBy::form);
                            let meaning = row_label
                                .and_then(|l| l.point.as_ref())
                                .filter(|_| found_by == Some(FoundBy::Meaning))
                                .map(|p| p.meaning.clone());
                            let row_class = if open_item == Some(item) { "word-item open" } else { "word-item" };
                            rsx! {
                                div { key: "{item.key()}", class: "{row_class}",
                                    onclick: move |_| {
                                        let next = if open_item == Some(item) { None } else { Some(item) };
                                        open.set(next);
                                    },
                                    div { class: "wi-word",
                                        span { class: "wi-head", "{label}" }
                                        if show_reading {
                                            span { class: "wi-reading", "{reading}" }
                                        }
                                        if let Some(form) = also {
                                            span { class: "wi-reading", "also " span { lang: "ja", "{form}" } }
                                        }
                                        if let Some(m) = meaning {
                                            span { class: "wi-reading", "{m}" }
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
                                            onclick: move |e| { e.stop_propagation(); on_demote(item) },
                                            "Back to Staged"
                                        }
                                        button { class: "outline",
                                            onclick: move |e| { e.stop_propagation(); on_reset(item) },
                                            "Reset"
                                        }
                                        button { class: "danger",
                                            onclick: move |e| { e.stop_propagation(); on_delete(item) },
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
            if grammar_tab && visible == 0 && state_f == Filter::All && !filter_s.is_empty() && !*loading.read() {
                ElsewhereResults {
                    filter: filter_s.clone(),
                    on_deck_change: move |()| reload(),
                }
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
