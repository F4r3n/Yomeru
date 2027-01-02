//! Words → Staged and Grammar → Staged: the staged words or grammar points,
//! highest priority first, to accept into review or reject.

use std::collections::{HashMap, HashSet};

use crate::components::{PAGE, ShowMore, pos_list};
use crate::dict::{WordLabel, grammar_by_seq, lookup_by_sequence, word_labels};
use crate::grammar::GrammarEntry;
use crate::icons::{Icon, IconName};
use crate::idb::{delete_card, ensure_grammar_production_cards, get_staging_cards, promote_card};
use crate::romaji::PreparedQuery;
use crate::routes::grammar_search::{ElsewhereResults, FoundBy, SEARCH, Searched};
use crate::sync::{deck_changed, schedule_sync, use_reload_on_sync};
use crate::types::{CardItem, CardKind, SrsCard};
use dioxus::prelude::*;

/// The staged cards of `kind`, words or grammar; staged kanji have their own
/// list ([`super::new_kanji`]).
#[component]
pub fn StagedTab(kind: CardKind) -> Element {
    let grammar_tab = kind == CardKind::Grammar;
    let mut cards = use_signal(Vec::<SrsCard>::new);
    // What each staged word's row shows; the full entry is only fetched
    // when the row is opened (see `EntryDetail`).
    let mut labels = use_signal(HashMap::<CardItem, WordLabel>::new);
    // Staged grammar points.
    let mut points = use_signal(HashMap::<CardItem, GrammarEntry>::new);
    let mut expanded = use_signal(HashSet::<CardItem>::new);
    let mut loading = use_signal(|| true);
    let mut err = use_signal(|| Option::<String>::None);
    let own_filter = use_signal(String::new);
    // Grammar's search box is above its tabs, and shared by them.
    let mut filter = if grammar_tab {
        SEARCH.resolve()
    } else {
        own_filter
    };
    let mut shown_max = use_signal(|| PAGE);
    use_effect(move || {
        let _ = filter.read();
        shown_max.set(PAGE);
    });
    // Generation of the last reload started / last reload whose result was
    // applied. A reload only applies its result if no newer one started in
    // the meantime, so overlapping reloads can't resurrect stale data.
    // Read with `peek` only: these must never trigger a re-render.
    let load_gen = use_signal(|| 0u64);
    let applied_gen = use_signal(|| 0u64);

    let reload = move || {
        let mut load_gen = load_gen;
        let mut applied_gen = applied_gen;
        let my_gen = *load_gen.peek() + 1;
        load_gen.set(my_gen);
        spawn(async move {
            // Grammar points from before production cards stage theirs here.
            if grammar_tab {
                match ensure_grammar_production_cards().await {
                    Ok(0) => {}
                    Ok(_) => deck_changed(),
                    Err(e) => warn!("ensure_grammar_production_cards failed: {e}"),
                }
            }
            let result = get_staging_cards().await;
            let result = match result {
                Ok(c) => {
                    let deduped: Vec<SrsCard> = unique_by_item(c)
                        .into_iter()
                        .filter(|c| c.kind() == kind)
                        .collect();
                    let seqs: Vec<u32> = deduped.iter().filter_map(SrsCard::word_seq).collect();
                    let grammar_seqs: Vec<u32> =
                        deduped.iter().filter_map(SrsCard::grammar_seq).collect();
                    let found = match grammar_by_seq(&grammar_seqs).await {
                        Ok(v) => v,
                        Err(e) => {
                            warn!(
                                "grammar_by_seq({} staged cards) failed: {e}",
                                grammar_seqs.len()
                            );
                            Vec::new()
                        }
                    };
                    let grammar: HashMap<CardItem, GrammarEntry> = grammar_seqs
                        .into_iter()
                        .zip(found)
                        .filter_map(|(s, e)| Some((CardItem::Grammar(s), e?)))
                        .collect();
                    let looked_up = match word_labels(&seqs).await {
                        Ok(v) => v,
                        Err(e) => {
                            warn!("word_labels({} staged cards) failed: {e}", seqs.len());
                            HashMap::new()
                        }
                    };
                    let looked_up: HashMap<CardItem, WordLabel> = looked_up
                        .into_iter()
                        .map(|(s, l)| (CardItem::Word(s), l))
                        .collect();
                    Ok((deduped, looked_up, grammar))
                }
                Err(e) => Err(e),
            };
            if *load_gen.peek() != my_gen {
                return; // superseded by a newer reload
            }
            applied_gen.set(my_gen);
            match result {
                Ok((mut deduped, looked_up, grammar)) => {
                    // A grammar point that left the dictionary stays out of
                    // sight, its card kept (see the phase-4 doc).
                    deduped.retain(|c| !c.is_grammar() || grammar.contains_key(&c.item));
                    labels.set(looked_up);
                    points.set(grammar);
                    cards.set(deduped);
                    err.set(None);
                }
                Err(e) => err.set(Some(e)),
            }
            loading.set(false);
        });
    };

    // Reload on mount and whenever a sync lands.
    use_reload_on_sync(reload);

    // Drop a promoted/rejected card from the local list instead of
    // re-fetching everything. If a reload is still in flight it may have read
    // the store before our write, so restart it to get a fresh snapshot.
    let remove_local = move |seq: CardItem| {
        let (mut cards, mut labels, mut points, mut expanded) = (cards, labels, points, expanded);
        cards.with_mut(|c| c.retain(|c| c.item != seq));
        labels.with_mut(|m| {
            m.remove(&seq);
        });
        points.with_mut(|m| {
            m.remove(&seq);
        });
        expanded.with_mut(|s| {
            s.remove(&seq);
        });
        if *load_gen.peek() != *applied_gen.peek() {
            reload();
        }
    };

    let promote_one = move |seq: CardItem| {
        spawn(async move {
            if let Err(e) = promote_card(seq).await {
                warn!("promote_card({seq:?}) failed: {e}");
                return;
            }
            schedule_sync();
            remove_local(seq);
        });
    };

    let reject_one = move |seq: CardItem| {
        spawn(async move {
            if let Err(e) = delete_card(seq).await {
                warn!("delete_card({seq:?}) failed: {e}");
                return;
            }
            schedule_sync();
            remove_local(seq);
        });
    };

    let cards_r = cards.read();
    let labels_r = labels.read();
    let points_r = points.read();
    let count = cards_r.len();
    let filter_s = filter.read().trim().to_lowercase();
    let query = PreparedQuery::new(&filter_s);
    let filtered: Vec<&SrsCard> = cards_r
        .iter()
        .filter(|c| {
            query.is_empty()
                || labels_r
                    .get(&c.item)
                    .is_some_and(|l| query.matches(&l.headword, &l.reading))
                || points_r
                    .get(&c.item)
                    .is_some_and(|p| Searched::from(p).find(&query).is_some())
        })
        .collect();

    rsx! {
        div {
            if count > 0 && !grammar_tab {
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

            if *loading.read() {
                div { class: "loading", "Loading…" }
            } else if let Some(e) = err.read().clone() {
                div { class: "card error", "Failed: {e}" }
            } else if grammar_tab && filtered.is_empty() && !filter_s.is_empty() {
                div { class: "muted", "No staged matches." }
            } else if cards_r.is_empty() {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Sparkles, size: 44 } }
                    div { class: "headline",
                        if grammar_tab { "No staged grammar" } else { "No staged words" }
                    }
                    div { class: "helper",
                        if grammar_tab {
                            "Add grammar points from Coverage or the Lookup tab to queue them here."
                        } else {
                            "Add words from the Lookup tab or Coverage to queue them here."
                        }
                    }
                }
            } else if filtered.is_empty() {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Search, size: 44 } }
                    div { class: "headline", "No matches" }
                    div { class: "helper", "Nothing staged contains 「{filter_s}」." }
                }
            } else {
                div { class: "col",
                    for card in filtered.iter().take(*shown_max.read()).copied() {
                        {
                            let seq = card.item;
                            let priority = card.priority;
                            let word = labels_r.get(&seq);
                            let point = points_r.get(&seq).cloned();
                            let label = word
                                .map(|w| w.headword.clone())
                                .or_else(|| point.as_ref().map(|p| p.name().to_owned()))
                                .unwrap_or_else(|| format!("({})", seq.key()));
                            let reading = word
                                .map(|w| w.reading.clone())
                                .or_else(|| point.as_ref().map(|p| p.reading.clone()))
                                .unwrap_or_default();
                            let show_reading = !reading.is_empty() && reading != label;
                            // Found by another spelling or the meaning only:
                            // show it.
                            let found_by = point.as_ref().and_then(|p| Searched::from(p).find(&query));
                            let also = found_by.and_then(FoundBy::form);
                            let meaning = point
                                .as_ref()
                                .filter(|_| found_by == Some(FoundBy::Meaning))
                                .map(|p| p.meaning.clone());
                            let freq = word
                                .and_then(WordLabel::frequency_label)
                                .map(str::to_string)
                                .or_else(|| point.as_ref().map(|p| p.badge().to_string()));
                            let is_open = expanded.read().contains(&seq);
                            let item_class = if is_open { "card staged-item open" } else { "card staged-item" };
                            rsx! {
                                // Tap toggles the meaning; on phones it also
                                // reveals Accept/Reject (see .staged-item CSS).
                                div { class: "{item_class}",
                                    onclick: move |_| {
                                        expanded.with_mut(|s| if !s.remove(&seq) { s.insert(seq); });
                                    },
                                    div { class: "si-head",
                                        div { class: "headword", "{label}" }
                                        if show_reading {
                                            div { class: "reading", "{reading}" }
                                        }
                                        if let Some(form) = also {
                                            div { class: "reading", "also " span { lang: "ja", "{form}" } }
                                        }
                                        if let Some(m) = meaning.filter(|_| !is_open) {
                                            div { class: "reading", "{m}" }
                                        }
                                        if let Some(f) = freq {
                                            span { class: "freq-badge", "{f}" }
                                        }
                                        if priority > 0 {
                                            span { class: "freq-badge", "★ {priority}" }
                                        }
                                    }
                                    div { class: "si-actions",
                                        button {
                                            class: "success",
                                            onclick: move |e| { e.stop_propagation(); (promote_one)(seq) },
                                            "Accept"
                                        }
                                        button {
                                            class: "danger",
                                            onclick: move |e| { e.stop_propagation(); (reject_one)(seq) },
                                            "Reject"
                                        }
                                    }
                                    if is_open && let CardItem::Word(s) = seq && word.is_some() {
                                        EntryDetail { seq: s }
                                    }
                                    if is_open && let Some(p) = point {
                                        // Its forms and words are tappable:
                                        // a tap inside must not close the row.
                                        div { class: "entry-detail",
                                            onclick: move |e| e.stop_propagation(),
                                            div { class: "gloss", "{p.meaning}" }
                                            super::lookup_grammar::GrammarExplanation { entry: p.clone() }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ShowMore {
                    more: filtered.len().saturating_sub(*shown_max.read()),
                    onclick: move |_| shown_max += PAGE,
                }
            }
            if grammar_tab && filtered.is_empty() && !filter_s.is_empty() && !*loading.read() {
                ElsewhereResults {
                    filter: filter_s.clone(),
                    on_deck_change: move |()| reload(),
                }
            }
        }
    }
}

/// The senses/glosses of a staged entry, revealed inline so the user can see
/// what the word means before promoting it into the SRS queue. Fetched on
/// opening: the list itself only has labels.
#[component]
fn EntryDetail(seq: u32) -> Element {
    let entry = use_resource(move || async move {
        lookup_by_sequence(&[seq])
            .await
            .map(|mut found| found.pop().flatten())
    });
    let entry = match &*entry.read() {
        None => return rsx! { div { class: "entry-detail loading", "Loading…" } },
        Some(Err(e)) => {
            return rsx! { div { class: "entry-detail error", "Couldn't load the meaning: {e}" } };
        }
        Some(Ok(None)) => return rsx! {},
        Some(Ok(Some(e))) => e.clone(),
    };
    let sense_count = entry.senses.len();
    rsx! {
        div { class: "entry-detail",
            for (si, sense) in entry.senses.iter().enumerate() {
                {
                    let needs_divider = si > 0;
                    rsx! {
                        if needs_divider {
                            hr { class: "divider" }
                        }
                        div {
                            if !sense.pos.is_empty() {
                                div { class: "pos", "{pos_list(&sense.pos)}" }
                            }
                            for gloss in sense.glosses.iter() {
                                div { class: "gloss",
                                    if sense_count > 1 {
                                        span { class: "muted", style: "margin-right: var(--space-1);", "{si + 1}." }
                                    }
                                    "{gloss.text}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn unique_by_item(mut cards: Vec<SrsCard>) -> Vec<SrsCard> {
    let mut seen = HashSet::with_capacity(cards.len());
    cards.retain(|c| seen.insert(c.item));
    cards
}
