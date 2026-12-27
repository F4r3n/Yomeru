//! Grammar → Coverage: the grammar of a JLPT level, in study order (Bunpro's), or of Kansai
//! dialect or slang, to pick from: a row per point with its place in the
//! deck, the point's full card on a tap, and "Add next 3" for the first
//! points not in the deck yet.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use futures_util::future::join_all;

use crate::app::Route;
use crate::dict::{grammar_by_seq, grammar_level};
use crate::grammar::{GrammarEntry, GrammarSummary, Jlpt, Variety};
use crate::idb::{get_all_cards, put_cards};
use crate::romaji::PreparedQuery;
use crate::routes::kanji_coverage::{BandBar, BandCell, CoverageSummary, Progress, counts};
use crate::routes::lookup::{back_on_lookup, search_on_open};
use crate::routes::lookup_grammar::GrammarEntryCard;
use crate::srs::now_ms;
use crate::sync::{schedule_sync, use_reload_on_sync};
use crate::types::{CardDirection, CardItem, CardStatus, SrsCard};

/// Points "Add next" stages at once.
const ADD_NEXT: usize = 3;

/// A tab of the page: a level's standard grammar, or a variety's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Tab {
    Level(Jlpt),
    Variety(Variety),
}

impl Tab {
    /// Every tab, in the bar's order: the levels, then the registers.
    pub(crate) const ALL: [Tab; 7] = [
        Tab::Level(Jlpt::N5),
        Tab::Level(Jlpt::N4),
        Tab::Level(Jlpt::N3),
        Tab::Level(Jlpt::N2),
        Tab::Level(Jlpt::N1),
        Tab::Variety(Variety::Kansai),
        Tab::Variety(Variety::Slang),
    ];

    pub(crate) fn holds(self, p: &GrammarSummary) -> bool {
        match self {
            Tab::Level(l) => p.variety.is_none() && p.jlpt == l,
            Tab::Variety(r) => p.variety == Some(r),
        }
    }

    fn title(self) -> String {
        match self {
            Tab::Level(l) => format!("JLPT {l} grammar, in study order"),
            Tab::Variety(Variety::Kansai) => "Kansai dialect, in study order".to_owned(),
            Tab::Variety(Variety::Slang) => "Slang and rough speech, in study order".to_owned(),
        }
    }
}

impl std::fmt::Display for Tab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Tab::Level(l) => l.fmt(f),
            Tab::Variety(r) => r.fmt(f),
        }
    }
}

/// The tab shown, kept for a trip to the word search and back. The Grammar
/// review's empty state sets it to N5 before coming here.
pub(crate) static LEVEL: GlobalSignal<Tab> = Signal::global(|| Tab::Level(Jlpt::N5));
/// The rows open, by `seq`, also kept for that trip.
static OPEN: GlobalSignal<HashSet<u32>> = Signal::global(HashSet::new);

/// Every grammar point in the deck, by `seq`: its recognition card's
/// status, which the production card's follows.
#[derive(Default)]
struct Deck {
    status: HashMap<u32, CardStatus>,
    /// Stage of the points past staging.
    progress: HashMap<u32, Progress>,
}

async fn deck_states() -> Result<Deck, String> {
    let mut d = Deck::default();
    for c in get_all_cards().await? {
        let CardItem::Grammar(seq) = c.item else {
            continue;
        };
        if c.direction != CardDirection::Recognition {
            continue;
        }
        if !matches!(c.status, CardStatus::Staging) {
            d.progress.insert(seq, Progress::of(&c));
        }
        d.status.insert(seq, c.status);
    }
    Ok(d)
}

/// Whether `p` matches the filter `q`: its pattern or reading, also typed
/// in romaji ("desu" finds です), or its English meaning.
fn matches(p: &GrammarSummary, q: &PreparedQuery<'_>) -> bool {
    // A kana pattern has no reading of its own: it is its reading.
    let reading = if p.reading.is_empty() {
        &p.pattern
    } else {
        &p.reading
    };
    q.is_empty() || q.matches(&p.pattern, reading) || q.matches(&p.meaning.to_lowercase(), "")
}

/// The other spelling of `p` that `q` finds, when it finds nothing else of it.
fn matched_form(p: &GrammarSummary, q: &PreparedQuery<'_>) -> Option<String> {
    if matches(p, q) {
        return None;
    }
    q.find_form(&p.forms).map(str::to_owned)
}

/// A row of the list.
struct Row {
    /// The point's place in its tab's study order, from 1.
    n: usize,
    point: GrammarSummary,
    /// The other spelling the filter found it by.
    also: Option<String>,
    status: Option<CardStatus>,
}

#[component]
pub fn GrammarCoverage() -> Element {
    let tab = *LEVEL.read();
    // Every point, level by level in study order, loaded once: a search
    // looks in all of them.
    let mut points = use_signal(Vec::<GrammarSummary>::new);
    let mut deck = use_signal(Deck::default);
    let mut loading = use_signal(|| true);
    let mut err = use_signal(|| Option::<String>::None);
    let mut filter = use_signal(String::new);
    let mut hide_in_deck = use_signal(|| false);
    let mut adding = use_signal(|| false);
    // The full entries the open rows show, by `seq`.
    let mut full = use_signal(HashMap::<u32, GrammarEntry>::new);

    let reload_deck = move || async move {
        match deck_states().await {
            Ok(d) => deck.set(d),
            Err(e) => warn!("grammar coverage: reading the deck failed: {e}"),
        }
    };
    use_reload_on_sync(move || {
        spawn(reload_deck());
    });

    use_hook(move || {
        spawn(async move {
            let mut all = Vec::new();
            for points in join_all(Jlpt::ALL.map(grammar_level)).await {
                match points {
                    Ok(p) => all.extend(p),
                    Err(e) => {
                        err.set(Some(e));
                        break;
                    }
                }
            }
            points.set(all);
            reload_deck().await;
            // Rows left open by a trip to the lookup show their entries again.
            let seqs: Vec<u32> = OPEN.peek().iter().copied().collect();
            match grammar_by_seq(&seqs).await {
                Ok(found) => {
                    let mut f = full.write();
                    for (seq, e) in seqs.into_iter().zip(found) {
                        if let Some(e) = e {
                            f.insert(seq, e);
                        }
                    }
                }
                Err(e) => warn!("grammar coverage: reloading the open points failed: {e}"),
            }
            loading.set(false);
        });
    });

    let toggle = move |seq: u32| {
        let was_open = OPEN.read().contains(&seq);
        if was_open {
            OPEN.write().remove(&seq);
            return;
        }
        OPEN.write().insert(seq);
        if full.read().contains_key(&seq) {
            return;
        }
        spawn(async move {
            match grammar_by_seq(&[seq]).await {
                Ok(found) => {
                    if let Some(Some(e)) = found.into_iter().next() {
                        full.write().insert(seq, e);
                    }
                }
                Err(e) => warn!("grammar coverage: loading point {seq} failed: {e}"),
            }
        });
    };

    let next: Vec<u32> = {
        let d = deck.read();
        points
            .read()
            .iter()
            .filter(|p| tab.holds(p) && !d.status.contains_key(&p.seq))
            .take(ADD_NEXT)
            .map(|p| p.seq)
            .collect()
    };
    let on_add_next = {
        let next = next.clone();
        move |_| {
            if *adding.peek() || next.is_empty() {
                return;
            }
            adding.set(true);
            let next = next.clone();
            spawn(async move {
                let now = now_ms();
                let cards: Vec<SrsCard> = next
                    .iter()
                    .flat_map(|&seq| SrsCard::new_cards(CardItem::Grammar(seq), now))
                    .collect();
                match put_cards(&cards).await {
                    Ok(()) => schedule_sync(),
                    Err(e) => warn!("grammar coverage: adding the next points failed: {e}"),
                }
                reload_deck().await;
                adding.set(false);
            });
        }
    };

    let nav = use_navigator();
    let on_search = EventHandler::new(move |term: String| {
        search_on_open(term);
        back_on_lookup(Route::GrammarCoverage {}, "Grammar coverage");
        nav.push(Route::Lookup {});
    });
    let on_deck_change = EventHandler::new(move |()| {
        spawn(reload_deck());
    });

    let q = filter.read().trim().to_lowercase();
    let query = PreparedQuery::new(&q);
    let hide = *hide_in_deck.read();
    // A search looks in every tab; otherwise the tab picked is listed.
    let searching = !query.is_empty();
    let all = points.read();
    let d = deck.read();
    let total = all.iter().filter(|p| tab.holds(p)).count();
    let tab_counts: Vec<_> = Tab::ALL
        .iter()
        .map(|t| {
            let seqs: Vec<u32> = all.iter().filter(|p| t.holds(p)).map(|p| p.seq).collect();
            counts(&seqs, &d.progress)
        })
        .collect();
    let active = Tab::ALL.iter().position(|&t| t == tab).unwrap_or(0);
    let c = tab_counts.get(active).copied().unwrap_or_default();
    let shown: Vec<Row> = Tab::ALL
        .iter()
        .filter(|&&t| searching || t == tab)
        .flat_map(|&t| {
            all.iter()
                .filter(move |p| t.holds(p))
                .enumerate()
                .map(|(i, p)| (i + 1, p))
        })
        .filter_map(|(n, p)| {
            let also = matched_form(p, &query);
            (also.is_some() || matches(p, &query)).then(|| Row {
                n,
                point: p.clone(),
                also,
                status: d.status.get(&p.seq).copied(),
            })
        })
        .filter(|r| !(hide && r.status.is_some()))
        .collect();
    drop(all);
    drop(d);
    let opened = OPEN.read();
    let entries = full.read();

    rsx! {
        div {
            div { class: "coverage grammar-list-head",
                BandBar {
                    cells: Tab::ALL
                        .iter()
                        .zip(&tab_counts)
                        .map(|(t, &gc)| BandCell {
                            tick: t.to_string(),
                            title: format!("{t}: {}/{} mature", gc.mature, gc.total),
                            counts: gc,
                        })
                        .collect(),
                    active,
                    onselect: move |i: usize| {
                        if let Some(&t) = Tab::ALL.get(i) {
                            *LEVEL.write() = t;
                        }
                        OPEN.write().clear();
                    },
                }
                if searching {
                    span { class: "muted grammar-list-progress", "Searching every level" }
                } else if !*loading.read() && total > 0 {
                    CoverageSummary { title: tab.title(), counts: c }
                }
            }
            div { class: "toolbar",
                input {
                    r#type: "search",
                    placeholder: "Filter by pattern, romaji or meaning…",
                    // No `value`: echoing it back breaks Japanese IME
                    // composition on Android (see the lookup search box).
                    oninput: move |e| filter.set(e.value()),
                }
                label { class: "grammar-list-hide",
                    input {
                        r#type: "checkbox",
                        checked: hide,
                        onchange: move |e| hide_in_deck.set(e.checked()),
                    }
                    "Hide those in my deck"
                }
                if !searching {
                button {
                    class: "primary",
                    disabled: next.is_empty() || *adding.read(),
                    title: "Stage the first points of this list that aren't in your deck yet",
                    onclick: on_add_next,
                    if next.is_empty() { "All in your deck" } else { "+ Add next {next.len()}" }
                }
                }
            }
            if *loading.read() {
                div { class: "loading", "Loading…" }
            } else if let Some(e) = err.read().clone() {
                div { class: "card error", "Couldn't load the grammar list: {e}" }
            } else if shown.is_empty() {
                div { class: "empty-state",
                    div { class: "helper",
                        if searching || total > 0 { "Nothing matches." } else { "No grammar points here yet." }
                    }
                }
            } else {
                div { class: "grammar-list",
                    for Row { n, point: p, also, status } in shown {
                        div { key: "{p.seq}", class: "grammar-list-item",
                            div {
                                class: "word-row grammar-list-row clickable",
                                onclick: move |_| toggle(p.seq),
                                span { class: "n", "{n}" }
                                if searching {
                                    span { class: "freq-badge", "{p.badge()}" }
                                }
                                span { class: "w", lang: "ja", "{p.pattern}" }
                                if !p.reading.is_empty() {
                                    span { class: "r", lang: "ja", "{p.reading}" }
                                }
                                if let Some(form) = also {
                                    span { class: "r", "also " span { lang: "ja", "{form}" } }
                                }
                                span { class: "g", "{p.meaning}" }
                                match status {
                                    Some(CardStatus::Staging) => rsx! { span { class: "badge staging", "Staged" } },
                                    Some(CardStatus::Graduated) => rsx! { span { class: "badge active", "Graduated" } },
                                    Some(CardStatus::Known) => rsx! { span { class: "badge mature", "Known" } },
                                    Some(_) => rsx! { span { class: "badge active", "In deck" } },
                                    None => rsx! {},
                                }
                            }
                            if opened.contains(&p.seq) {
                                if let Some(entry) = entries.get(&p.seq).cloned() {
                                    GrammarEntryCard { entry, on_search: Some(on_search), on_deck_change: Some(on_deck_change) }
                                } else {
                                    div { class: "loading", "Loading…" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
