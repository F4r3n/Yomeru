//! The end of a training session, and staging the points it taught.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;

use crate::app::Route;
use crate::drill_log;
use crate::grammar::GrammarEntry;
use crate::grammar::train::{TrainPoint, TrainSession};
use crate::icons::{Icon, IconName};
use crate::idb::put_cards;
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardDirection, CardItem, SrsCard};

use super::load_deck;

/// `cards` staged for the points `seqs`, with the session's answers logged
/// so the next one asks other sentences.
///
/// A point that got into the deck meanwhile (a sync, another tab) keeps its
/// cards: new ones would wipe their schedule.
async fn stage(session: &TrainSession, seqs: &[u32]) -> Result<(), String> {
    let deck = load_deck().await?;
    let now = now_ms();
    let cards: Vec<SrsCard> = seqs
        .iter()
        .filter(|seq| !deck.contains_key(seq))
        .flat_map(|&seq| SrsCard::new_cards(CardItem::Grammar(seq), now))
        .collect();
    put_cards(&cards).await?;
    for p in session.points.iter().filter(|p| seqs.contains(&p.seq)) {
        let card = deck.get(&p.seq).map(|d| &d.card).or_else(|| {
            cards.iter().find(|c| {
                c.direction == CardDirection::Recognition && c.item == CardItem::Grammar(p.seq)
            })
        });
        if let Some(c) = card {
            drill_log::record_drill(c, if p.solid() { 3 } else { 1 });
        }
    }
    schedule_sync();
    Ok(())
}

/// The end: how each point went and, after Discover, which ones to stage.
#[component]
pub(super) fn Recap(
    session: TrainSession,
    discover: bool,
    entries: HashMap<u32, GrammarEntry>,
    on_retry: EventHandler<Vec<u32>>,
    on_done: EventHandler<()>,
) -> Element {
    // The points not to stage.
    let mut left_out = use_signal(HashSet::<u32>::new);
    let mut staged = use_signal(|| Option::<usize>::None);
    let mut staging = use_signal(|| false);
    let mut err = use_signal(|| Option::<String>::None);

    // Stopped early: only the points that were asked.
    let asked: Vec<TrainPoint> = session
        .points
        .iter()
        .filter(|p| p.asked > 0)
        .cloned()
        .collect();
    let missed: Vec<u32> = asked.iter().filter(|p| !p.solid()).map(|p| p.seq).collect();
    let solid = asked.len() - missed.len();
    let keep: Vec<u32> = asked
        .iter()
        .map(|p| p.seq)
        .filter(|q| !left_out.read().contains(q))
        .collect();
    let choosing = discover && staged.read().is_none() && !asked.is_empty();
    let n_keep = keep.len();
    let on_stage = move |_| {
        if *staging.peek() || keep.is_empty() {
            return;
        }
        staging.set(true);
        let (session, keep) = (session.clone(), keep.clone());
        spawn(async move {
            match stage(&session, &keep).await {
                Ok(()) => {
                    err.set(None);
                    staged.set(Some(keep.len()));
                }
                Err(e) => err.set(Some(e)),
            }
            staging.set(false);
        });
    };
    rsx! {
        div { class: "empty-state",
            div { class: "glyph", Icon { name: IconName::CircleCheck, size: 44 } }
            div { class: "headline", "Training done" }
            div { class: "helper",
                if asked.is_empty() {
                    "Nothing answered this time."
                } else {
                    "{solid} of {asked.len()} points right every time"
                }
            }
        }
        if !asked.is_empty() {
            div { class: "card",
                if choosing {
                    div { class: "muted", style: "font-size: var(--text-sm);", "Tick the points to keep in your deck." }
                }
                div { class: "word-rows",
                    for p in asked.clone() {
                        label { key: "{p.seq}", class: "word-row train-row",
                            if choosing {
                                input {
                                    r#type: "checkbox",
                                    checked: !left_out.read().contains(&p.seq),
                                    onchange: move |e| {
                                        if e.checked() {
                                            left_out.write().remove(&p.seq);
                                        } else {
                                            left_out.write().insert(p.seq);
                                        }
                                    },
                                }
                            }
                            if let Some(e) = entries.get(&p.seq) {
                                span { class: "w", lang: "ja", "{e.pattern}" }
                                span { class: "g", title: "{e.meaning}", "{e.meaning}" }
                            }
                            span { class: if p.solid() { "badge" } else { "badge fail" },
                                "{p.right} of {p.asked}"
                            }
                        }
                    }
                }
            }
        }
        if let Some(e) = err.read().clone() {
            div { class: "card error", "Couldn't add the points: {e}" }
        }
        if let Some(n) = *staged.read() {
            div { class: "helper", style: "text-align: center; margin-top: var(--space-3);",
                "{n} staged. Accept them in "
                Link { to: Route::NewGrammar {}, "Staged" }
                " to start reviewing."
            }
        }
        div { class: "row", style: "justify-content: center; gap: var(--space-2); margin-top: var(--space-4); flex-wrap: wrap;",
            if !missed.is_empty() && !choosing {
                button { class: "outline",
                    onclick: move |_| on_retry.call(missed.clone()),
                    "Train the missed ones"
                }
            }
            button { class: if choosing { "outline" } else { "primary" },
                onclick: move |_| on_done.call(()),
                if choosing { "Don't add any" } else { "Done" }
            }
            if choosing {
                button { class: "primary",
                    disabled: n_keep == 0 || *staging.read(),
                    onclick: on_stage,
                    "Add {n_keep} to deck"
                }
            }
        }
    }
}
