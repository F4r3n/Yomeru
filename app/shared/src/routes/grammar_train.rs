//! Grammar → Train: a level, or a stretch of its study order, to train on.
//! Discover teaches points not in the deck (a lesson each, then questions)
//! and stages the ones kept; Practise asks about those staged or in review.
//! A question is one of the point's examples with the point blanked, and
//! each point comes on several of them ([`TrainSession`]); Practise can also
//! ask for the whole sentence ([`AnswerWith`]). Nothing here
//! moves a card's schedule: answers are logged as drills, which only decide
//! what the next session picks.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use futures_util::future::join_all;

use crate::dict::{grammar_by_seq, grammar_level};
use crate::drill_log;
use crate::grammar::train::{AnswerWith, Step, TrainCard, TrainInput, TrainMode, TrainSession};
use crate::grammar::{GrammarEntry, GrammarSummary, Jlpt};
use crate::idb::get_all_cards;
use crate::sync::use_reload_on_sync;
use crate::types::{CardDirection, CardItem, SrsCard};

mod question;
mod recap;
mod setup;

use question::{Lesson, Question};
use recap::Recap;
use setup::{SETUP_KEY, Setup, SetupPage};

/// A question or a lesson is on screen: the page hides its tabs.
pub(crate) static IN_SESSION: GlobalSignal<bool> = Signal::global(|| false);

/// A point's cards, as the picker needs them.
#[derive(Clone)]
struct DeckPoint {
    /// The recognition card: every point has it, so drills are logged on it.
    card: SrsCard,
    /// "Again"s on all of the point's cards.
    forgotten: u32,
}

async fn load_deck() -> Result<HashMap<u32, DeckPoint>, String> {
    let mut forgotten = HashMap::<u32, u32>::new();
    let mut cards = Vec::new();
    for c in get_all_cards().await? {
        let CardItem::Grammar(seq) = c.item else {
            continue;
        };
        *forgotten.entry(seq).or_default() += c.again_count;
        if c.direction == CardDirection::Recognition {
            cards.push((seq, c));
        }
    }
    Ok(cards
        .into_iter()
        .map(|(seq, card)| {
            let forgotten = forgotten.get(&seq).copied().unwrap_or(0);
            (seq, DeckPoint { card, forgotten })
        })
        .collect())
}

/// The Train tab's state, a handle to signals. What the setup page folds and
/// unticks is here too, to be as the user left it after a session.
#[derive(Clone, Copy, PartialEq)]
struct Train {
    setup: Signal<Setup>,
    /// Every point, level by level in study order.
    points: Signal<Vec<GrammarSummary>>,
    deck: Signal<HashMap<u32, DeckPoint>>,
    /// Without the deck every point would pass for a new one: no session then.
    deck_err: Signal<Option<String>>,
    trained: Signal<HashMap<CardItem, u32>>,
    err: Signal<Option<String>>,
    /// Points unticked in the list, by `seq`.
    skipped: Signal<HashSet<u32>>,
    show_points: Signal<bool>,
    /// The settings under the summary line are open.
    changing: Signal<bool>,
    starting: Signal<bool>,
    session: Signal<Option<TrainSession>>,
    mode: Signal<TrainMode>,
    /// The session's points, by `seq`.
    entries: Signal<HashMap<u32, GrammarEntry>>,
    /// Points whose first answer of the session is logged.
    logged: Signal<HashSet<u32>>,
}

impl Train {
    fn new() -> Self {
        Self {
            setup: Signal::new(crate::rt::kv_get(SETUP_KEY).unwrap_or_default()),
            points: Signal::new(Vec::new()),
            deck: Signal::new(HashMap::new()),
            deck_err: Signal::new(None),
            trained: Signal::new(HashMap::new()),
            err: Signal::new(None),
            skipped: Signal::new(HashSet::new()),
            show_points: Signal::new(false),
            changing: Signal::new(false),
            starting: Signal::new(false),
            session: Signal::new(None),
            mode: Signal::new(TrainMode::Practise),
            entries: Signal::new(HashMap::new()),
            logged: Signal::new(HashSet::new()),
        }
    }

    /// Changes the setup, and keeps it on this device.
    fn change(mut self, f: impl FnOnce(&mut Setup)) {
        self.setup.with_mut(f);
        if let Err(e) = crate::rt::kv_set(SETUP_KEY, &*self.setup.peek()) {
            warn!("grammar training: keeping the setup failed: {e}");
        }
    }

    async fn reload_deck(mut self) {
        match load_deck().await {
            Ok(d) => {
                self.deck.set(d);
                self.deck_err.set(None);
            }
            Err(e) => {
                warn!("grammar training: reading the deck failed: {e}");
                self.deck_err.set(Some(e));
            }
        }
        self.trained.set(drill_log::load().await);
    }

    /// Starts a session on `seqs`, in their order; a `retry` goes on with the
    /// examples the session on screen has not shown.
    fn start(mut self, m: TrainMode, with: AnswerWith, seqs: Vec<u32>, retry: bool) {
        if *self.starting.peek() || seqs.is_empty() {
            return;
        }
        self.starting.set(true);
        spawn(async move {
            match grammar_by_seq(&seqs).await {
                Ok(found) => {
                    let found: HashMap<u32, GrammarEntry> = seqs
                        .iter()
                        .copied()
                        .zip(found)
                        .filter_map(|(s, e)| Some((s, e?)))
                        .collect();
                    let inputs: Vec<TrainInput> = seqs
                        .iter()
                        .filter_map(|seq| {
                            Some(TrainInput {
                                seq: *seq,
                                examples: found.get(seq)?.examples.len(),
                                trained: self
                                    .trained
                                    .peek()
                                    .get(&CardItem::Grammar(*seq))
                                    .copied()
                                    .unwrap_or(0),
                                resume: self
                                    .session
                                    .peek()
                                    .as_ref()
                                    .filter(|_| retry)
                                    .and_then(|s| s.points.iter().find(|p| p.seq == *seq))
                                    .map(|p| p.next_example),
                            })
                        })
                        .collect();
                    self.entries.set(found);
                    self.logged.set(HashSet::new());
                    self.mode.set(m);
                    self.err.set(None);
                    self.session.set(Some(TrainSession::new(m, with, &inputs)));
                }
                Err(e) => self.err.set(Some(e)),
            }
            self.starting.set(false);
        });
    }

    /// Logs a deck point's first answer of the session.
    fn log_first(mut self, seq: u32, right: bool) {
        if self.logged.peek().contains(&seq) {
            return;
        }
        let Some(card) = self.deck.peek().get(&seq).map(|p| p.card.clone()) else {
            return;
        };
        self.logged.write().insert(seq);
        drill_log::record_drill(&card, if right { 3 } else { 1 });
        *self
            .trained
            .write()
            .entry(CardItem::Grammar(seq))
            .or_default() += 1;
    }
}

#[component]
pub fn GrammarTrain() -> Element {
    let train = use_hook(Train::new);
    let (mut session, mut points, mut err) = (train.session, train.points, train.err);
    let mut loading = use_signal(|| true);
    use_effect(move || {
        let on = session
            .read()
            .as_ref()
            .is_some_and(|s| s.current().is_some());
        if *IN_SESSION.peek() != on {
            *IN_SESSION.write() = on;
        }
    });
    use_drop(|| *IN_SESSION.write() = false);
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
            train.reload_deck().await;
            loading.set(false);
        });
    });
    // Not mid-session: the recap would lose what was new when it started.
    use_reload_on_sync(move || {
        if session.peek().is_none() {
            spawn(train.reload_deck());
        }
    });

    if let Some(s) = session.read().clone() {
        let Some(card) = s.current() else {
            return rsx! {
                Recap {
                    session: s,
                    discover: *train.mode.read() == TrainMode::Discover,
                    entries: train.entries.read().clone(),
                    on_retry: move |seqs: Vec<u32>| {
                        // Points met a minute ago stay on blanks.
                        let with = match *train.mode.peek() {
                            TrainMode::Discover => AnswerWith::Blank,
                            TrainMode::Practise => train.setup.peek().with,
                        };
                        // The points just staged have cards and counts now.
                        spawn(async move {
                            train.reload_deck().await;
                            train.start(TrainMode::Practise, with, seqs, true);
                        });
                    },
                    on_done: move |()| {
                        session.set(None);
                        spawn(train.reload_deck());
                    },
                }
            };
        };
        let point = s
            .points
            .get(card.point)
            .and_then(|p| train.entries.read().get(&p.seq).cloned());
        let example = point
            .as_ref()
            .and_then(|p| p.examples.get(card.example).cloned());
        let (Some(point), Some(example)) = (point, example) else {
            return rsx! { div { class: "card error", "This example is missing." } };
        };
        let seq = point.seq;
        let left = s.left();
        return rsx! {
            div { class: "review-card",
                div { class: "row", style: "justify-content: space-between;",
                    span { class: "muted",
                        match card.step {
                            Step::Lesson => rsx! { "New point {card.point + 1} of {s.points.len()}" },
                            _ if left == 0 => rsx! { "Last one" },
                            _ => rsx! { "{left} to go" },
                        }
                    }
                    button { class: "link",
                        onclick: move |_| {
                            if let Some(s) = session.write().as_mut() {
                                s.stop();
                            }
                        },
                        "Stop here"
                    }
                }
                if card.step == Step::Lesson {
                    Lesson {
                        key: "{seq}-lesson",
                        point,
                        example,
                        on_next: move |()| {
                            if let Some(s) = session.write().as_mut() {
                                s.lesson_read();
                            }
                        },
                    }
                } else {
                    // Keyed by the question, so each starts blank.
                    for (key, point, example) in [(question_key(&s, card), point, example)] {
                        Question {
                            key: "{key}",
                            point,
                            example,
                            easy: card.step == Step::Easy,
                            whole: card.whole,
                            on_answer: move |(right, another): (bool, bool)| {
                                if card.step != Step::Easy {
                                    train.log_first(seq, right);
                                }
                                if let Some(s) = session.write().as_mut() {
                                    s.answer(right, another);
                                }
                            },
                            on_swap: move |()| {
                                if let Some(s) = session.write().as_mut() {
                                    s.swap();
                                }
                            },
                        }
                    }
                }
            }
        };
    }

    if *loading.read() {
        return rsx! { div { class: "loading", "Loading…" } };
    }
    rsx! { SetupPage { train } }
}

/// A key no other question of the session has: how many the point has had
/// tells apart two on the same example.
fn question_key(s: &TrainSession, c: TrainCard) -> String {
    let asked = s.points.get(c.point).map_or(0, |p| p.asked);
    format!("{}-{:?}-{}-{asked}", c.point, c.step, c.example)
}
