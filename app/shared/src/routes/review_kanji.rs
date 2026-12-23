//! The Kanji tab of the Review page: one card per kanji from the words under
//! review, shown kanji → meanings + readings. The deck is built by
//! [`crate::kanji_deck`]; scheduling is the same FSRS path words use.

use std::collections::HashMap;

use dioxus::prelude::*;
use kanjidic_types::{KanjiEntry, KanjiPart, part_meanings};

use crate::app::Route;
use crate::dict::{kanji_for, kanji_strokes};
use crate::draw_pad::{CheckControls, DrawPad, DrawPractice, Point, check_drawing};
use crate::drill_log;
use crate::icons::{Icon, IconName};
use crate::idb::{
    Deck, KanjiMode, count_due_kanji, get_all_cards, get_due_kanji_cards, put_card_logged,
};
use crate::kanji_deck::ensure_kanji_cards;
use crate::settings::load as load_settings;
use crate::srs::{
    DRILL_BATCH, ReviewOutcome, TROUBLE_EXIT_INTERVAL_DAYS, TROUBLE_MIN_FAILS, TroubleWord,
    apply_review, now_ms, pick_drill_batch, rating_from_u8, trouble_kanji,
};
use crate::studied::StudiedWord;
use crate::sync::{deck_changed, schedule_sync, use_reload_on_sync};
use crate::types::{CardDirection, CardItem, CardStatus, ReviewKind, SrsCard};

use super::lookup::{back_on_lookup, search_on_open};
use super::review::{next_due_message, shuffle};
use super::review_common::{
    Answered, ModeChoice, ModePicker, RateButtons, ShowAnswerButton, UndoButton, rating_label,
    undo_answer, use_review_shortcuts,
};

/// Device key of the last [`KanjiMode`] picked.
const MODE_KEY: &str = "yomeru.kanji_mode";

/// The mode a session starts in: the last one picked, Meaning at first so
/// writing cards only come once asked for.
fn load_mode() -> KanjiMode {
    crate::rt::kv_get::<String>(MODE_KEY)
        .as_deref()
        .and_then(KanjiMode::parse)
        .unwrap_or(KanjiMode::Meaning)
}

/// What a session in mode `m` asks, under its button.
fn mode_helper(m: KanjiMode) -> &'static str {
    match m {
        KanjiMode::Mix => "Both kinds of card, one per kanji",
        KanjiMode::Meaning => "See the kanji, recall its meaning and readings",
        KanjiMode::Writing => "See a word, write its missing kanji",
    }
}

/// One answered kanji card, kept for the end-of-session recap.
#[derive(Clone, PartialEq)]
struct KanjiResult {
    id: String,
    kanji: char,
    entry: Option<KanjiEntry>,
    rating: u8,
}

/// Dictionary entries for `kanji`, keyed by literal. Missing ones are absent.
pub(crate) async fn kanji_entries(kanji: impl Iterator<Item = char>) -> HashMap<char, KanjiEntry> {
    // The server takes at most 256 chars per query.
    const CHUNK: usize = 256;
    let kanji: Vec<char> = kanji.collect();
    let mut out = HashMap::new();
    for chunk in kanji.chunks(CHUNK) {
        let text: String = chunk.iter().collect();
        match kanji_for(&text).await {
            Ok(entries) => out.extend(entries.into_iter().map(|k| (k.literal, k))),
            Err(e) => log::warn!("[yomeru] kanji lookup of {} chars failed: {e}", chunk.len()),
        }
    }
    out
}

#[component]
pub(crate) fn KanjiReview() -> Element {
    let mut mode = use_signal(load_mode);
    // Cards due in each mode, in `KanjiMode::ALL` order.
    let mut counts = use_signal(|| [0usize; 3]);
    // Start the session as soon as the mode picked has loaded.
    let mut autostart = use_signal(|| false);
    let mut due = use_signal(Vec::<SrsCard>::new);
    let mut idx = use_signal(|| 0usize);
    let mut show_back = use_signal(|| false);
    let mut started = use_signal(|| false);
    let mut loaded = use_signal(|| false);
    let mut load_error = use_signal(|| Option::<String>::None);
    // Kanji → the studied words using it, for the back of the card.
    let mut words = use_signal(HashMap::<char, Vec<StudiedWord>>::new);
    let mut next_due = use_signal(|| Option::<String>::None);
    // Kanji cards outlive their words, so the deck can hold cards even when no
    // current word has kanji.
    let mut has_deck = use_signal(|| false);
    let mut trouble = use_signal(Vec::<(TroubleWord, Option<KanjiEntry>)>::new);
    // Drill sessions replay trouble kanji without touching their schedule:
    // ratings feed the recap and nothing else.
    let mut drill = use_signal(|| false);
    // Drill counts from the answer log, which rotate the batch a drill picks.
    let mut drilled = use_signal(HashMap::<CardItem, u32>::new);
    let mut show_all_trouble = use_signal(|| false);
    let mut results = use_signal(Vec::<KanjiResult>::new);
    // Same guard as word review: the card only advances once its write lands,
    // so a second press in that window must not rate it again.
    let mut rating_in_flight = use_signal(|| false);
    // The last answer, while it can still be taken back. Only one: undo
    // steps back a single card.
    let mut last_answer = use_signal(|| Option::<Answered>::None);

    let load_session = move || {
        spawn(async move {
            let kanji_cards: Vec<SrsCard> = match Deck::load().await {
                Ok(mut deck) => {
                    match ensure_kanji_cards(&mut deck).await {
                        Ok(map) => {
                            words.set(map);
                            load_error.set(None);
                            // It may have added cards, without a sync.
                            deck_changed();
                        }
                        Err(e) => {
                            warn!("ensure_kanji_cards failed: {e}");
                            load_error.set(Some(e));
                        }
                    }
                    deck.cards()
                        .iter()
                        .filter(|c| {
                            c.is_kanji()
                                && matches!(c.status, CardStatus::Active | CardStatus::Graduated)
                        })
                        .cloned()
                        .collect()
                }
                Err(e) => {
                    warn!("kanji review: reading the deck failed: {e}");
                    load_error.set(Some(e));
                    vec![]
                }
            };
            let settings = load_settings();
            let m = *mode.peek();
            let cards: Vec<SrsCard> = get_due_kanji_cards(now_ms(), m)
                .await
                .unwrap_or_default()
                .into_iter()
                .take(settings.max_session_cards as usize)
                .collect();
            due.set(cards);
            idx.set(0);
            show_back.set(false);
            let go = *autostart.peek() && !due.peek().is_empty();
            autostart.set(false);
            started.set(go);
            counts.set(count_due_kanji(now_ms()).await.unwrap_or_default());
            drill.set(false);
            results.set(vec![]);
            last_answer.set(None);
            has_deck.set(!kanji_cards.is_empty());
            let of_mode: Vec<SrsCard> =
                kanji_cards.iter().filter(|c| m.takes(c)).cloned().collect();
            next_due.set(next_due_message(&of_mode, now_ms()));
            let list = trouble_kanji(&kanji_cards, TROUBLE_MIN_FAILS, TROUBLE_EXIT_INTERVAL_DAYS);
            let mut entries =
                kanji_entries(list.iter().filter_map(|t| t.cards.first()?.kanji_char())).await;
            trouble.set(
                list.into_iter()
                    .map(|t| {
                        let e = t.cards.first().and_then(SrsCard::kanji_char);
                        let e = e.and_then(|k| entries.remove(&k));
                        (t, e)
                    })
                    .collect(),
            );
            drilled.set(drill_log::load().await);
            loaded.set(true);
        });
    };

    // Reload on mount and whenever a sync lands, but not mid-session.
    use_reload_on_sync(move || {
        if !*started.peek() {
            load_session();
        }
    });

    // Starts a session in mode `m`, loading its cards first unless they are
    // the ones on hand.
    let mut start_mode = move |m: KanjiMode| {
        if *mode.peek() == m {
            if !due.peek().is_empty() {
                started.set(true);
            }
            return;
        }
        mode.set(m);
        if let Err(e) = crate::rt::kv_set(MODE_KEY, &m.as_str().to_string()) {
            warn!("saving the kanji mode failed: {e}");
        }
        autostart.set(true);
        loaded.set(false);
        load_session();
    };

    let start_drill = move |_| {
        let list: Vec<TroubleWord> = trouble.read().iter().map(|(t, _)| t.clone()).collect();
        let cards: Vec<SrsCard> = pick_drill_batch(&list, &drilled.read(), DRILL_BATCH)
            .into_iter()
            .flat_map(|t| t.cards.iter().cloned())
            .collect();
        due.set(shuffle(cards));
        idx.set(0);
        show_back.set(false);
        results.set(vec![]);
        last_answer.set(None);
        drill.set(true);
        started.set(true);
    };

    // Dictionary details for the card on screen, fetched as soon as it shows
    // so the back is ready when revealed.
    let info = use_resource(move || async move {
        let kanji = due.read().get(*idx.read()).and_then(SrsCard::kanji_char)?;
        kanji_for(&kanji.to_string())
            .await
            .ok()?
            .into_iter()
            .find(|k| k.literal == kanji)
    });

    // The reference strokes of the writing card on screen.
    let strokes = use_resource(move || async move {
        let card = due.read().get(*idx.read()).cloned()?;
        if card.direction != CardDirection::Writing {
            return None;
        }
        let kanji = card.kanji_char()?;
        match kanji_strokes(kanji).await {
            Ok(s) => s.map(|s| (kanji, s)),
            Err(e) => {
                warn!("kanji_strokes({kanji}) failed: {e}");
                None
            }
        }
    });

    // What the user drew on the writing card on screen; blank for each card.
    let mut drawn = use_signal(Vec::<Vec<Point>>::new);
    // Drawing it again after the reveal, the answer hidden.
    let mut retrying = use_signal(|| false);
    // Whether this card was retried, and the rating its first try earned:
    // the suggestion stays that one, retries being practice.
    let mut retried = use_signal(|| false);
    let mut first_rating = use_signal(|| Option::<u8>::None);
    let mut guide = use_signal(|| false);
    use_effect(move || {
        let _card = (idx(), due.read().len());
        drawn.write().clear();
        retrying.set(false);
        retried.set(false);
        first_rating.set(None);
        guide.set(false);
    });

    let mut reveal = move || show_back.set(true);

    let rate = move |r: u8| {
        if *rating_in_flight.peek() || !*show_back.peek() || *retrying.peek() {
            return;
        }
        let Some(card) = due.peek().get(*idx.peek()).cloned() else {
            return;
        };
        let Some(kanji) = card.kanji_char() else {
            return;
        };
        let entry = info.peek().clone().flatten().filter(|k| k.literal == kanji);
        let i = *idx.peek();
        let results_before = results.peek().len();
        results.with_mut(|v| {
            v.push(KanjiResult {
                id: card.id.clone(),
                kanji,
                entry,
                rating: r,
            })
        });
        if *drill.peek() {
            // One card per kanji, so each drill answer is that kanji's one drill.
            let row = drill_log::record_drill(&card, r);
            last_answer.set(Some(Answered {
                prev: None,
                row,
                idx: i,
                results: results_before,
            }));
            idx += 1;
            show_back.set(false);
            return;
        }
        rating_in_flight.set(true);
        spawn(async move {
            let settings = load_settings();
            let (ReviewOutcome::Rescheduled(c) | ReviewOutcome::Graduated(c)) =
                apply_review(&card, rating_from_u8(r), now_ms(), &settings);
            let row = drill_log::answer(&card, r, ReviewKind::Review);
            match put_card_logged(&c, &row).await {
                Ok(()) => {
                    last_answer.set(Some(Answered {
                        prev: Some(card.clone()),
                        row,
                        idx: i,
                        results: results_before,
                    }));
                    schedule_sync();
                }
                Err(e) => warn!("put_card({}) after kanji review failed: {e}", card.id),
            }
            idx += 1;
            show_back.set(false);
            if *idx.peek() >= due.peek().len() {
                let mut all = get_all_cards().await.unwrap_or_default();
                let m = *mode.peek();
                all.retain(|c| m.takes(c));
                next_due.set(next_due_message(&all, now_ms()));
            }
            // Last, so an undo can't run before the summary lands.
            rating_in_flight.set(false);
        });
    };

    // Steps back to the last answered card, question side up.
    let mut undo = move || {
        if *rating_in_flight.peek() || !*started.peek() {
            return;
        }
        let Some(last) = last_answer.peek().clone() else {
            return;
        };
        rating_in_flight.set(true);
        spawn(async move {
            match undo_answer(&last).await {
                Ok(()) => {
                    last_answer.set(None);
                    // Also drops answers after it whose save failed.
                    results.with_mut(|v| v.truncate(last.results));
                    idx.set(last.idx);
                    show_back.set(false);
                    next_due.set(None);
                }
                Err(e) => warn!("undo of {} failed: {e}", last.row.card_id),
            }
            rating_in_flight.set(false);
        });
    };

    use_review_shortcuts(
        move || *started.peek() && *idx.peek() < due.peek().len(),
        show_back,
        reveal,
        rate,
        undo,
    );
    let can_undo = *started.read() && last_answer.read().is_some();

    if !*loaded.read() {
        return rsx! { div { class: "loading", "Building kanji deck…" } };
    }

    let cards = due.read();
    let i = *idx.read();
    let total = cards.len();

    if !*started.read() {
        let deck_empty = !*has_deck.read();
        let current = *mode.read();
        let counts_v = *counts.read();
        let any_due = counts_v.iter().any(|&n| n > 0);
        return rsx! {
            if let Some(e) = load_error.read().clone() {
                div { class: "card error", "Couldn't update the kanji deck: {e}" }
            }
            if any_due {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Play, size: 44 } }
                    div { class: "headline", "Review kanji" }
                    ModePicker {
                        choices: KanjiMode::ALL
                            .into_iter()
                            .zip(counts_v)
                            .map(|(m, due)| ModeChoice {
                                key: m.as_str(),
                                label: m.label(),
                                helper: mode_helper(m),
                                due,
                                last: m == current,
                            })
                            .collect::<Vec<_>>(),
                        on_pick: move |key: &'static str| {
                            if let Some(m) = KanjiMode::parse(key) {
                                start_mode(m);
                            }
                        },
                    }
                    div { class: "helper",
                        "A kanji's writing card comes after its first review. To draw one sooner, open it in Kanji and use its Draw tab."
                    }
                }
            } else if deck_empty {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Sparkles, size: 44 } }
                    div { class: "headline", "No kanji yet" }
                    div { class: "helper",
                        "Kanji from your words wait in Kanji → Staged: accept them to review them here."
                    }
                }
            } else {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::CircleCheck, size: 44 } }
                    div { class: "headline", "All caught up" }
                    div { class: "helper",
                        if let Some(m) = next_due.read().clone() { "{m}" } else { "No kanji due right now." }
                    }
                }
            }
            if !trouble.read().is_empty() {
                TroubleKanji {
                    rows: trouble
                        .read()
                        .iter()
                        .filter_map(|(t, e)| {
                            let kanji = t.cards.first()?.kanji_char()?;
                            let n = drilled.read().get(&t.item).copied().unwrap_or(0);
                            Some(TroubleRow { kanji, entry: e.clone(), fails: t.fails, drilled: n })
                        })
                        .collect::<Vec<_>>(),
                    show_all: *show_all_trouble.read(),
                    on_toggle_all: move |_| show_all_trouble.toggle(),
                    on_drill: start_drill,
                }
            }
        };
    }

    let writing_card = cards
        .get(i)
        .is_some_and(|c| c.direction == CardDirection::Writing);
    let Some(kanji) = cards.get(i).and_then(SrsCard::kanji_char) else {
        let (forgot, remembered): (Vec<KanjiResult>, Vec<KanjiResult>) =
            results.read().iter().cloned().partition(|r| r.rating == 1);
        let headline = if *drill.read() {
            "Drill complete!"
        } else {
            "Review complete!"
        };
        return rsx! {
            div { class: "empty-state",
                div { class: "glyph", Icon { name: IconName::CircleCheck, size: 44 } }
                div { class: "headline", "{headline}" }
                div { class: "helper",
                    "{remembered.len()} remembered · {forgot.len()} forgot"
                    if let Some(m) = next_due.read().clone() { " · {m}" }
                }
            }
            if !forgot.is_empty() || !remembered.is_empty() {
                div { class: "recap-grid",
                    KanjiRecapList {
                        title: format!("Forgot · {}", forgot.len()),
                        title_class: "section-title error",
                        empty: "Nothing forgotten — clean session.",
                        results: forgot,
                    }
                    KanjiRecapList {
                        title: format!("Remembered · {}", remembered.len()),
                        title_class: "section-title ok",
                        empty: "Nothing remembered this time.",
                        results: remembered,
                    }
                }
            }
            div { class: "row", style: "justify-content: center; gap: 8px; margin-top: 16px;",
                if can_undo {
                    UndoButton { disabled: *rating_in_flight.read(), on_undo: move |_| undo() }
                }
                button { class: "primary", onclick: move |_| load_session(), "Done" }
            }
        };
    };

    let show_back_v = *show_back.read();
    let in_flight = *rating_in_flight.read();
    let is_drill = *drill.read();
    let used_in = words.read().get(&kanji).cloned().unwrap_or_default();
    // The resource keeps its last value until the new lookup lands, so right
    // after a rating it can still hold the previous kanji's entry.
    let entry = info.read().clone().flatten().filter(|k| k.literal == kanji);
    // Same lag as `info`: only the strokes of this kanji.
    let reference = strokes
        .read()
        .clone()
        .flatten()
        .filter(|(k, _)| *k == kanji)
        .map(|(_, s)| s);
    let retrying_v = *retrying.read();
    // The answer shows once revealed, but not while drawing it again.
    let answer_shown = show_back_v && !retrying_v;
    // How the drawing on a revealed writing card measures up.
    let stroke_check = (writing_card && answer_shown)
        .then(|| check_drawing(&drawn.read(), reference.as_deref()))
        .flatten();
    let this_rating = stroke_check.as_ref().map(|c| c.rating());
    let suggested = if *retried.read() {
        *first_rating.read()
    } else {
        this_rating
    };
    // Draws the card again: the answer hidden but for its strokes, traced
    // (the guide can be turned off), checked again on Check.
    let can_guide = reference.is_some();
    let mut retry = move || {
        if !*retried.peek() {
            first_rating.set(this_rating);
            retried.set(true);
        }
        drawn.write().clear();
        guide.set(can_guide);
        retrying.set(true);
    };

    rsx! {
        div { class: "review-card",
            div { class: "row", style: "justify-content: space-between;",
                span { class: "muted", "Card {i + 1} of {total}" }
                span { class: "row",
                    if can_undo {
                        UndoButton { disabled: in_flight, on_undo: move |_| undo() }
                    }
                    if show_back_v {
                        if let Some(k) = &entry {
                            span { class: "muted kanji-facts", "{kanji_facts(k)}" }
                        }
                    }
                    if is_drill {
                        span { class: "badge fail", "Drill" }
                    }
                }
            }
            if writing_card {
                WritingPrompt { kanji, entry: entry.clone(), used_in: used_in.clone() }
                DrawPad {
                    strokes: drawn,
                    revealed: answer_shown,
                    reference: reference.clone(),
                    guide: retrying_v && *guide.read(),
                    check: stroke_check.clone(),
                    on_restart: move |_| retry(),
                }
                if retrying_v {
                    CheckControls {
                        guide_on: guide(),
                        can_guide,
                        on_guide: move |_| guide.toggle(),
                        on_check: move |_| retrying.set(false),
                    }
                } else if answer_shown {
                    div { class: "row draw-pad-actions",
                        button { class: "outline", onclick: move |_| retry(), "Try again" }
                    }
                }
                if answer_shown && reference.is_none() {
                    div { class: "face",
                        div { class: "word kanji-face", "{kanji}" }
                    }
                }
            } else {
                div { class: "face",
                    div { class: "word kanji-face", "{kanji}" }
                }
            }
            if answer_shown {
                if writing_card {
                    KanjiBack { info: entry, used_in }
                } else {
                    // Draw tab for practice: it never changes the rating.
                    KanjiDetail { key: "{kanji}", kanji, info: entry, used_in }
                }
            }
            div { style: "margin-top: 16px;",
                if !show_back_v {
                    ShowAnswerButton { on_reveal: move |_| reveal() }
                } else if !retrying_v {
                    if *retried.read() && suggested.is_some() {
                        div { class: "muted suggested-note", "Suggested from your first try" }
                    }
                    RateButtons { disabled: in_flight, suggested, on_rate: rate }
                }
            }
        }
    }
}

/// `word` with each `kanji` in it blanked out.
fn blank_out(word: &str, kanji: char) -> String {
    word.chars()
        .map(|c| if c == kanji { '〇' } else { c })
        .collect()
}

/// The front of a writing card: one of the user's words with the kanji
/// blanked out, its reading and gloss, and the kanji's own meanings. A kanji
/// no studied word uses anymore is asked by its readings instead.
#[component]
fn WritingPrompt(kanji: char, entry: Option<KanjiEntry>, used_in: Vec<StudiedWord>) -> Element {
    let meanings = entry
        .as_ref()
        .map(|e| {
            e.meanings
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    rsx! {
        div { class: "face writing-prompt",
            if let Some(w) = used_in.first() {
                div { class: "word", "{blank_out(&w.headword, kanji)}" }
                div { class: "reading", "{w.reading}" }
                div { class: "muted", "{w.gloss}" }
            } else if let Some(e) = &entry {
                div { class: "reading", "{e.readings(4)}" }
            }
            if !meanings.is_empty() {
                div { class: "muted writing-meanings", "Kanji: {meanings}" }
            }
        }
    }
}

/// One line of the trouble-kanji list.
#[derive(Clone, PartialEq)]
struct TroubleRow {
    kanji: char,
    entry: Option<KanjiEntry>,
    fails: u32,
    /// Drill sessions this kanji was in, on this device.
    drilled: u32,
}

/// The trouble-kanji card under the start screen: the kanji the user keeps
/// failing, and the button that drills the next batch of them.
#[component]
fn TroubleKanji(
    rows: Vec<TroubleRow>,
    show_all: bool,
    on_toggle_all: EventHandler<()>,
    on_drill: EventHandler<()>,
) -> Element {
    let total = rows.len();
    let drill_label = if total > DRILL_BATCH {
        format!("Drill next {DRILL_BATCH}")
    } else {
        "Drill these".to_string()
    };
    let shown = if show_all {
        total
    } else {
        total.min(DRILL_BATCH)
    };
    rsx! {
        div { class: "card", style: "margin-top: 16px;",
            div { class: "row", style: "justify-content: space-between; margin-bottom: 8px;",
                div { class: "section-title", style: "margin-bottom: 0;", "Trouble kanji · {total}" }
                button { class: "outline", onclick: move |_| on_drill.call(()),
                    Icon { name: IconName::Play, size: 14 }
                    "{drill_label}"
                }
            }
            details { class: "info",
                summary { Icon { name: IconName::Info, size: 13 } "How this works" }
                ul {
                    li { "Kanji you keep failing." }
                    li { "A kanji leaves once a real review schedules it a month or more out." }
                    li { "Drills take {DRILL_BATCH} kanji at a time, least-drilled first." }
                    li { "Drilling never changes a kanji's schedule." }
                }
            }
            div { class: "word-rows",
                for r in rows.into_iter().take(shown) {
                    KanjiRow {
                        key: "{r.kanji}",
                        kanji: r.kanji,
                        entry: r.entry,
                        note: (r.drilled > 0).then(|| format!("drilled {}×", r.drilled)),
                        badge: format!("failed {}×", r.fails),
                        badge_class: "badge fail",
                    }
                }
            }
            if total > DRILL_BATCH {
                div { style: "text-align: center; margin-top: 8px;",
                    button { class: "link",
                        onclick: move |_| on_toggle_all.call(()),
                        if show_all { "Show less" } else { "Show all ({total})" }
                    }
                }
            }
        }
    }
}

#[component]
fn KanjiRecapList(
    title: String,
    title_class: &'static str,
    empty: &'static str,
    results: Vec<KanjiResult>,
) -> Element {
    rsx! {
        div { class: "card",
            div { class: "{title_class}", "{title}" }
            if results.is_empty() {
                div { class: "muted", style: "font-size: 13px;", "{empty}" }
            } else {
                div { class: "word-rows",
                    for r in results {
                        {
                            let badge_class = if r.rating == 1 { "badge fail" } else { "badge" };
                            rsx! {
                                KanjiRow {
                                    key: "{r.id}",
                                    kanji: r.kanji,
                                    entry: r.entry,
                                    badge: rating_label(r.rating).to_string(),
                                    badge_class,
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// One-line kanji summary in the same shape as a word row: the kanji, its
/// first readings, and its first meanings.
#[component]
fn KanjiRow(
    kanji: char,
    entry: Option<KanjiEntry>,
    /// Small muted text before the badge, e.g. "drilled 2×".
    note: Option<String>,
    badge: String,
    badge_class: &'static str,
) -> Element {
    let (reading, gloss) = entry
        .as_ref()
        .map(|k| (k.readings(2), k.gloss(3)))
        .unwrap_or_default();
    rsx! {
        div { class: "word-row",
            span { class: "w", "{kanji}" }
            if !reading.is_empty() {
                span { class: "r", "{reading}" }
            }
            span { class: "g", title: "{gloss}", "{gloss}" }
            if let Some(n) = note {
                span { class: "n", "{n}" }
            }
            span { class: "{badge_class}", "{badge}" }
        }
    }
}

/// Strokes and school grade: secondary, so shown small in the card's
/// corner rather than on the back itself.
fn kanji_facts(k: &KanjiEntry) -> String {
    let mut facts = vec![format!("{} strokes", k.stroke_count)];
    if let Some(g) = crate::kanji_groups::grade_of(k.literal) {
        facts.push(g.label().to_lowercase());
    }
    facts.join(" · ")
}

/// A kanji opened in a list: its details ([`KanjiBack`]), or a pad to
/// practise drawing it ([`DrawPractice`]).
#[component]
pub(crate) fn KanjiDetail(
    kanji: char,
    info: Option<KanjiEntry>,
    used_in: Vec<StudiedWord>,
    /// The page and label the Lookup page's back link returns to; without
    /// it (in review) there's no lookup link.
    #[props(default)]
    lookup_from: Option<(Route, &'static str)>,
) -> Element {
    let mut drawing = use_signal(|| false);
    let d = *drawing.read();
    rsx! {
        div { class: "subtabs",
            for (on, name) in [(false, "Details"), (true, "Draw")] {
                button {
                    class: if on == d { "active" } else { "" },
                    "aria-pressed": on == d,
                    onclick: move |_| drawing.set(on),
                    "{name}"
                }
            }
        }
        if d {
            DrawPractice { kanji }
        } else {
            KanjiBack { info, used_in }
            if let Some((route, label)) = lookup_from {
                LookupLink { kanji, route, label }
            }
        }
    }
}

/// Opens the Lookup page on the words written with `kanji`, its back link
/// returning to `route`.
#[component]
fn LookupLink(kanji: char, route: Route, label: &'static str) -> Element {
    let nav = use_navigator();
    rsx! {
        button {
            class: "link kanji-lookup",
            onclick: move |_| {
                search_on_open(kanji.to_string());
                back_on_lookup(route.clone(), label);
                nav.push(Route::Lookup {});
            },
            "Find words with {kanji} →"
        }
    }
}

/// Back of a kanji card: meanings, readings, and the words
/// under review that use it. Each word folds open to its reading and meaning,
/// closed at first so the card stays about the kanji.
#[component]
pub(crate) fn KanjiBack(info: Option<KanjiEntry>, used_in: Vec<StudiedWord>) -> Element {
    let Some(k) = info else {
        return rsx! { div { class: "muted", style: "text-align: center;", "No dictionary entry for this kanji." } };
    };
    rsx! {
        div { class: "kanji-back",
            div { class: "meanings", "{k.meanings.join(\", \")}" }
            if !k.on_readings.is_empty() {
                div { span { class: "muted", "On: " } "{k.on_readings.join(\"、\")}" }
            }
            if !k.kun_readings.is_empty() {
                div { span { class: "muted", "Kun: " } "{k.kun_readings.join(\"、\")}" }
            }
            if !k.parts.is_empty() {
                KanjiParts { key: "{k.literal}", parts: k.parts.clone() }
            }
            if let Some(m) = &k.mnemonic {
                div { class: "mnemonic", "{m}" }
            }
            if !used_in.is_empty() {
                div { class: "used-in",
                    div { class: "muted", "Your words" }
                    for w in used_in {
                        details { key: "{w.sequence}", class: "used-word",
                            summary { "{w.headword}" }
                            div { class: "used-word-info",
                                if !w.reading.is_empty() {
                                    span { class: "reading", "{w.reading}" }
                                }
                                if !w.gloss.is_empty() {
                                    span { "{w.gloss}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The parts a kanji is built from, one level deep. A part that splits
/// further opens its own parts underneath when tapped.
#[component]
fn KanjiParts(parts: Vec<KanjiPart>) -> Element {
    // Each part's own entry, plus its original's (水 for 氵) as a fallback
    // for the meaning. Keyed by the kanji above, so fetched once per mount.
    let wanted: Vec<char> = parts
        .iter()
        .flat_map(|p| std::iter::once(p.element).chain(p.original))
        .collect();
    let entries = use_resource(move || {
        let wanted = wanted.clone();
        async move { kanji_entries(wanted.into_iter()).await }
    });
    let map = entries.read().clone().unwrap_or_default();
    rsx! {
        div { class: "kanji-parts",
            for (i, p) in parts.into_iter().enumerate() {
                PartChip {
                    // The same part can appear twice (木 in 林).
                    key: "{i}",
                    entry: map.get(&p.element).cloned(),
                    original: p.original.and_then(|o| map.get(&o).cloned()),
                    part: p,
                }
            }
        }
    }
}

#[component]
fn PartChip(part: KanjiPart, entry: Option<KanjiEntry>, original: Option<KanjiEntry>) -> Element {
    let mut open = use_signal(|| false);
    // A variant's own entry can be empty or only say "radical number 9"
    // (亻); its original (人) has the real meaning. A few meanings, not just
    // the first: the link is often in a later one (或 is "some", but also
    // "or", which is what makes 惑 click).
    let meaning = [&entry, &original]
        .into_iter()
        .flatten()
        .map(|e| part_meanings(&e.meanings))
        .find(|m| !m.is_empty())
        .map(|m| m.into_iter().take(3).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    let sub = entry.map(|e| e.parts).unwrap_or_default();
    // Radical and sound are marked on the chip's edges (see theme.rs), not
    // spelled out; the glyph's tooltip names them.
    let roles = [(part.radical, "radical"), (part.phonetic, "sound")];
    let role_title = roles
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join(" · ");
    let mut class = String::from("part");
    for (on, name) in roles {
        if on {
            class.push(' ');
            class.push_str(name);
        }
    }
    let body = rsx! {
        span { class: "el", title: "{role_title}", "{part.element}" }
        if !meaning.is_empty() {
            span { class: "m", title: "{meaning}", "{meaning}" }
        }
    };
    rsx! {
        div { class: "kanji-part",
            if sub.is_empty() {
                div { class: "{class}", {body} }
            } else {
                button {
                    class: if open() { "{class} open" } else { "{class}" },
                    title: "Show its parts",
                    onclick: move |_| open.toggle(),
                    {body}
                }
                if open() {
                    KanjiParts { parts: sub }
                }
            }
        }
    }
}
