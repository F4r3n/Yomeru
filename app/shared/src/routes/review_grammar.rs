//! The Grammar tab of the Review page: the grammar points added from the
//! Lookup page, two cards each. Recognition shows how the pattern attaches
//! and an example using it, and asks its meaning; production shows an
//! example's English and the meaning line, and the user writes the Japanese
//! (the phase-4 doc). A session takes either kind, or both mixed
//! ([`GrammarMode`]). Scheduling is the same FSRS path words use.

use std::collections::HashMap;

use dioxus::prelude::*;

use crate::audio::example_audio_url;
use crate::dict::{grammar_by_seq, grammar_check, sentence_words};
use crate::example_words::TappableExample;
use crate::grammar::{
    AnswerCheck, Diff, Example, GrammarEntry, Jlpt, Misuse, Register, Span, Verdict, WordHint,
    bare_formation, closest_also, hint_words, plain, register, sentence_diff, topic_is_optional,
    word_notes,
};
use crate::icons::{Icon, IconName};
use crate::idb::{
    GrammarMode, count_due_grammar, ensure_grammar_production_cards, get_all_cards,
    get_due_grammar_cards,
};
use crate::platform::SentenceWord;
use crate::routes::lookup_grammar::GrammarEntryCard;
use crate::settings::load as load_settings;
use crate::srs::now_ms;
use crate::sync::use_reload_on_sync;
use crate::types::{CardDirection, SrsCard};

use super::lookup_grammar::{ExampleList, GrammarExplanation, Struck};
use super::review_common::{
    RateButtons, ShowAnswerButton, UndoButton, rating_label, use_review_shortcuts,
};
use super::review_screens::{AllCaughtUp, Answer, RowText, recap, use_mode_start};
use super::review_session::{next_due_message, use_review_session};

/// Examples the back of a recognition card shows.
const BACK_EXAMPLES: usize = 2;

/// Where the production card on screen stands. Reset for each card.
#[derive(Clone, Default, PartialEq)]
struct Attempt {
    /// The answer last told it misuses the point.
    misused: Option<String>,
    /// What the back says of an answer kept after that.
    kept: Option<String>,
    answer: String,
    /// The last check's outcome, for the banner.
    verdict: Option<Verdict>,
    /// A check is on its way.
    checking: bool,
    /// A hint was shown: the formation or the words.
    hinted: bool,
    /// The formation hint is showing.
    formation: bool,
    /// The words hint: `Some` once loaded.
    words: Option<Vec<WordHint>>,
    /// The words hint is on its way.
    words_loading: bool,
    /// The check found the point (or the user says the answer was right).
    accepted: bool,
}

impl Attempt {
    /// The highest rating the card can take: any hint caps it at Hard, the
    /// reference shown before a correct answer at Again.
    fn max_rating(&self) -> u8 {
        match (self.accepted, self.hinted) {
            (true, false) => 4,
            (true, true) => 2,
            (false, _) => 1,
        }
    }

    /// The highest rating once the answer shows. Nothing typed is an
    /// answer given in the head: no check, the user rates it, but a hint
    /// still caps it at Hard.
    fn cap(&self) -> u8 {
        match (self.answer.trim().is_empty(), self.hinted) {
            (false, _) => self.max_rating(),
            (true, true) => 2,
            (true, false) => 4,
        }
    }
}

/// Whether the production card of `point` has an answer field: not for a
/// point the check can't find.
fn checkable(point: &GrammarEntry) -> bool {
    point.check != AnswerCheck::SelfGraded
}

/// The example a card shows, picked anew each session so the sentence
/// can't be learned by heart.
fn pick_example(count: usize, seed: u64, position: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let mixed = seed
        .wrapping_add(position as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    (mixed >> 32) as usize % count
}

#[component]
pub(crate) fn GrammarReview() -> Element {
    let modes = use_mode_start::<GrammarMode>();
    let session = use_review_session::<Answer>();
    let (due, idx, mut show_back) = (session.cards, session.idx, session.show_back);
    let (started, mut next_due) = (session.started, session.next_due);
    // The example each card of `due` shows, by position.
    let mut prompts = use_signal(Vec::<usize>::new);
    // Card sequence → its point. Cards whose point left the dictionary are
    // kept out of `due` (their schedule is kept).
    let mut points = use_signal(HashMap::<u32, GrammarEntry>::new);
    let mut attempt = use_signal(Attempt::default);
    let mut has_deck = use_signal(|| false);
    // The card whose full explanation is open on the back. Keyed by id, so
    // it closes by itself once the session moves on (or undo steps back).
    let mut full_for = use_signal(|| Option::<String>::None);

    let load_session = move || {
        let load = session.begin_load();
        spawn(async move {
            let settings = load_settings();
            if let Err(e) = ensure_grammar_production_cards().await {
                warn!("ensure_grammar_production_cards failed: {e}");
            }
            let m = modes.current();
            let cards = get_due_grammar_cards(now_ms(), m).await.unwrap_or_default();
            let seqs: Vec<u32> = cards.iter().filter_map(SrsCard::grammar_seq).collect();
            let found = match grammar_by_seq(&seqs).await {
                Ok(v) => v,
                Err(e) => {
                    warn!("grammar_by_seq({} due cards) failed: {e}", seqs.len());
                    Vec::new()
                }
            };
            let map: HashMap<u32, GrammarEntry> = seqs
                .into_iter()
                .zip(found)
                .filter_map(|(s, e)| Some((s, e?)))
                .collect();
            // A production card needs an example to prompt with.
            let cards: Vec<SrsCard> = cards
                .into_iter()
                .filter(|c| {
                    c.grammar_seq().and_then(|s| map.get(&s)).is_some_and(|p| {
                        c.direction != CardDirection::Production || !p.examples.is_empty()
                    })
                })
                .take(settings.max_session_cards as usize)
                .collect();
            let seed = now_ms() as u64;
            let picks: Vec<usize> = cards
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let n = c
                        .grammar_seq()
                        .and_then(|s| map.get(&s))
                        .map_or(0, |p| p.examples.len());
                    pick_example(n, seed, i)
                })
                .collect();
            let due_counts = count_due_grammar(now_ms()).await.unwrap_or_default();
            let mut all = get_all_cards().await.unwrap_or_default();
            if !session.is_current(load) {
                return;
            }
            points.set(map);
            prompts.set(picks);
            attempt.set(Attempt::default());
            modes.set_counts(due_counts);
            all.retain(SrsCard::is_grammar);
            has_deck.set(!all.is_empty());
            all.retain(|c| m.takes(c));
            session.reset(cards);
            next_due.set(next_due_message(&all, now_ms()));
            modes.finish_load(session);
        });
    };

    // Reload on mount and whenever a sync lands, but not mid-session.
    use_reload_on_sync(move || {
        if !*started.peek() {
            load_session();
        }
    });

    // Shows the back. On a production card, before the point was found,
    // that is the reference shown: the rating is capped at Again.
    let mut reveal = move || show_back.set(true);

    let mut check = move || {
        let a = attempt.peek().clone();
        if a.checking || a.answer.trim().is_empty() || *show_back.peek() {
            return;
        }
        let Some(point) = due
            .peek()
            .get(*idx.peek())
            .and_then(SrsCard::grammar_seq)
            .and_then(|s| points.peek().get(&s).cloned())
        else {
            return;
        };
        attempt.with_mut(|a| a.checking = true);
        let card_at = *idx.peek();
        spawn(async move {
            let verdict = grammar_check(point.id.as_str(), &a.answer).await;
            // The user moved on (or undid) while the check ran.
            if *idx.peek() != card_at || *show_back.peek() {
                return;
            }
            let verdict = match verdict {
                Ok(v) => v,
                Err(e) => {
                    warn!("grammar_check({}) failed: {e}", point.id);
                    // No check to go by: the user grades.
                    Verdict::SelfGraded
                }
            };
            // The same answer again: the user stands by it.
            let kept = match &verdict {
                Verdict::Misused { why, .. }
                    if attempt.peek().misused.as_ref() == Some(&a.answer) =>
                {
                    Some(kept_note(point.name(), *why))
                }
                _ => None,
            };
            let verdict = if kept.is_some() {
                Verdict::Accepted
            } else {
                verdict
            };
            let found = matches!(verdict, Verdict::Accepted | Verdict::SelfGraded);
            let misused = matches!(verdict, Verdict::Misused { .. }).then_some(a.answer);
            attempt.with_mut(|a| {
                a.misused = misused;
                a.kept = kept;
                a.checking = false;
                a.accepted = found;
                a.verdict = Some(verdict);
            });
            if found {
                show_back.set(true);
            }
        });
    };

    // Loads the words hint of the card on screen.
    let mut show_words = move || {
        let a = attempt.peek().clone();
        if a.words.is_some() || a.words_loading || *show_back.peek() {
            return;
        }
        let i = *idx.peek();
        let example = due
            .peek()
            .get(i)
            .and_then(SrsCard::grammar_seq)
            .and_then(|s| points.peek().get(&s).cloned())
            .and_then(|p| {
                let k = *prompts.peek().get(i)?;
                p.examples.get(k).cloned()
            });
        let Some(example) = example else {
            return;
        };
        attempt.with_mut(|a| {
            a.hinted = true;
            a.words_loading = true;
        });
        spawn(async move {
            let words = sentence_words(&plain(&example.ja)).await;
            if *idx.peek() != i {
                return;
            }
            let hints = match words {
                Ok(w) => hint_words(&w, &example),
                Err(e) => {
                    warn!("sentence_words failed: {e}");
                    Vec::new()
                }
            };
            attempt.with_mut(|a| {
                a.words_loading = false;
                a.words = Some(hints);
            });
        });
    };

    // The rating cap of the card on screen.
    let max_rating = move || -> u8 {
        let cards = due.peek();
        let Some(card) = cards.get(*idx.peek()) else {
            return 4;
        };
        if card.direction != CardDirection::Production {
            return 4;
        }
        let point = card
            .grammar_seq()
            .and_then(|s| points.peek().get(&s).cloned());
        match point {
            Some(p) if checkable(&p) => attempt.peek().cap(),
            _ => 4,
        }
    };

    let rate = move |r: u8| {
        let Some(card) = session.ratable().filter(|_| r <= max_rating()) else {
            return;
        };
        let Some(point) = card
            .grammar_seq()
            .and_then(|s| points.peek().get(&s).cloned())
        else {
            return;
        };
        let result = Answer {
            id: card.id,
            text: RowText {
                head: point.name().to_owned(),
                reading: String::new(),
                gloss: point.meaning,
                ja: true,
            },
            rating: r,
            badge: rating_label(r).to_owned(),
        };
        let m = modes.current();
        session.rate(
            r,
            Some(result),
            move |c| m.takes(c),
            move |_| attempt.set(Attempt::default()),
        );
    };

    let undo = move || session.undo(move || attempt.set(Attempt::default()));

    use_review_shortcuts(move || session.on_card(), show_back, reveal, rate, undo);
    let can_undo = session.can_undo();

    if !modes.is_loaded() {
        return rsx! { div { class: "loading", "Loading grammar…" } };
    }

    let cards = due.read();
    let i = *idx.read();
    let total = cards.len();

    if !*started.read() {
        return rsx! {
            if modes.any_due() {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Play, size: 44 } }
                    div { class: "headline", "Review grammar" }
                    {modes.picker(move |m| modes.start(m, session, load_session))}
                }
            } else if !*has_deck.read() {
                div { class: "empty-state",
                    div { class: "glyph", Icon { name: IconName::Sparkles, size: 44 } }
                    div { class: "headline", "No grammar yet" }
                    div { class: "helper",
                        "Pick points from Grammar → Coverage, N5 being the easiest, then accept them in Grammar → Staged."
                    }
                    button { class: "primary",
                        onclick: move |_| {
                            *crate::routes::grammar_coverage::LEVEL.write() =
                                crate::routes::grammar_coverage::Tab::Level(Jlpt::N5);
                            navigator().push(crate::app::Route::GrammarCoverage {});
                        },
                        "Start with N5 grammar"
                    }
                }
            } else {
                AllCaughtUp { next_due: next_due.read().clone(), none: "No grammar due right now." }
            }
        };
    }

    let card = cards.get(i).cloned();
    let point = card
        .as_ref()
        .and_then(SrsCard::grammar_seq)
        .and_then(|s| points.read().get(&s).cloned());
    let (Some(card), Some(point)) = (card, point) else {
        return recap(session, undo, load_session);
    };

    let show_back_v = *show_back.read();
    let in_flight = *session.saving.read();
    let failed = *session.save_failed.read();
    let production = card.direction == CardDirection::Production;
    let full_open = full_for.read().as_deref() == Some(card.id.as_str());
    let card_id = card.id.clone();

    let header = rsx! {
        div { class: "row", style: "justify-content: space-between;",
            span { class: "muted",
                "Card {i + 1} of {total}"
                if production { " · Writing" }
            }
            span { class: "row",
                if can_undo {
                    UndoButton { disabled: in_flight, on_undo: move |_| undo() }
                }
                if show_back_v {
                    span { class: "freq-badge", "{point.badge()}" }
                }
            }
        }
    };

    if production {
        let example = prompts
            .read()
            .get(i)
            .and_then(|&k| point.examples.get(k).cloned())
            .unwrap_or_default();
        let typing = checkable(&point);
        let a = attempt.read().clone();
        let cap = if typing { a.cap() } else { 4 };
        return rsx! {
            div { class: "review-card",
                {header}
                div { class: "face grammar-prompt",
                    div { class: "grammar-prompt-en", "{example.en}" }
                    div { class: "muted grammar-prompt-meaning", "{point.meaning}" }
                }
                if a.formation || show_back_v {
                    ul { class: "grammar-patterns", lang: "ja",
                        for (k, line) in point.formation.iter().enumerate() {
                            li { key: "{k}", Struck { text: line.clone() } }
                        }
                    }
                }
                if let Some(words) = a.words.clone() {
                    WordHints { words }
                }
                if !show_back_v {
                    if typing {
                        ProductionInput {
                            pattern: point.name().to_owned(),
                            attempt,
                            on_check: move |_| check(),
                            on_hint: move |_| attempt.with_mut(|a| {
                                a.hinted = true;
                                a.formation = true;
                            }),
                            on_words: move |_| show_words(),
                            on_reveal: move |_| reveal(),
                        }
                    } else {
                        div { class: "review-actions",
                            ShowAnswerButton { on_reveal: move |_| reveal() }
                        }
                    }
                } else {
                    ProductionBack {
                        point: point.clone(),
                        example,
                        answer: if typing { a.answer.clone() } else { String::new() },
                        accepted: matches!(a.verdict, Some(Verdict::Accepted)),
                        kept: a.kept.clone(),
                    }
                    if typing && !a.accepted && !a.answer.trim().is_empty() {
                        // The check can miss a valid sentence: the user is
                        // the judge, and only cheats themselves.
                        button { class: "link",
                            onclick: move |_| attempt.with_mut(|a| a.accepted = true),
                            "My answer was right"
                        }
                    }
                    if cap < 4 {
                        div { class: "muted grammar-cap",
                            if cap == 1 {
                                "The answer was shown: Again."
                            } else {
                                "With a hint: Again or Hard."
                            }
                        }
                    }
                    div { class: "review-actions",
                        RateButtons { disabled: in_flight, max: cap, failed, on_rate: rate }
                    }
                }
            }
        };
    }

    // The front's example, picked anew each session; the back shows it first.
    let shown = prompts.read().get(i).copied().unwrap_or(0);
    let front_example = point.examples.get(shown).cloned();
    let back_examples: Vec<Example> = front_example
        .iter()
        .cloned()
        .chain(
            point
                .examples
                .iter()
                .enumerate()
                .filter(|&(k, _)| k != shown)
                .map(|(_, e)| e.clone()),
        )
        .take(BACK_EXAMPLES)
        .collect();

    rsx! {
        div { class: "review-card",
            {header}
            div { class: "face",
                div { class: "grammar-formation", lang: "ja",
                    for (k, line) in point.formation.iter().enumerate() {
                        div { key: "{k}", Struck { text: bare_formation(line).to_owned() } }
                    }
                }
                if !point.reading.is_empty() {
                    div { class: "reading", lang: "ja", "{point.reading}" }
                }
                if !point.covers.is_empty() {
                    div { class: "pattern-covers", lang: "ja", {point.covers.join("・")} }
                }
                if let Some(ex) = front_example {
                    div { class: "grammar-front-example", lang: "ja",
                        for (k, span) in ex.ja.iter().enumerate() {
                            match span {
                                Span::Highlight { text } => rsx! { mark { key: "{k}", "{text}" } },
                                Span::Text { text } => rsx! { span { key: "{k}", "{text}" } },
                            }
                        }
                    }
                }
            }
            if show_back_v {
                div { class: "grammar-back",
                    div { class: "gloss grammar-back-meaning", "{point.meaning}" }
                    if full_open {
                        GrammarExplanation { entry: point.clone() }
                    } else if !back_examples.is_empty() {
                        ExampleList { examples: back_examples }
                    }
                    button {
                        class: "link",
                        onclick: move |_| {
                            let open = full_for.peek().as_deref() == Some(card_id.as_str());
                            full_for.set(if open { None } else { Some(card_id.clone()) });
                        },
                        if full_open { "Hide full explanation ▴" } else { "Full explanation ▾" }
                    }
                }
            }
            div { class: "review-actions",
                if !show_back_v {
                    ShowAnswerButton { on_reveal: move |_| reveal() }
                } else {
                    RateButtons { disabled: in_flight, failed, on_rate: rate }
                }
            }
        }
    }
}

/// What an answer that uses `pattern` where it can't go is told.
pub(super) fn misused_note(pattern: &str, why: Misuse, instead: Option<&str>) -> String {
    let rule = match why {
        Misuse::LeadsTo(mood) => format!("can\u{2019}t lead to {}", mood.phrase()),
        Misuse::TwoSubjects => "needs the same person in both halves".to_owned(),
    };
    let use_instead = instead.map_or(String::new(), |i| format!(": use {i} there"));
    format!("{pattern} {rule}{use_instead}. Change it, or check again to keep it.")
}

/// What the back says of an answer the user kept after [`misused_note`].
fn kept_note(pattern: &str, why: Misuse) -> String {
    let rule = match why {
        Misuse::LeadsTo(mood) => format!("can\u{2019}t lead to {}", mood.phrase()),
        Misuse::TwoSubjects => "needs the same person in both halves".to_owned(),
    };
    format!("Kept as you wrote it: {pattern} usually {rule}.")
}

/// The front of a typed production card: the answer field, the check's
/// banner, the hint and the give-up.
#[component]
fn ProductionInput(
    /// The card's point.
    pattern: String,
    attempt: Signal<Attempt>,
    on_check: EventHandler<()>,
    on_hint: EventHandler<()>,
    on_words: EventHandler<()>,
    on_reveal: EventHandler<()>,
) -> Element {
    let a = attempt.read().clone();
    let empty = a.answer.trim().is_empty();
    let banner = a.verdict.as_ref().and_then(|v| match v {
        Verdict::Close { related } => Some((
            "close",
            format!(
                "{} works here too, but this card practises another point. Try again.",
                related.name()
            ),
        )),
        Verdict::Other { found } => {
            let used: Vec<&str> = found.iter().map(|r| r.name()).collect();
            Some((
                "miss",
                format!(
                    "You used {}. This card asks for another point.",
                    used.join(", ")
                ),
            ))
        }
        Verdict::Misused { why, instead } => Some((
            "close",
            misused_note(&pattern, *why, instead.as_ref().map(|r| r.name())),
        )),
        Verdict::NotFound => Some(("miss", "The card's point isn't in your answer yet.".into())),
        Verdict::Accepted | Verdict::SelfGraded => None,
    });
    rsx! {
        div { class: "grammar-answer",
            input {
                r#type: "text",
                lang: "ja",
                class: "grammar-answer-input",
                placeholder: "Write it, or Enter to answer in your head",
                autocomplete: "off",
                autofocus: true,
                "aria-label": "Your answer in Japanese",
                value: "{a.answer}",
                oninput: move |e| {
                    let text = e.value();
                    attempt.with_mut(|a| a.answer = text);
                },
                onkeydown: move |e| {
                    // Enter also ends an IME composition: that one isn't a
                    // submit.
                    if e.key() == Key::Enter && !e.is_composing() {
                        e.prevent_default();
                        // Nothing typed: answered in the head.
                        if attempt.peek().answer.trim().is_empty() {
                            on_reveal.call(());
                        } else {
                            on_check.call(());
                        }
                    }
                },
            }
            if let Some((class, text)) = banner {
                div { class: "grammar-verdict {class}", role: "status", "{text}" }
            }
            div { class: "row grammar-answer-actions",
                if !a.formation {
                    button { class: "outline", onclick: move |_| on_hint.call(()), "Formation" }
                }
                if a.words.is_none() {
                    button { class: "outline", disabled: a.words_loading,
                        onclick: move |_| on_words.call(()),
                        if a.words_loading { "Words…" } else { "Words" }
                    }
                }
                // Nothing typed: the main button shows the answer (answered
                // in the head), as Enter does. Typed: it checks, and the
                // link gives up.
                if empty {
                    button { class: "primary", onclick: move |_| on_reveal.call(()),
                        "Show answer"
                        kbd { "aria-hidden": "true", "Enter" }
                    }
                } else {
                    button { class: "link", onclick: move |_| on_reveal.call(()), "Show answer" }
                    button { class: "primary",
                        disabled: a.checking,
                        onclick: move |_| on_check.call(()),
                        if a.checking { "Checking…" } else { "Check" }
                        kbd { "aria-hidden": "true", "Enter" }
                    }
                }
            }
        }
    }
}

/// The words hint: each word's dictionary form, reading and meaning.
#[component]
pub(super) fn WordHints(words: Vec<WordHint>) -> Element {
    rsx! {
        if words.is_empty() {
            div { class: "muted grammar-words-none", "No words to hint here." }
        } else {
            ul { class: "grammar-words",
                for (k, w) in words.into_iter().enumerate() {
                    li { key: "{k}",
                        span { class: "w", lang: "ja", "{w.word}" }
                        if !w.reading.is_empty() {
                            span { class: "r", lang: "ja", "{w.reading}" }
                        }
                        span { class: "g", "{w.gloss}" }
                    }
                }
            }
        }
    }
}

/// The back of a production card: the user's answer and the reference,
/// with what one has and the other lacks marked ([`sentence_diff`]), the
/// point marked in the reference, and the point. `accepted`: the check
/// found the point in the answer; politeness alone is then not marked.
#[component]
pub(super) fn ProductionBack(
    point: GrammarEntry,
    example: Example,
    answer: String,
    accepted: bool,
    /// Said instead of "right", of an answer kept against the check.
    #[props(default)]
    kept: Option<String>,
    /// Only the sentences, for training, which says the rest itself: the
    /// answer when it differs, and the reference.
    #[props(default)]
    compact: bool,
) -> Element {
    let reference = plain(&example.ja);
    let typed = !answer.trim().is_empty();
    // The words of the answer and of each sentence it is compared with, so
    // a word is compared by its reading (持って来て, 持ってきて). All or
    // none: until they come, or if one fails, chars are compared as typed.
    let (typed_answer, shown) = (answer.clone(), example.clone());
    let words = use_resource(use_reactive!(|(typed_answer, shown)| async move {
        let (answer, example) = (typed_answer, shown);
        if answer.trim().is_empty() {
            return None;
        }
        let sentences = std::iter::once(answer)
            .chain(std::iter::once(plain(&example.ja)))
            .chain(example.also);
        let mut out: HashMap<String, Vec<SentenceWord>> = HashMap::new();
        for s in sentences {
            let found = sentence_words(&s).await.ok()?;
            out.insert(s, found);
        }
        Some(out)
    }));
    let words = words.read().clone().flatten();
    let optional_topic = topic_is_optional(&example);
    let diff = |a: &str, b: &str| -> Diff {
        let found = |s: &str| words.as_ref().and_then(|w| w.get(s)).map(Vec::as_slice);
        let d = sentence_diff(a, found(a), b, found(b), optional_topic);
        match (found(a), found(b)) {
            (Some(wa), Some(wb)) if accepted => d.allow_either_tone(a, wa, b, wb),
            _ => d,
        }
    };
    // Another correct answer of the example, when the answer is closer to
    // it: the marks are then against it, and the reference is shown plain.
    let also = if typed {
        closest_also(&answer, &example, diff).map(str::to_owned)
    } else {
        None
    };
    let compared = also.as_deref().unwrap_or(&reference);
    let d = if typed {
        diff(&answer, compared)
    } else {
        Diff::default()
    };
    // The point's chars in the reference.
    let in_point: Vec<bool> = example
        .ja
        .iter()
        .flat_map(|span| {
            let on = matches!(span, Span::Highlight { .. });
            std::iter::repeat_n(on, span.text().chars().count())
        })
        .collect();
    // The English rarely says how polite to be: a note on an accepted answer, never a miss.
    let register_note = if compact || kept.is_some() || !(typed && accepted) {
        None
    } else {
        match (register(&answer), register(compared)) {
            (Register::Polite, Register::Plain) => Some(
                "The reference is casual (plain forms, だ); you wrote it politely (です/ます). Both are right.",
            ),
            (Register::Plain, Register::Polite) => Some(
                "The reference is polite (です/ます); you wrote it casually (plain forms, だ). Both are right.",
            ),
            _ => None,
        }
    };
    let tone_notes = match words.as_ref().map(|w| (w.get(&answer), w.get(compared))) {
        Some((Some(a), Some(b))) if typed && !compact => {
            let in_point: &[bool] = if also.is_none() { &in_point } else { &[] };
            word_notes(&answer, a, compared, b, in_point, &d)
        }
        _ => Vec::new(),
    };
    // A check-accepted answer says so: the marks alone don't show it's right.
    let accepted_note = if typed && accepted && kept.is_none() && !compact {
        Some(if !has_marks(&d) {
            if d.tone {
                "✓ Right: only the politeness differs."
            } else if also.is_some() {
                "✓ Matches another correct answer."
            } else {
                "✓ Matches the reference."
            }
        } else {
            "✓ The grammar point is right. The marks show where your sentence differs from the reference."
        })
    } else {
        None
    };
    // The class of a char: marked, left out of the comparison, or neither.
    let class = |flags: &[bool],
                 optional: &Option<std::ops::Range<usize>>,
                 k: usize,
                 marked: &'static str| {
        if optional.as_ref().is_some_and(|r| r.contains(&k)) {
            "diff-optional"
        } else if flags.get(k).copied().unwrap_or(false) {
            marked
        } else {
            ""
        }
    };
    let answer_runs = runs(&answer, |k| class(&d.a, &d.a_optional, k, "diff-extra"));
    let also_runs = also
        .as_deref()
        .map(|a| runs(a, |k| class(&d.b, &d.b_optional, k, "diff-missing")));
    let reference_runs = runs(&reference, |k| {
        (
            if also.is_none() {
                class(&d.b, &d.b_optional, k, "diff-missing")
            } else {
                ""
            },
            in_point.get(k).copied().unwrap_or(false),
        )
    });
    let show_answer = typed && !(compact && !has_marks(&d) && !d.tone && also.is_none());
    rsx! {
        div { class: "grammar-back",
            if let Some(note) = &kept {
                div { class: "grammar-verdict close", role: "status", "{note}" }
            }
            if let Some(note) = accepted_note {
                div { class: "grammar-verdict ok", role: "status", "{note}" }
            }
            if show_answer {
                div { class: "grammar-your-answer",
                    div { class: "muted", "Your answer" }
                    div { class: "jp", lang: "ja",
                        for (k, (text, class)) in answer_runs.into_iter().enumerate() {
                            span { key: "{k}", class, "{text}" }
                        }
                    }
                }
            }
            if let Some(also_runs) = also_runs {
                div { class: "grammar-your-answer",
                    div { class: "muted", "Also correct" }
                    div { class: "jp", lang: "ja",
                        for (k, (text, class)) in also_runs.into_iter().enumerate() {
                            span { key: "{k}", class, "{text}" }
                        }
                    }
                }
            }
            div { class: "grammar-examples",
                div { class: "grammar-example",
                    if show_answer {
                        div { class: "muted", "Reference" }
                    }
                    TappableExample {
                        parts: reference_runs
                            .iter()
                            .map(|(text, (_, point_part))| (text.clone(), *point_part))
                            .collect::<Vec<_>>(),
                        classes: reference_runs.iter().map(|(_, (class, _))| *class).collect::<Vec<_>>(),
                        en: example.en.clone(),
                        audio: example_audio_url(&example.audio),
                    }
                }
            }
            if let Some(note) = register_note {
                div { class: "grammar-verdict register", "{note}" }
            }
            for note in tone_notes {
                div { key: "{note}", class: "grammar-verdict register", "{note}" }
            }
            // The point's card, closed: a tap opens its full explanation.
            if !compact {
            div { class: "grammar-back-point",
                GrammarEntryCard {
                    entry: point.clone(),
                    on_search: None,
                    deck_button: false,
                }
            }
            }
        }
    }
}

/// Whether `d` marks a char outside its optional ranges.
fn has_marks(d: &Diff) -> bool {
    let marked = |flags: &[bool], optional: &Option<std::ops::Range<usize>>| {
        flags
            .iter()
            .enumerate()
            .any(|(k, f)| *f && !optional.as_ref().is_some_and(|r| r.contains(&k)))
    };
    marked(&d.a, &d.a_optional) || marked(&d.b, &d.b_optional)
}

/// `text` cut into runs of chars sharing `style(char index)`.
fn runs<S: PartialEq + Copy>(text: &str, style: impl Fn(usize) -> S) -> Vec<(String, S)> {
    let mut out: Vec<(String, S)> = Vec::new();
    for (k, c) in text.chars().enumerate() {
        let st = style(k);
        match out.last_mut() {
            Some((run, last)) if *last == st => run.push(c),
            _ => out.push((c.to_string(), st)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_cap_the_rating() {
        let a = |accepted, hinted| Attempt {
            accepted,
            hinted,
            ..Attempt::default()
        };
        assert_eq!(a(true, false).max_rating(), 4);
        assert_eq!(a(true, true).max_rating(), 2);
        assert_eq!(a(false, false).max_rating(), 1);
        assert_eq!(a(false, true).max_rating(), 1);
    }

    #[test]
    fn nothing_typed_is_rated_by_the_user() {
        let a = |answer: &str, hinted| Attempt {
            answer: answer.into(),
            hinted,
            ..Attempt::default()
        };
        assert_eq!(a("", false).cap(), 4);
        assert_eq!(a("  ", true).cap(), 2);
        // Typed, then shown without the check finding the point: Again.
        assert_eq!(a("行った", false).cap(), 1);
    }

    #[test]
    fn the_example_is_one_of_the_points() {
        for seed in [0, 1, 1_700_000_000_000, u64::MAX] {
            for pos in 0..20 {
                assert!(pick_example(5, seed, pos) < 5);
            }
        }
        assert_eq!(pick_example(0, 7, 3), 0);
        // Not always the first.
        assert!((0..20).any(|p| pick_example(5, 1_700_000_000_000, p) != 0));
    }
}
