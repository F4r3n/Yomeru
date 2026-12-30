use std::collections::HashMap;

use dioxus::prelude::*;
use jmdict_types::WordEntry;

use crate::idb::get_all_cards;

use crate::app::{DUE, Route};
use crate::components::{example_parts, pos_list};
use crate::dict::{
    WordLabel, direction_label, examples_for, kanji_for, lookup_by_sequence, preferred_headword,
    primary_reading, word_labels,
};
use crate::drill_log;
use crate::example_words::TappableExample;
use crate::grammar::Jlpt;
use crate::icons::{Icon, IconName};
use crate::idb::{get_due_cards, get_staging_cards};
use crate::settings::load as load_settings;
use crate::srs::{
    DRILL_BATCH, ReviewOutcome, TROUBLE_EXIT_INTERVAL_DAYS, TROUBLE_MIN_FAILS, TroubleWord, now_ms,
    pick_drill_batch, trouble_words,
};
use crate::sync::use_reload_on_sync;
use crate::types::{CardDirection, CardItem, SrsCard};
use crate::word_patterns::{Part, WordPattern, particle_before, patterns_first, patterns_of};

use super::review_common::{
    RateButtons, ShowAnswerButton, TabButton, UndoButton, rating_label, use_review_shortcuts,
};
use super::review_grammar::GrammarReview;
use super::review_kanji::KanjiReview;
use super::review_screens::{
    AllCaughtUp, Answer, RowText, TroubleKind, TroubleList, TroubleRow, recap,
};
use super::review_session::use_review_session;

#[derive(Clone, Copy, PartialEq)]
enum BackTab {
    Word,
    Kanji,
    Examples,
}

/// Examples on a card's back.
const EXAMPLES: usize = 5;
/// Examples read to find those showing the word's patterns: all the
/// dictionary keeps of a word.
const EXAMPLES_READ: u8 = 20;

/// `v` in a random order.
pub(crate) fn shuffle<T>(mut v: Vec<T>) -> Vec<T> {
    // Fisher-Yates with Math.random() — good enough for review-order randomness.
    for i in (1..v.len()).rev() {
        let r = (crate::rt::random() * (i as f64 + 1.0)) as usize;
        v.swap(i, r);
    }
    v
}

/// The JMdict `ent_seq` of a word card; 0 (no entry) for any other.
fn word_seq(c: &SrsCard) -> u32 {
    c.word_seq().unwrap_or_default()
}

/// Word cards with their entries, in the same order.
#[derive(Default)]
struct Attached {
    cards: Vec<SrsCard>,
    entries: Vec<WordEntry>,
    /// The cards left out, as the warning names them.
    skipped: Vec<String>,
}

async fn attach_entries(cards: Vec<SrsCard>) -> Attached {
    if cards.is_empty() {
        return Attached::default();
    }
    // Word cards only reach here, so each has an ent_seq.
    let seqs: Vec<u32> = cards.iter().map(word_seq).collect();
    let hits = lookup_by_sequence(&seqs).await.unwrap_or_default();
    let mut kept = Vec::new();
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for (c, entry) in cards.into_iter().zip(hits) {
        if entry.is_none() && matches!(c.direction, CardDirection::Recall) {
            // Recall front needs glosses; without them the card is unreviewable.
            skipped.push(format!("(seq {}) recall", word_seq(&c)));
            continue;
        }
        entries.push(entry.unwrap_or_else(|| WordEntry {
            classes: 0,
            sequence: word_seq(&c),
            kanji_forms: vec![],
            reading_forms: vec![],
            senses: vec![],
        }));
        kept.push(c);
    }
    Attached {
        cards: kept,
        entries,
        skipped,
    }
}

/// localStorage key remembering which review tab was open last.
const REVIEW_TAB_KEY: &str = "yomeru.review_tab";

#[derive(Clone, Copy, PartialEq)]
enum ReviewKind {
    Words,
    Kanji,
    Grammar,
}

/// The Review page: word, kanji and grammar reviews as separate sessions, one
/// tab each.
/// Only the open tab is mounted, so only its keyboard shortcuts are live.
#[component]
pub fn ReviewTab() -> Element {
    let mut kind = use_signal(
        || match crate::rt::kv_get::<String>(REVIEW_TAB_KEY).as_deref() {
            Some("kanji") => ReviewKind::Kanji,
            Some("grammar") => ReviewKind::Grammar,
            _ => ReviewKind::Words,
        },
    );
    let mut select = move |k: ReviewKind| {
        kind.set(k);
        let _ = crate::rt::kv_set(
            REVIEW_TAB_KEY,
            &match k {
                ReviewKind::Words => "words",
                ReviewKind::Kanji => "kanji",
                ReviewKind::Grammar => "grammar",
            },
        );
    };
    let current = *kind.read();
    let [words, kanji, grammar] = *DUE.read();
    let label = |name: &str, due: usize| {
        if due > 0 {
            format!("{name} · {due}")
        } else {
            name.to_string()
        }
    };
    rsx! {
        div {
            div { class: "subtabs", style: "margin-bottom: var(--space-4);",
                TabButton { active: current == ReviewKind::Words, onclick: move |_| select(ReviewKind::Words), label: label("Words", words) }
                TabButton { active: current == ReviewKind::Kanji, onclick: move |_| select(ReviewKind::Kanji), label: label("Kanji", kanji) }
                TabButton { active: current == ReviewKind::Grammar, onclick: move |_| select(ReviewKind::Grammar), label: label("Grammar", grammar) }
            }
            match current {
                ReviewKind::Words => rsx! { WordReview {} },
                ReviewKind::Kanji => rsx! { KanjiReview {} },
                ReviewKind::Grammar => rsx! { GrammarReview {} },
            }
        }
    }
}

#[component]
fn WordReview() -> Element {
    let session = use_review_session::<Answer>();
    let (mut due_cards, idx, mut show_back) = (session.cards, session.idx, session.show_back);
    let (started, drill) = (session.started, session.drill);
    let next_due = session.next_due;
    let mut entries = use_signal(Vec::<WordEntry>::new);
    let mut skipped = use_signal(Vec::<String>::new);
    let mut staging_count = use_signal(|| 0usize);
    // Whether the deck has any word, staged or not: a new user's has none.
    let mut has_words = use_signal(|| true);
    let mut graduated_msg = use_signal(|| Option::<String>::None);
    let mut back_tab = use_signal(|| BackTab::Word);
    let mut kanji = use_signal(Vec::<kanjidic_types::KanjiEntry>::new);
    let mut examples = use_signal(Vec::<examples_types::ExampleEntry>::new);
    // The session loads in two stages so the start screen doesn't wait for
    // the dictionary (a cold start on Android loads it in the background):
    // `cards_loaded` once the due cards are read from the store,
    // `entries_ready` once their words are looked up. A session can only
    // start after the second.
    let mut cards_loaded = use_signal(|| false);
    let mut entries_ready = use_signal(|| false);
    let mut trouble = use_signal(Vec::<(TroubleWord, Option<WordLabel>)>::new);
    // Drill counts from the answer log, which rotate the batch a drill picks.
    let mut drilled = use_signal(std::collections::HashMap::<CardItem, u32>::new);
    let mut show_all_trouble = use_signal(|| false);

    let load_session = move || {
        let load = session.begin_load();
        let current = move || session.is_current(load);
        spawn(async move {
            // Stage 1: the cards alone, enough for the start screen.
            let settings = load_settings();
            let now = now_ms();
            let due = get_due_cards(now).await.unwrap_or_default();
            let limited: Vec<SrsCard> = shuffle(
                due.into_iter()
                    .take(settings.max_session_cards as usize)
                    .collect(),
            );
            let staging = get_staging_cards().await.unwrap_or_default();
            // A failed read keeps the usual screens rather than the new user's.
            let (all, any_word) = match get_all_cards().await {
                Ok(all) => {
                    let any = all.iter().any(SrsCard::is_word);
                    (all, any)
                }
                Err(e) => {
                    warn!("get_all_cards for the review page failed: {e}");
                    (Vec::new(), true)
                }
            };
            if !current() {
                return;
            }
            has_words.set(any_word);
            // Unique by word — recognition and recall siblings count once.
            let mut seen = std::collections::HashSet::new();
            let n = staging
                .into_iter()
                .filter(|c| c.is_word() && seen.insert(c.item))
                .count();
            staging_count.set(n);
            session.reset(limited.clone());
            entries.set(vec![]);
            entries_ready.set(false);
            skipped.set(vec![]);
            graduated_msg.set(None);
            cards_loaded.set(true);

            // Stage 2: their words. Waits for the dictionary on a cold start.
            // `attach_entries` keeps the cards' (shuffled) order and drops the
            // ones it can't show, so cards and entries stay aligned.
            let Attached {
                cards: kept,
                entries: ents,
                skipped: skips,
            } = attach_entries(limited).await;
            if !current() {
                return;
            }
            due_cards.set(kept);
            entries.set(ents);
            skipped.set(skips);
            entries_ready.set(true);

            // The trouble list under the start screen, which shows words too.
            let words = trouble_words(&all, TROUBLE_MIN_FAILS, TROUBLE_EXIT_INTERVAL_DAYS);
            let counts = drill_log::load().await;
            let seqs: Vec<u32> = words.iter().filter_map(|w| w.item.word_seq()).collect();
            let mut labels = word_labels(&seqs).await.unwrap_or_else(|e| {
                warn!("review: looking up the trouble words failed: {e}");
                HashMap::new()
            });
            if !current() {
                return;
            }
            drilled.set(counts);
            trouble.set(
                words
                    .into_iter()
                    .map(|w| {
                        let label = w.item.word_seq().and_then(|s| labels.remove(&s));
                        (w, label)
                    })
                    .collect(),
            );
        });
    };

    // Reload on mount and whenever a sync lands, but don't yank a session the
    // user has already started.
    use_reload_on_sync(move || {
        if !*started.peek() {
            load_session();
        }
    });

    let start_review = move |_| {
        // The button is disabled until then; this also covers a queued click.
        if *entries_ready.peek() {
            session.start();
        }
    };

    let start_drill = move |_| {
        let words: Vec<TroubleWord> = trouble.read().iter().map(|(w, _)| w.clone()).collect();
        let cards: Vec<SrsCard> = pick_drill_batch(&words, &drilled.read(), DRILL_BATCH)
            .into_iter()
            .flat_map(|w| w.cards.iter().cloned())
            .collect();
        spawn(async move {
            let Attached {
                cards: kept,
                entries: ents,
                skipped: skips,
            } = attach_entries(cards).await;
            let paired: Vec<_> = shuffle(kept.into_iter().zip(ents).collect());
            let (kept_final, ents_final) = paired.into_iter().unzip();
            entries.set(ents_final);
            skipped.set(skips);
            graduated_msg.set(None);
            session.start_drill(kept_final);
        });
    };

    let mut reveal_answer = move || {
        if *show_back.peek() {
            return;
        }
        show_back.set(true);
        back_tab.set(BackTab::Word);
        let i = *idx.read();
        let head = entries
            .read()
            .get(i)
            .map(|e| (e.sequence, preferred_headword(e).to_string()));
        if let Some((seq, head)) = head {
            spawn(async move {
                kanji.set(kanji_for(&head).await.unwrap_or_default());
                let found = examples_for(&head, EXAMPLES_READ).await.unwrap_or_default();
                let mut found = patterns_first(patterns_of(seq), found);
                found.truncate(EXAMPLES);
                examples.set(found);
            });
        }
    };

    let rate = move |r: u8| {
        let Some(card) = session.ratable() else {
            return;
        };
        let entry = entries.peek().get(*idx.peek()).cloned();
        let label = entry
            .as_ref()
            .map(|e| preferred_headword(e).to_string())
            .unwrap_or_else(|| format!("seq {}", word_seq(&card)));
        let direction = card.direction;
        let result = entry.map(|entry| {
            let asked = direction_label(direction);
            Answer {
                id: card.id.clone(),
                text: row_text(word_seq(&card), Some(WordLabel::of(&entry))),
                rating: r,
                badge: if r == 1 {
                    asked.to_string()
                } else {
                    format!("{asked} · {}", rating_label(r))
                },
            }
        });
        session.rate(r, result, SrsCard::is_word, move |outcome| {
            if let ReviewOutcome::Graduated(_) = outcome {
                graduated_msg.set(Some(format!(
                    "「{label}」 ({}) graduated — kept in Words → List, hidden from Review.",
                    direction.as_str(),
                )));
            }
        });
    };

    let undo = move || session.undo(move || graduated_msg.set(None));

    use_review_shortcuts(
        move || session.on_card(),
        show_back,
        reveal_answer,
        rate,
        undo,
    );
    let can_undo = session.can_undo();

    let cards = due_cards.read();
    let i = *idx.read();
    let current = cards.get(i);
    let entries_r = entries.read();
    let current_entry = entries_r.get(i).cloned();
    let due_count = cards.len();
    if !*cards_loaded.read() {
        return rsx! { div { class: "loading", "Loading…" } };
    }
    let ready = *entries_ready.read();

    let new_count = *staging_count.read();
    let due_ready_label = if due_count == 1 {
        format!("{due_count} card ready")
    } else {
        format!("{due_count} cards ready")
    };
    let new_label = if new_count == 1 {
        format!("{new_count} new word to learn")
    } else {
        format!("{new_count} new words to learn")
    };

    rsx! {
        div {
            if let Some(msg) = graduated_msg.read().clone() {
                div { class: "card", style: "background: var(--green); color: var(--on-accent); border-color: var(--green);", "{msg}" }
            }
            if !skipped.read().is_empty() {
                div { class: "card", style: "background: var(--yellow); color: var(--on-accent); border-color: var(--yellow);",
                    "Skipped {skipped.read().len()} card(s) — no longer in the dictionary: "
                    strong { "{skipped.read().join(\"、\")}" }
                }
            }

            if !*started.read() {
                if due_count > 0 {
                    div { class: "empty-state",
                        div { class: "glyph", Icon { name: IconName::Play, size: 44 } }
                        div { class: "headline", "{due_ready_label}" }
                        div { class: "helper", "Start your review session." }
                        button { class: "primary", disabled: !ready, onclick: start_review,
                            if ready { "Start Review" } else { "Loading dictionary…" }
                        }
                    }
                } else if new_count > 0 {
                    div { class: "empty-state",
                        div { class: "glyph", Icon { name: IconName::Sparkles, size: 44 } }
                        div { class: "headline", "{new_label}" }
                        div { class: "helper", "Pick which ones to start learning." }
                        button { class: "primary", onclick: move |_| { navigator().push(Route::New {}); }, "Go to staged words" }
                    }
                } else if !*has_words.read() {
                    div { class: "empty-state",
                        div { class: "glyph", Icon { name: IconName::Sparkles, size: 44 } }
                        div { class: "headline", "No words yet" }
                        div { class: "helper",
                            "Pick your first words from the JLPT lists, N5 being the easiest, or add any word from Lookup."
                        }
                        div { class: "row", style: "justify-content: center;",
                            button { class: "primary",
                                onclick: move |_| {
                                    use crate::routes::word_coverage::{GROUP, Group, MODE, Mode};
                                    *MODE.write() = Mode::Level;
                                    *GROUP.write() = Group::Level(Jlpt::N5);
                                    navigator().push(Route::WordCoverage {});
                                },
                                "Start with N5 words"
                            }
                            button {
                                onclick: move |_| { navigator().push(Route::Lookup {}); },
                                "Look up a word"
                            }
                        }
                    }
                } else {
                    AllCaughtUp { next_due: next_due.read().clone(), none: "No cards due right now." }
                }

                if !trouble.read().is_empty() {
                    TroubleList {
                        kind: TroubleKind::Words,
                        rows: trouble
                            .read()
                            .iter()
                            .map(|(w, l)| TroubleRow {
                                key: w.item.key(),
                                text: row_text(w.item.word_seq().unwrap_or_default(), l.clone()),
                                fails: w.fails,
                                drilled: drilled.read().get(&w.item).copied().unwrap_or(0),
                            })
                            .collect::<Vec<_>>(),
                        show_all: *show_all_trouble.read(),
                        on_toggle_all: move |_| show_all_trouble.toggle(),
                        on_drill: start_drill,
                    }
                }
            } else if let Some(c) = current {
                {
                    let entry = current_entry;
                    let is_drill = *drill.read();
                    let reading = entry.as_ref().map(|e| primary_reading(e).to_string()).unwrap_or_default();
                    let front_word = entry
                        .as_ref()
                        .map(|e| preferred_headword(e).to_string())
                        .unwrap_or_else(|| format!("(seq {})", word_seq(c)));
                    // When the word is shown as its kana reading (kana-preferred),
                    // surface the kanji writing underneath in smaller text.
                    let sub_kanji = if front_word == reading {
                        entry
                            .as_ref()
                            .and_then(|e| e.kanji_forms.first())
                            .map(|k| k.text.clone())
                    } else {
                        None
                    };
                    let recall_glosses: Vec<String> = entry
                        .as_ref()
                        .map(|e| {
                            e.senses
                                .iter()
                                .take(3)
                                .map(|s| {
                                    s.glosses
                                        .iter()
                                        .map(|g| g.text.clone())
                                        .collect::<Vec<_>>()
                                        .join("; ")
                                })
                                .filter(|g| !g.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    let show_back_v = *show_back.read();
                    let in_flight = *session.saving.read();
                    let is_recall = matches!(c.direction, CardDirection::Recall);
                    // Recognition cards test going from the written word to its
                    // reading, so the reading (and, for kana-preferred headwords,
                    // the underlying kanji spelling) must stay hidden on the front
                    // face for every word, not just kanji/hiragana combos like
                    // 食べる, until the answer is revealed.
                    let hide_reading = !show_back_v;

                    rsx! {
                        div { class: "review-card",
                            div { class: "row", style: "justify-content: space-between;",
                                span { class: "muted", "Card {i + 1} of {due_count}" }
                                span { class: "row",
                                    if can_undo {
                                        UndoButton { disabled: in_flight, on_undo: move |_| undo() }
                                    }
                                    if is_drill {
                                        span { class: "badge fail", "Drill" }
                                    }
                                }
                            }

                            div { class: "face",
                                if !show_back_v && is_recall {
                                    div { class: "recall-glosses",
                                        if recall_glosses.is_empty() {
                                            div { class: "muted", "No definition available." }
                                        } else {
                                            for (gi, g) in recall_glosses.iter().enumerate() {
                                                div { style: "margin: var(--space-1) 0;",
                                                    span { class: "num", "{gi + 1}." }
                                                    "{g}"
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    div { class: "word", "{front_word}" }
                                    if !hide_reading {
                                        if let Some(k) = sub_kanji {
                                            div { class: "kanji-sub", "{k}" }
                                        } else if !reading.is_empty() && reading != front_word {
                                            div { class: "reading", "{reading}" }
                                        }
                                        if let Some(e) = &entry {
                                            WordPatterns { patterns: patterns_of(e.sequence) }
                                        }
                                    }
                                }
                            }

                            if show_back_v {
                                BackContent {
                                    entry,
                                    kanji: kanji.read().clone(),
                                    examples: examples.read().clone(),
                                    word: front_word,
                                    tab: *back_tab.read(),
                                    on_tab: EventHandler::new(move |t| back_tab.set(t)),
                                }
                            }

                            div { style: "margin-top: var(--space-4);",
                                if !show_back_v {
                                    ShowAnswerButton { on_reveal: move |_| reveal_answer() }
                                } else {
                                    RateButtons {
                                        disabled: in_flight,
                                        failed: *session.save_failed.read(),
                                        on_rate: rate,
                                    }
                                }
                            }
                        }
                    }
                }

            } else {
                {recap(session, undo, load_session)}
            }
        }
    }
}

/// One-line word summary; without a label, the dictionary lost the word.
fn row_text(sequence: u32, label: Option<WordLabel>) -> RowText {
    match label {
        Some(l) => RowText {
            reading: if l.reading == l.headword {
                String::new()
            } else {
                l.reading
            },
            head: l.headword,
            gloss: l.gloss,
            ja: false,
        },
        None => RowText {
            head: format!("(seq {sequence})"),
            ..RowText::default()
        },
    }
}

/// The particles a word takes, on the back of its card: 試験に合格する.
#[component]
fn WordPatterns(patterns: &'static [WordPattern]) -> Element {
    if patterns.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "word-patterns",
            for p in patterns {
                div { class: "word-pattern",
                    span { class: "jp", lang: "ja",
                        for part in p.parts {
                            match part {
                                Part::Text(t) => rsx! { "{t}" },
                                Part::Particles(ps) => rsx! {
                                    span { class: "particle", {ps.join("/")} }
                                },
                            }
                        }
                    }
                    span { class: "en", "{p.meaning}" }
                }
            }
        }
    }
}

/// An example's runs for [`TappableExample`], with a class for each: the
/// particle of one of `patterns` right before the word is a run of its own.
fn runs_with_particle(
    parts: Vec<(String, bool)>,
    patterns: &[WordPattern],
) -> (Vec<(String, bool)>, Vec<&'static str>) {
    let mut runs = Vec::new();
    let mut classes = Vec::new();
    let before_mark = parts.iter().position(|(_, marked)| *marked);
    let after: String = parts
        .iter()
        .skip(before_mark.unwrap_or(parts.len()))
        .map(|(t, _)| t.as_str())
        .collect();
    for (i, (text, marked)) in parts.into_iter().enumerate() {
        let particle = before_mark
            .filter(|m| i + 1 == *m)
            .and_then(|_| particle_before(patterns, &text, &after));
        match particle.and_then(|p| Some((text.strip_suffix(p)?.to_owned(), p))) {
            Some((rest, p)) => {
                runs.extend([(rest, false), (p.to_owned(), false)]);
                classes.extend(["", "particle"]);
            }
            None => {
                runs.push((text, marked));
                classes.push("");
            }
        }
    }
    (runs, classes)
}

#[component]
fn BackContent(
    entry: Option<WordEntry>,
    kanji: Vec<kanjidic_types::KanjiEntry>,
    examples: Vec<examples_types::ExampleEntry>,
    word: String,
    tab: BackTab,
    on_tab: EventHandler<BackTab>,
) -> Element {
    let kanji_visible = !kanji.is_empty();
    let patterns = entry.as_ref().map_or(&[][..], |e| patterns_of(e.sequence));
    rsx! {
        div { class: "subtabs",
            TabButton { active: tab == BackTab::Word,     onclick: move |_| on_tab.call(BackTab::Word),     label: "Word" }
            if kanji_visible {
                TabButton { active: tab == BackTab::Kanji,    onclick: move |_| on_tab.call(BackTab::Kanji),    label: "Kanji" }
            }
            TabButton { active: tab == BackTab::Examples, onclick: move |_| on_tab.call(BackTab::Examples), label: "Examples" }
        }
        match tab {
            BackTab::Word => rsx! {
                div {
                    if let Some(e) = entry {
                        for (si, sense) in e.senses.iter().take(3).enumerate() {
                            {
                                let g = sense.glosses.iter().map(|x| x.text.clone()).collect::<Vec<_>>().join("; ");
                                if g.is_empty() {
                                    rsx! { div {} }
                                } else {
                                    rsx! {
                                        div { style: "margin: var(--space-2) 0;",
                                            if !sense.pos.is_empty() {
                                                div { class: "pos", "{pos_list(&sense.pos)}" }
                                            }
                                            div { class: "gloss",
                                                span { class: "muted", "{si + 1}. " }
                                                "{g}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            BackTab::Kanji => rsx! {
                div {
                    for k in kanji {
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
                        }
                    }
                }
            },
            BackTab::Examples => rsx! {
                div {
                    if examples.is_empty() {
                        div { class: "empty", "No examples found." }
                    } else {
                        for ex in examples {
                            {
                                let (parts, classes) =
                                    runs_with_particle(example_parts(&ex, &word), patterns);
                                rsx! {
                                    div { class: "example-row",
                                        TappableExample { parts, classes, en: ex.english.clone() }
                                    }
                                }
                            }
                        }
                    }
                }
            },
        }
    }
}
