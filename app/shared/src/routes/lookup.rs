use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use jmdict_types::WordEntry;

use crate::app::Route;
use crate::components::{EntryCard, example_parts};
use crate::dict::{self, examples_for, kanji_for, primary_headword};
use crate::example_words::TappableExample;
use crate::grammar::GrammarEntry;
use crate::icons::{Icon, IconName};
use crate::idb::{bump_priority, get_cards_of, get_cards_of_each, put_cards, reset_card};
use crate::platform::WordSearch;
use crate::romaji::{hiragana_to_katakana, is_romaji, romaji_to_hiragana};
use crate::routes::lookup_grammar::GrammarResults;
use crate::routes::sentence::BreakDownButton;
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardItem, CardStatus, SrsCard};

const HISTORY_KEY: &str = "lookup_history";

/// The search box's text, kept while the user goes to another page and comes
/// back, like the Sentence tab's.
static QUERY: GlobalSignal<String> = Signal::global(String::new);

/// A word another page wants searched as the lookup page opens (the
/// kanji finder's tray). Taken once, on mount. A process-wide static, not a
/// thread-local: on Android, Dioxus runs the app from more than one thread,
/// so the page that sets it and the one that takes it may not share one.
static SEARCH_ON_OPEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Have the next lookup page that opens search `word`.
pub fn search_on_open(word: String) {
    *SEARCH_ON_OPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(word);
}

/// Where the next lookup page's back link goes, and its label. A Mutex for
/// the same reason as [`SEARCH_ON_OPEN`].
static BACK_ON_OPEN: std::sync::Mutex<Option<(Route, &'static str)>> = std::sync::Mutex::new(None);

/// Give the next lookup page that opens a "Back to `label`" link to `route`.
pub fn back_on_lookup(route: Route, label: &'static str) {
    *BACK_ON_OPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((route, label));
}
const HISTORY_MAX: usize = 10;
/// Grammar points shown for one search.
const GRAMMAR_MAX: u8 = 10;
/// Words a search shows.
const RESULTS_MAX: u8 = 30;

/// Word tiers on the results: spelled as typed, a conjugation of it, or
/// starting with it.
const TIER_EXACT: u8 = 0;
const TIER_CONJUGATED: u8 = 1;
const TIER_PREFIX: u8 = 2;

#[derive(Clone, Copy, PartialEq)]
enum ExtraTab {
    Kanji,
    Examples,
}

/// Shared lookup state across the list and the (currently empty) child
/// route components. Currently just `card_status` so `+ Add` from the
/// expansion panel can flip the badge on the result card too. Keyed by
/// JMdict ent_seq so kanji-vs-kana display swaps don't desync the badge.
#[derive(Clone, Copy)]
struct LookupShared {
    card_status: Signal<HashMap<u32, CardStatus>>,
}

// ── helpers ──────────────────────────────────────────────────────────

fn load_history() -> Vec<String> {
    crate::rt::kv_get::<Vec<String>>(HISTORY_KEY).unwrap_or_default()
}

/// Flattens per-spelling result lists, keeping the first occurrence of each
/// JMdict entry.
fn dedup_by_sequence(lists: Vec<Vec<WordEntry>>) -> Vec<WordEntry> {
    let mut seen = HashSet::new();
    lists
        .into_iter()
        .flatten()
        .filter(|e| seen.insert(e.sequence))
        .collect()
}

/// Whether an entry can be the dictionary form of an inflected word. The
/// deinflector only swaps suffixes and knows nothing about word classes, so
/// its candidates can land on unrelated nouns; a search list shows every
/// hit, so those are dropped here.
fn is_inflectable(e: &WordEntry) -> bool {
    use jmdict_types::PartOfSpeech as P;
    e.senses.iter().flat_map(|s| &s.pos).any(|p| {
        matches!(
            p,
            P::Adjective
                | P::AuxiliaryAdjective
                | P::AuxiliaryVerb
                | P::VerbIchidan
                | P::VerbIchidanS
                | P::VerbGodanBu
                | P::VerbGodanGu
                | P::VerbGodanKu
                | P::VerbGodanKuS
                | P::VerbGodanMu
                | P::VerbGodanNu
                | P::VerbGodanRu
                | P::VerbGodanRuIrr
                | P::VerbGodanSu
                | P::VerbGodanTsu
                | P::VerbGodanU
                | P::VerbGodanUS
                | P::VerbGodanUru
                | P::VerbGodanAru
                | P::VerbSuru
                | P::VerbSuruS
                | P::VerbSuruC
                | P::VerbKuru
                | P::VerbNu
                | P::VerbRu
                | P::VerbUnclassified
        )
    })
}

/// Dictionary-form candidates for `targets` (the inputs themselves
/// excluded). The deinflector's する→"" rule takes 勉強した down to the
/// `vs` noun 勉強.
fn push_history(mut h: Vec<String>, term: &str) -> Vec<String> {
    h.retain(|x| x != term);
    h.insert(0, term.to_owned());
    h.truncate(HISTORY_MAX);
    let _ = crate::rt::kv_set(HISTORY_KEY, &h);
    h
}

/// Handles the two non-destructive "Add" outcomes: create fresh staging
/// cards for a word not yet in the list, or bump the priority of one
/// already staged. Never called when the word is `Active` or `Graduated` —
/// that's `on_reset`'s job instead.
pub(crate) async fn add_or_bump(
    sequence: u32,
    mut card_status: Signal<HashMap<u32, CardStatus>>,
    mut card_priority: Signal<HashMap<u32, u32>>,
) {
    let item = CardItem::Word(sequence);
    let existing = match get_cards_of(item).await {
        Ok(e) => e,
        Err(e) => {
            warn!("get_cards_of(word {sequence}) failed: {e}");
            return;
        }
    };
    if existing.is_empty() {
        let now = now_ms();
        let cards = SrsCard::new_cards(item, now);
        if let Err(e) = put_cards(&cards).await {
            warn!("put_cards(seq={sequence}) on add failed: {e}");
            return;
        }
        schedule_sync();
        card_priority.with_mut(|m| {
            m.insert(sequence, 0);
        });
    } else if !existing.iter().any(|c| {
        matches!(
            c.status,
            CardStatus::Active | CardStatus::Graduated | CardStatus::Known
        )
    }) {
        if let Err(e) = bump_priority(item).await {
            warn!("bump_priority(seq={sequence}) failed: {e}");
            return;
        }
        schedule_sync();
        // Re-fetch rather than compute locally so the displayed value always
        // matches what `bump_priority`'s cap actually wrote.
        let refreshed = get_cards_of(item).await.unwrap_or_default();
        if let Some(p) = refreshed.iter().map(|c| c.priority).max() {
            card_priority.with_mut(|m| {
                m.insert(sequence, p);
            });
        }
    }
    card_status.with_mut(|m| {
        m.insert(sequence, CardStatus::Staging);
    });
}

pub(crate) fn status_of(cards: &[SrsCard]) -> Option<CardStatus> {
    if cards.iter().any(|c| matches!(c.status, CardStatus::Active)) {
        Some(CardStatus::Active)
    } else if cards
        .iter()
        .any(|c| matches!(c.status, CardStatus::Graduated))
    {
        Some(CardStatus::Graduated)
    } else if cards.iter().any(|c| matches!(c.status, CardStatus::Known)) {
        Some(CardStatus::Known)
    } else if !cards.is_empty() {
        Some(CardStatus::Staging)
    } else {
        None
    }
}

// ── Layout (shared by /lookup and /lookup/:word) ─────────────────────
//
// Both routes render the same single-column list. The URL just tells the
// list which card to expand inline. Outlet renders nothing (child routes
// are no-ops) but it's wired up so the routes resolve correctly.

#[component]
pub fn LookupLayout() -> Element {
    let card_status = use_signal(HashMap::<u32, CardStatus>::new);
    use_context_provider(|| LookupShared { card_status });
    // Taken once: the link lasts while the lookup stays open.
    let back = use_hook(|| {
        BACK_ON_OPEN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    });
    let nav = use_navigator();
    rsx! {
        if let Some((route, label)) = back {
            button {
                class: "link lookup-back",
                onclick: move |_| {
                    nav.push(route.clone());
                },
                "‹ Back to {label}"
            }
        }
        LookupListPane {}
        Outlet::<Route> {}
    }
}

#[component]
pub fn LookupEmpty() -> Element {
    rsx! { Fragment {} }
}

#[component]
pub fn LookupDetailPane(word: String) -> Element {
    // The list pane reads the URL directly via use_route() to know which
    // card to expand — this component just owns the route.
    let _ = word;
    rsx! { Fragment {} }
}

// ── List + inline expansion ──────────────────────────────────────────

#[component]
fn LookupListPane() -> Element {
    let LookupShared { mut card_status } = use_context::<LookupShared>();
    let nav = use_navigator();
    let current = use_route::<Route>();
    let selected_word: Option<String> = match current {
        Route::LookupDetail { word } => Some(word),
        _ => None,
    };
    let on_detail_at_render = selected_word.is_some();

    let query = use_hook(|| {
        let asked = SEARCH_ON_OPEN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(word) = asked {
            *QUERY.write() = word;
        }
        QUERY.signal()
    });
    // What the search box shows when it mounts. The box is uncontrolled
    // (`initial_value`, no `value`): echoing `query` back into it on every
    // keystroke lands mid-composition on Android, where `oninput` arrives a
    // keystroke late, and the Japanese IME resets and hides the keyboard.
    // Setting the text from code (a history chip) bumps the generation, which
    // remounts the box with the new seed.
    let mut input_seed = use_signal(|| (0u32, query.peek().clone()));
    let mut last_target = use_signal(String::new);
    let mut entries = use_signal(Vec::<WordEntry>::new);
    // Each entry's tier (`TIER_EXACT`…), by sequence; missing is exact.
    let mut word_tiers = use_signal(HashMap::<u32, u8>::new);
    // Grammar points for the search.
    let mut grammar_hits = use_signal(Vec::<GrammarEntry>::new);
    let mut searching = use_signal(|| false);
    let mut searched = use_signal(|| false);
    let mut load_err = use_signal(|| Option::<String>::None);
    let mut history = use_signal(load_history);
    let mut card_priority = use_signal(HashMap::<u32, u32>::new);
    // Sequences whose Add/+Priority button was already clicked during the
    // current search — cleared on the next search so the button can't be
    // spammed while the async bump/create is in flight.
    let mut locked = use_signal(HashSet::<u32>::new);

    // Inline-expansion state — kanji + examples for the URL's selected word.
    let mut kanji_data = use_signal(Vec::<kanjidic_types::KanjiEntry>::new);
    let mut examples_data = use_signal(Vec::<examples_types::ExampleEntry>::new);
    let mut extra_tab = use_signal(|| ExtraTab::Kanji);
    let mut last_fetched = use_signal(String::new);

    // Re-fetch kanji/examples when the URL's word changes. Also lazy-load the
    // dictionary entry itself if no row in the list matches it (e.g. user
    // landed on /lookup/<word> via direct URL), so the expanded card has a
    // row to render under.
    if let Some(w) = selected_word.clone() {
        if *last_fetched.read() != w {
            last_fetched.set(w.clone());
            extra_tab.set(ExtraTab::Kanji);
            kanji_data.set(Vec::new());
            examples_data.set(Vec::new());
            let need_entry = !entries.read().iter().any(|e| primary_headword(e) == w);
            let w_for_aux = w.clone();
            spawn(async move {
                kanji_data.set(kanji_for(&w_for_aux).await.unwrap_or_default());
                examples_data.set(examples_for(&w_for_aux, 5).await.unwrap_or_default());
            });
            if need_entry {
                spawn(async move {
                    let results = dict::lookup(&w).await.unwrap_or_default();
                    if !results.is_empty() {
                        last_target.set(w);
                        entries.set(results);
                        searched.set(true);
                    }
                });
            }
        }
    } else if !last_fetched.read().is_empty() {
        last_fetched.set(String::new());
    }

    let run_lookup = move |q: String| {
        let q = q.trim();
        // A new search → collapse whatever card is currently open.
        if on_detail_at_render {
            nav.replace(Route::Lookup {});
        }
        if q.is_empty() {
            entries.set(Vec::new());
            grammar_hits.set(Vec::new());
            searched.set(false);
            return;
        }
        // Romaji is searched as both hiragana and katakana, hiragana hits first.
        let target = if is_romaji(q) {
            romaji_to_hiragana(q)
        } else {
            q.to_string()
        };
        last_target.set(target.clone());
        let katakana = is_romaji(q)
            .then(|| hiragana_to_katakana(&target))
            .filter(|k| *k != target);
        let targets: Vec<String> = std::iter::once(target).chain(katakana).collect();
        searching.set(true);
        let nav = nav;
        spawn(async move {
            let WordSearch {
                exact,
                conjugated,
                prefix,
                grammar,
            } = dict::search(&targets, RESULTS_MAX, GRAMMAR_MAX)
                .await
                .unwrap_or_else(|e| {
                    load_err.set(Some(e));
                    WordSearch::default()
                });
            // History and "Reading as" use the first spelling that actually matched.
            let mut matched = targets
                .iter()
                .zip(&exact)
                .find(|(_, r)| !r.is_empty())
                .map(|(t, _)| t.clone());
            // Exact hits first, then deinflected hits, then prefix hits —
            // prefix always, since a partial reading can itself be a word
            // (ちぢ → 千々 must not hide 縮む).
            let conjugated: Vec<WordEntry> =
                conjugated.into_iter().filter(is_inflectable).collect();
            if matched.is_none() && !conjugated.is_empty() {
                matched = targets.first().cloned();
            }
            let mut tiers: HashMap<u32, u8> = HashMap::new();
            for e in exact.iter().flatten() {
                tiers.entry(e.sequence).or_insert(TIER_EXACT);
            }
            for e in &conjugated {
                tiers.entry(e.sequence).or_insert(TIER_CONJUGATED);
            }
            let mut groups = exact;
            groups.push(conjugated);
            for (t, r) in targets.iter().zip(prefix) {
                if matched.is_none() && !r.is_empty() {
                    matched = Some(t.clone());
                }
                groups.push(r);
            }
            let mut results = dedup_by_sequence(groups);
            results.truncate(usize::from(RESULTS_MAX));
            if matched.is_none() && !grammar.is_empty() {
                matched = targets.first().cloned();
            }
            if let Some(t) = matched {
                let next = push_history(history.read().clone(), &t);
                history.set(next);
                // "Reading as" shows the spelling that matched (パン for "pan").
                last_target.set(t);
            }
            let mut statuses: HashMap<u32, CardStatus> = HashMap::new();
            let mut priorities: HashMap<u32, u32> = HashMap::new();
            let items: Vec<CardItem> = results.iter().map(|e| CardItem::Word(e.sequence)).collect();
            let cards = get_cards_of_each(&items).await.unwrap_or_else(|e| {
                warn!("reading the cards of the results failed: {e}");
                Vec::new()
            });
            for (e, siblings) in results.iter().zip(cards) {
                if let Some(s) = status_of(&siblings) {
                    statuses.insert(e.sequence, s);
                }
                if let Some(p) = siblings.iter().map(|c| c.priority).max() {
                    priorities.insert(e.sequence, p);
                }
            }
            card_status.set(statuses);
            card_priority.set(priorities);
            // A new set of results invalidates any button lock from the
            // previous search.
            locked.set(HashSet::new());
            let single_word = if results.len() == 1 {
                results.first().map(|v| primary_headword(v).to_string())
            } else {
                None
            };
            entries.set(results);
            word_tiers.set(tiers);
            grammar_hits.set(grammar);
            searching.set(false);
            searched.set(true);
            if let Some(w) = single_word {
                nav.replace(Route::LookupDetail { word: w });
            }
        });
    };

    // 100ms debounce on the search input. `use_resource` cancels the prior
    // future (drops it at the sleep await) whenever `query` changes, so only
    // the last keystroke's lookup actually fires. Text the box was given, not
    // typed (the search kept from last time), has nothing to wait for.
    let _debounced = use_resource(move || {
        let q = query.read().clone();
        let mut run_lookup = run_lookup;
        async move {
            if q != input_seed.peek().1 {
                crate::rt::sleep_ms(300).await;
            }
            run_lookup(q);
        }
    });

    let on_input = {
        let mut query = query;
        move |evt: Event<FormData>| {
            query.set(evt.value());
        }
    };

    let on_history = {
        let mut query = query;
        let mut run_lookup = run_lookup;
        move |term: String| {
            query.set(term.clone());
            input_seed.with_mut(|(generation, seed)| {
                *generation += 1;
                *seed = term.clone();
            });
            run_lookup(term);
        }
    };

    let on_clear_history = move |_| {
        crate::rt::kv_delete(HISTORY_KEY);
        history.set(Vec::new());
    };

    let on_add = move |sequence: u32| {
        locked.with_mut(|s| {
            s.insert(sequence);
        });
        spawn(async move { add_or_bump(sequence, card_status, card_priority).await });
    };

    let on_reset = move |sequence: u32| {
        spawn(async move {
            let confirmed =
                crate::rt::confirm("Reset this word's SRS progress? This can't be undone.").await;
            if !confirmed {
                return;
            }
            if let Err(e) = reset_card(CardItem::Word(sequence), now_ms()).await {
                warn!("reset_card(seq={sequence}) failed: {e}");
                return;
            }
            schedule_sync();
            card_status.with_mut(|m| {
                m.insert(sequence, CardStatus::Active);
            });
        });
    };

    let q_trim = query.read().trim().to_string();
    let target = last_target.read().clone();
    // The search as the Sentence tab would read it.
    let sentence = if is_romaji(&q_trim) {
        romaji_to_hiragana(&q_trim)
    } else {
        q_trim.clone()
    };
    let show_converted = is_romaji(&q_trim) && !target.is_empty() && target != q_trim;
    let result_count = entries.read().len();
    // The results in tiers, words and grammar interleaved: what the search
    // is (words spelled so, grammar points it is a pattern of), then what it
    // conjugates or relates to, then the words it starts. Within the first
    // tier grammar leads when the search is a pattern (てよかった).
    let (grammar_exact, grammar_other): (Vec<GrammarEntry>, Vec<GrammarEntry>) = grammar_hits
        .read()
        .iter()
        .cloned()
        .partition(|g| g.keys().any(|k| k == target));
    let grammar_first = !grammar_exact.is_empty();
    let words_of = |tier: u8| -> Vec<WordEntry> {
        let tiers = word_tiers.read();
        entries
            .read()
            .iter()
            .filter(|e| tiers.get(&e.sequence).copied().unwrap_or(TIER_PREFIX) == tier)
            .cloned()
            .collect()
    };
    let words_exact = words_of(TIER_EXACT);
    let words_conjugated = words_of(TIER_CONJUGATED);
    let words_prefix = words_of(TIER_PREFIX);
    let prefix_title = format!("Starting with {target}");
    let render_word = move |entry: &WordEntry| -> Element {
        let head = primary_headword(entry).to_string();
        let status = card_status.read().get(&entry.sequence).copied();
        let priority = card_priority
            .read()
            .get(&entry.sequence)
            .copied()
            .unwrap_or(0);
        let is_locked = locked.read().contains(&entry.sequence);
        let expanded = selected_word.as_deref() == Some(&head);
        let head_for_select = head.clone();
        let on_select = if expanded {
            // Already expanded — clicking collapses.
            Some(EventHandler::new(move |_| {
                nav.replace(Route::Lookup {});
            }))
        } else {
            Some(EventHandler::new(move |_| {
                nav.push(Route::LookupDetail {
                    word: head_for_select.clone(),
                });
            }))
        };
        rsx! {
            EntryCard {
                entry: entry.clone(),
                on_add: Some(EventHandler::new(on_add)),
                on_reset: Some(EventHandler::new(on_reset)),
                on_select,
                status,
                priority,
                locked: is_locked,
            }
            if expanded {
                ExpansionPanel {
                    word: head,
                    kanji: kanji_data.read().clone(),
                    examples: examples_data.read().clone(),
                    tab: *extra_tab.read(),
                    on_tab: EventHandler::new(move |t| extra_tab.set(t)),
                }
            }
        }
    };
    let word_block = move |title: &str, words: &[WordEntry]| -> Element {
        if words.is_empty() {
            return rsx! { Fragment {} };
        }
        rsx! {
            div { class: "result-block words",
                div { class: "section-title", "{title}" }
                for entry in words.iter() {
                    {render_word(entry)}
                }
            }
        }
    };
    let on_grammar_search = EventHandler::new(move |term: String| {
        let mut search = on_history;
        search(term);
    });
    let result_label = if result_count == 1 {
        format!("{result_count} result")
    } else {
        format!("{result_count} results")
    };

    rsx! {
        div {
            crate::routes::kanji_finder::LookupModeTabs { mode: crate::routes::kanji_finder::LookupMode::Words }
            if let Some(err) = load_err.read().clone() {
                div { class: "card error", "Lookup error: {err}" }
            }

            div { class: "hero-search", style: "margin-bottom: var(--space-2);",
                for (generation, seed) in std::iter::once(input_seed.read().clone()) {
                    input {
                        key: "{generation}",
                        r#type: "search",
                        placeholder: "Type a Japanese word… (kanji, kana, or romaji)",
                        initial_value: "{seed}",
                        autofocus: true,
                        oninput: on_input,
                    }
                }
            }
            div { class: "row lookup-under",
                if result_count > 0 {
                    span { class: "muted", "{result_label}" }
                }
                if show_converted {
                    span { class: "muted",
                        if result_count > 0 { "for" } else { "Reading as" }
                    }
                    span { class: "pill", "{target}" }
                }
                BreakDownButton {
                    text: sentence.clone(),
                    class: "link lookup-break-down",
                    label: "Break down sentence →",
                }
            }

            if *searching.read() {
                div { class: "loading", "Searching…" }
            } else if !entries.read().is_empty() || !grammar_hits.read().is_empty() {
                if grammar_first {
                    GrammarResults { title: "Grammar", entries: grammar_exact.clone(), on_search: on_grammar_search }
                }
                {word_block("Words", &words_exact)}
                if !grammar_first {
                    GrammarResults { title: "Grammar", entries: grammar_exact, on_search: on_grammar_search }
                }
                {word_block("Conjugated forms", &words_conjugated)}
                GrammarResults {
                    title: if words_exact.is_empty() && grammar_first { "Related grammar" } else { "Grammar" },
                    entries: grammar_other,
                    on_search: on_grammar_search,
                }
                {word_block(&prefix_title, &words_prefix)}
            } else if *searched.read() {
                {
                    let label = if target.is_empty() { q_trim } else { target };
                    rsx! {
                        div { class: "empty-state",
                            div { class: "glyph", Icon { name: IconName::Search, size: 44 } }
                            div { class: "headline", "No entry found for 「{label}」" }
                            div { class: "helper", "Try a different spelling or check the romaji conversion." }
                            BreakDownButton {
                                text: sentence,
                                class: "outline",
                                label: "Break down as a sentence",
                            }
                        }
                    }
                }
            } else if !history.read().is_empty() {
                div { class: "card",
                    div { class: "row", style: "justify-content: space-between; margin-bottom: var(--space-3);",
                        span { class: "section-title", style: "margin: 0;", "Recent searches" }
                        button { onclick: on_clear_history, "Clear" }
                    }
                    div { class: "chip-list",
                        for term in history.read().iter().cloned() {
                            {
                                let t = term.clone();
                                rsx! {
                                    button {
                                        class: "chip",
                                        onclick: move |_| {
                                            let mut h = on_history;
                                            h(t.clone());
                                        },
                                        "{term}"
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                div { class: "empty-state",
                    div { class: "glyph", "あ" }
                    div { class: "headline", "Start typing to search" }
                    div { class: "helper", "e.g. 食べる, たべる, or taberu" }
                }
            }
        }
    }
}

// ── Inline expansion panel (sits directly under an expanded EntryCard) ───

#[component]
fn ExpansionPanel(
    word: String,
    kanji: Vec<kanjidic_types::KanjiEntry>,
    examples: Vec<examples_types::ExampleEntry>,
    tab: ExtraTab,
    on_tab: EventHandler<ExtraTab>,
) -> Element {
    let kanji_visible = !kanji.is_empty();
    let examples_visible = !examples.is_empty();
    if !kanji_visible && !examples_visible {
        return rsx! { Fragment {} };
    }
    // If the requested tab has no content, fall back to whichever does.
    let active = match tab {
        ExtraTab::Kanji if !kanji_visible => ExtraTab::Examples,
        ExtraTab::Examples if !examples_visible => ExtraTab::Kanji,
        t => t,
    };

    rsx! {
        div { class: "expansion-panel",
            div { class: "subtabs",
                if kanji_visible {
                    button {
                        class: if active == ExtraTab::Kanji { "active" } else { "" },
                        onclick: move |_| on_tab.call(ExtraTab::Kanji),
                        "Kanji"
                    }
                }
                if examples_visible {
                    button {
                        class: if active == ExtraTab::Examples { "active" } else { "" },
                        onclick: move |_| on_tab.call(ExtraTab::Examples),
                        "Examples"
                    }
                }
            }
            match active {
                ExtraTab::Kanji => rsx! {
                    div {
                        for k in kanji.iter().cloned() {
                            div { class: "kanji-row",
                                span { class: "literal", "{k.literal}" }
                                div { class: "meta",
                                    if !k.on_readings.is_empty() {
                                        span { class: "muted", "On: {k.on_readings.join(\"、\")}" }
                                    }
                                    if !k.kun_readings.is_empty() {
                                        span { class: "muted", "Kun: {k.kun_readings.join(\"、\")}" }
                                    }
                                    span { "{k.gloss(3)}" }
                                }
                                crate::components::DeckButton {
                                    key: "{k.literal}",
                                    item: CardItem::Kanji(k.literal),
                                    noun: "kanji",
                                    class: "kanji-deck",
                                }
                            }
                        }
                    }
                },
                ExtraTab::Examples => rsx! {
                    div {
                        for ex in examples.iter().cloned() {
                            div { class: "example-row",
                                                                TappableExample { parts: example_parts(&ex, &word), en: ex.english.clone() }
                            }
                        }
                    }
                },
            }
        }
    }
}
