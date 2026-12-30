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
use crate::idb::{Deck, KanjiMode, count_due_kanji, get_due_kanji_cards};
use crate::kanji_deck::ensure_kanji_cards;
use crate::settings::load as load_settings;
use crate::srs::{
    DRILL_BATCH, TROUBLE_EXIT_INTERVAL_DAYS, TROUBLE_MIN_FAILS, TroubleWord, now_ms,
    pick_drill_batch, trouble_kanji,
};
use crate::studied::StudiedWord;
use crate::sync::{deck_changed, use_reload_on_sync};
use crate::types::{CardDirection, CardItem, CardStatus, SrsCard};

use super::lookup::{back_on_lookup, search_on_open};
use super::review::shuffle;
use super::review_common::{
    RateButtons, ShowAnswerButton, UndoButton, rating_label, use_review_shortcuts,
};
use super::review_screens::{
    AllCaughtUp, Answer, RowText, TroubleKind, TroubleList, TroubleRow, recap, use_mode_start,
};
use super::review_session::{next_due_message, use_review_session};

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
    let modes = use_mode_start::<KanjiMode>();
    let session = use_review_session::<Answer>();
    let (due, idx, mut show_back) = (session.cards, session.idx, session.show_back);
    let (started, drill) = (session.started, session.drill);
    let mut next_due = session.next_due;
    let mut load_error = use_signal(|| Option::<String>::None);
    // Kanji → the studied words using it, for the back of the card.
    let mut words = use_signal(HashMap::<char, Vec<StudiedWord>>::new);
    // Kanji cards outlive their words, so the deck can hold cards even when no
    // current word has kanji.
    let mut has_deck = use_signal(|| false);
    let mut trouble = use_signal(Vec::<(TroubleWord, Option<KanjiEntry>)>::new);
    // Drill counts from the answer log, which rotate the batch a drill picks.
    let mut drilled = use_signal(HashMap::<CardItem, u32>::new);
    let mut show_all_trouble = use_signal(|| false);

    let load_session = move || {
        let load = session.begin_load();
        spawn(async move {
            let kanji_cards: Vec<SrsCard> = match Deck::load().await {
                Ok(mut deck) => {
                    let ensured = ensure_kanji_cards(&mut deck).await;
                    if !session.is_current(load) {
                        // Cards it added still count, whoever loads next.
                        if ensured.is_ok() {
                            deck_changed();
                        }
                        return;
                    }
                    match ensured {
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
            let m = modes.current();
            let cards: Vec<SrsCard> = get_due_kanji_cards(now_ms(), m)
                .await
                .unwrap_or_default()
                .into_iter()
                .take(settings.max_session_cards as usize)
                .collect();
            let due_counts = count_due_kanji(now_ms()).await.unwrap_or_default();
            if !session.is_current(load) {
                return;
            }
            modes.set_counts(due_counts);
            has_deck.set(!kanji_cards.is_empty());
            session.reset(cards);
            let of_mode: Vec<SrsCard> =
                kanji_cards.iter().filter(|c| m.takes(c)).cloned().collect();
            next_due.set(next_due_message(&of_mode, now_ms()));
            let list = trouble_kanji(&kanji_cards, TROUBLE_MIN_FAILS, TROUBLE_EXIT_INTERVAL_DAYS);
            let mut entries =
                kanji_entries(list.iter().filter_map(|t| t.cards.first()?.kanji_char())).await;
            let counts = drill_log::load().await;
            if !session.is_current(load) {
                return;
            }
            trouble.set(
                list.into_iter()
                    .map(|t| {
                        let e = t.cards.first().and_then(SrsCard::kanji_char);
                        let e = e.and_then(|k| entries.remove(&k));
                        (t, e)
                    })
                    .collect(),
            );
            drilled.set(counts);
            modes.finish_load(session);
        });
    };

    // Reload on mount and whenever a sync lands, but not mid-session.
    use_reload_on_sync(move || {
        if !*started.peek() {
            load_session();
        }
    });

    let start_drill = move |_| {
        let list: Vec<TroubleWord> = trouble.read().iter().map(|(t, _)| t.clone()).collect();
        let cards: Vec<SrsCard> = pick_drill_batch(&list, &drilled.read(), DRILL_BATCH)
            .into_iter()
            .flat_map(|t| t.cards.iter().cloned())
            .collect();
        session.start_drill(shuffle(cards));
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
        if *retrying.peek() {
            return;
        }
        let Some(card) = session.ratable() else {
            return;
        };
        let Some(kanji) = card.kanji_char() else {
            return;
        };
        let entry = info.peek().clone().flatten().filter(|k| k.literal == kanji);
        let result = Answer {
            id: card.id,
            text: row_text(kanji, entry.as_ref()),
            rating: r,
            badge: rating_label(r).to_owned(),
        };
        let m = modes.current();
        session.rate(r, Some(result), move |c| m.takes(c), |_| ());
    };

    let undo = move || session.undo(|| ());

    use_review_shortcuts(move || session.on_card(), show_back, reveal, rate, undo);
    let can_undo = session.can_undo();

    if !modes.is_loaded() {
        return rsx! { div { class: "loading", "Building kanji deck…" } };
    }

    let cards = due.read();
    let i = *idx.read();
    let total = cards.len();

    if !*started.read() {
        let deck_empty = !*has_deck.read();
        return rsx! {
            if let Some(e) = load_error.read().clone() {
                div { class: "card error", "Couldn't update the kanji deck: {e}" }
            }
            if modes.any_due() {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Play, size: 44 } }
                    div { class: "headline", "Review kanji" }
                    {modes.picker(move |m| modes.start(m, session, load_session))}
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
                AllCaughtUp { next_due: next_due.read().clone(), none: "No kanji due right now." }
            }
            if !trouble.read().is_empty() {
                TroubleList {
                    kind: TroubleKind::Kanji,
                    rows: trouble
                        .read()
                        .iter()
                        .filter_map(|(t, e)| {
                            let kanji = t.cards.first()?.kanji_char()?;
                            let n = drilled.read().get(&t.item).copied().unwrap_or(0);
                            Some(TroubleRow {
                                key: kanji.to_string(),
                                text: row_text(kanji, e.as_ref()),
                                fails: t.fails,
                                drilled: n,
                            })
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
        return recap(session, undo, load_session);
    };

    let show_back_v = *show_back.read();
    let in_flight = *session.saving.read();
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
    // Draws the card again: the answer hidden, the pad empty (the guide can
    // be turned on), checked again on Check.
    let can_guide = reference.is_some();
    let mut retry = move || {
        if !*retried.peek() {
            first_rating.set(this_rating);
            retried.set(true);
        }
        drawn.write().clear();
        guide.set(false);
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
                    RateButtons {
                        disabled: in_flight,
                        suggested,
                        failed: *session.save_failed.read(),
                        on_rate: rate,
                    }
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

/// One-line kanji summary: the kanji, its first readings, and its first
/// meanings.
fn row_text(kanji: char, entry: Option<&KanjiEntry>) -> RowText {
    let (reading, gloss) = entry
        .map(|k| (k.readings(2), k.gloss(3)))
        .unwrap_or_default();
    RowText {
        head: kanji.to_string(),
        reading,
        gloss,
        ja: false,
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
/// practise drawing it ([`DrawPractice`]), its guide shown except in review.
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
            DrawPractice { kanji, guide_on: lookup_from.is_some() }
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
    // Radical and sound are marked on the chip's edges (see base.css), not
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
