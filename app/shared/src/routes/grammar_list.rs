//! The grammar of a JLPT level, in study order (Bunpro's), to pick from:
//! a row per point with its place in the deck, the point's full card on a
//! tap, and "Add next 3" for the first points not in the deck yet.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;

use crate::app::Route;
use crate::dict::{grammar_by_seq, grammar_level};
use crate::grammar::{GrammarEntry, GrammarSummary, Jlpt};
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

/// The level shown, kept for a trip to the word search and back. The Grammar
/// review's empty state sets it to N5 before coming here.
pub(crate) static LEVEL: GlobalSignal<Jlpt> = Signal::global(|| Jlpt::N5);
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

/// A row of the list.
struct Row {
    level: Jlpt,
    /// The point's place in its level's study order, from 1.
    n: usize,
    point: GrammarSummary,
    status: Option<CardStatus>,
}

#[component]
pub fn GrammarListPage() -> Element {
    let level = *LEVEL.read();
    // Every level's points, loaded once: a search looks in all of them.
    let mut points = use_signal(HashMap::<Jlpt, Vec<GrammarSummary>>::new);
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
            Err(e) => warn!("grammar list: reading the deck failed: {e}"),
        }
    };
    use_reload_on_sync(move || {
        spawn(reload_deck());
    });

    use_hook(move || {
        spawn(async move {
            let mut all = HashMap::new();
            for l in Jlpt::ALL {
                match grammar_level(l).await {
                    Ok(p) => {
                        all.insert(l, p);
                    }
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
                Err(e) => warn!("grammar list: reloading the open points failed: {e}"),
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
                Err(e) => warn!("grammar list: loading point {seq} failed: {e}"),
            }
        });
    };

    let next: Vec<u32> = {
        let d = deck.read();
        points
            .read()
            .get(&level)
            .into_iter()
            .flatten()
            .filter(|p| !d.status.contains_key(&p.seq))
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
                    Err(e) => warn!("grammar list: adding the next points failed: {e}"),
                }
                reload_deck().await;
                adding.set(false);
            });
        }
    };

    let nav = use_navigator();
    let on_search = EventHandler::new(move |term: String| {
        search_on_open(term);
        back_on_lookup(Route::GrammarList {}, "Grammar");
        nav.push(Route::Lookup {});
    });
    let on_deck_change = EventHandler::new(move |()| {
        spawn(reload_deck());
    });

    let q = filter.read().trim().to_lowercase();
    let query = PreparedQuery::new(&q);
    let hide = *hide_in_deck.read();
    // A search looks in every level; otherwise the level picked is listed.
    let searching = !query.is_empty();
    let all = points.read();
    let d = deck.read();
    let this_level = all.get(&level).map(Vec::as_slice).unwrap_or_default();
    let total = this_level.len();
    let level_counts: Vec<_> = Jlpt::ALL
        .iter()
        .map(|l| {
            let seqs: Vec<u32> = all.get(l).into_iter().flatten().map(|p| p.seq).collect();
            counts(&seqs, &d.progress)
        })
        .collect();
    let c = level_counts
        .get(Jlpt::ALL.iter().position(|&l| l == level).unwrap_or(0))
        .copied()
        .unwrap_or_default();
    let shown: Vec<Row> = Jlpt::ALL
        .iter()
        .filter(|&&l| searching || l == level)
        .flat_map(|l| {
            all.get(l)
                .into_iter()
                .flatten()
                .enumerate()
                .map(move |(i, p)| (*l, i + 1, p))
        })
        .filter(|(_, _, p)| matches(p, &query))
        .map(|(l, n, p)| Row {
            level: l,
            n,
            point: p.clone(),
            status: d.status.get(&p.seq).copied(),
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
                    cells: Jlpt::ALL
                        .iter()
                        .zip(&level_counts)
                        .map(|(l, &gc)| BandCell {
                            tick: l.to_string(),
                            title: format!("{l}: {}/{} mature", gc.mature, gc.total),
                            counts: gc,
                        })
                        .collect(),
                    active: Jlpt::ALL.iter().position(|&l| l == level).unwrap_or(0),
                    onselect: move |i: usize| {
                        if let Some(&l) = Jlpt::ALL.get(i) {
                            *LEVEL.write() = l;
                        }
                        OPEN.write().clear();
                    },
                }
                if searching {
                    span { class: "muted grammar-list-progress", "Searching every level" }
                } else if !*loading.read() && total > 0 {
                    CoverageSummary { title: format!("JLPT {level} grammar, in study order"), counts: c }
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
                    title: "Stage the first points of this level that aren't in your deck yet",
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
                        if searching || total > 0 { "Nothing matches." } else { "No grammar points at this level yet." }
                    }
                }
            } else {
                div { class: "grammar-list",
                    for Row { level: l, n, point: p, status } in shown {
                        div { key: "{p.seq}", class: "grammar-list-item",
                            div {
                                class: "word-row grammar-list-row clickable",
                                onclick: move |_| toggle(p.seq),
                                span { class: "n", "{n}" }
                                if searching {
                                    span { class: "freq-badge", "{l}" }
                                }
                                span { class: "w", lang: "ja", "{p.pattern}" }
                                if !p.reading.is_empty() {
                                    span { class: "r", lang: "ja", "{p.reading}" }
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
