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
use serde::{Deserialize, Serialize};

use crate::app::Route;
use crate::components::Stepper;
use crate::dict::{grammar_by_seq, grammar_check, grammar_level, sentence_words};
use crate::drill_log;
use crate::grammar::blank::{
    Blank, BlankVerdict, BlankWord, Slip, WordSlip, blank_verdict, form_slip,
};
use crate::grammar::train::{
    AnswerWith, Candidate, MAX_NEW, SessionSize, Step, TrainCard, TrainInput, TrainMode,
    TrainPoint, TrainSession, pick_practice,
};
use crate::grammar::{
    AnswerCheck, Example, Gaps, GrammarEntry, GrammarSummary, Jlpt, Verdict, WordHint, hint_words,
    plain, sentence_diff, sentence_gaps, stray,
};
use crate::icons::{Icon, IconName};
use crate::idb::{get_all_cards, put_cards};
use crate::romaji::{answer_to_kana, has_japanese};
use crate::srs::now_ms;
use crate::sync::{schedule_sync, use_reload_on_sync};
use crate::types::{CardDirection, CardItem, CardStatus, SrsCard};

use super::grammar_coverage::Tab;
use super::lookup_grammar::{ExampleList, GrammarExplanation, Struck};
use super::review::shuffle;
use super::review_grammar::{ProductionBack, WordHints, misused_note};

/// A question or a lesson is on screen: the page hides its tabs.
pub(crate) static IN_SESSION: GlobalSignal<bool> = Signal::global(|| false);

/// The setup last used, kept on this device.
const SETUP_KEY: &str = "yomeru.grammar_train";

/// What to train on.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Setup {
    tab: Tab,
    /// Places in the tab's study order, from 1; `None` for its ends.
    from: Option<usize>,
    to: Option<usize>,
    discover: bool,
    /// Practise graduated points too.
    learned: bool,
    #[serde(default)]
    with: AnswerWith,
    #[serde(default)]
    size: SessionSize,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            tab: Tab::Level(Jlpt::N5),
            from: None,
            to: None,
            discover: true,
            learned: false,
            with: AnswerWith::default(),
            size: SessionSize::default(),
        }
    }
}

impl Setup {
    fn mode(&self) -> TrainMode {
        if self.discover {
            TrainMode::Discover
        } else {
            TrainMode::Practise
        }
    }

    /// The first and last places picked, in the `total` there are, whichever
    /// way round they were typed.
    fn range(&self, total: usize) -> (usize, usize) {
        let place = |p: Option<usize>, end| p.unwrap_or(end).clamp(1, total.max(1));
        let (from, to) = (place(self.from, 1), place(self.to, total));
        (from.min(to), from.max(to))
    }

    /// Whether `mode` trains a point whose card has this status.
    fn takes(&self, mode: TrainMode, status: Option<CardStatus>) -> bool {
        match (mode, status) {
            (TrainMode::Discover, s) => s.is_none(),
            (TrainMode::Practise, Some(CardStatus::Staging | CardStatus::Active)) => true,
            (TrainMode::Practise, Some(CardStatus::Graduated)) => self.learned,
            (TrainMode::Practise, _) => false,
        }
    }
}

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

/// Where the question on screen stands. Reset for each.
#[derive(Clone, Default, PartialEq)]
struct Turn {
    /// The answer; in a blank, its romaji read as kana.
    answer: String,
    /// The answer as the blank takes it, once checked.
    fitted: String,
    verdict: Option<BlankVerdict>,
    checking: bool,
    /// A whole sentence was given in romaji, which isn't converted there.
    romaji: bool,
    formation: bool,
    /// The words hint of a whole sentence: `Some` once loaded.
    words: Option<Vec<WordHint>>,
    words_loading: bool,
    /// The answer shows.
    revealed: bool,
    /// Whether the point was known; `None` until the check or the user says.
    right: Option<bool>,
}

/// Checks `answer` in the blank of `example`: the answer as the blank takes
/// it, and what it is worth.
async fn judge(point: &GrammarEntry, example: &Example, answer: &str) -> (String, BlankVerdict) {
    let Some(blank) = Blank::of(example) else {
        return (answer.to_owned(), BlankVerdict::Unchecked);
    };
    match BlankWord::of(example) {
        Some(word) => judge_word(point, example, &blank, &word, answer).await,
        None => judge_in(point, example, &blank, answer).await,
    }
}

/// Checks an answer that holds the word before the point too: the word, in
/// the form the point goes after, then the rest as if it alone were asked.
async fn judge_word(
    point: &GrammarEntry,
    example: &Example,
    narrow: &Blank,
    word: &BlankWord,
    answer: &str,
) -> (String, BlankVerdict) {
    let typed = word.blank.fit(answer);
    if word.blank.matches(&typed, example) {
        return (typed, BlankVerdict::Right);
    }
    let has_point = |v: &BlankVerdict| {
        !matches!(
            v,
            BlankVerdict::Wrong(_) | BlankVerdict::Close(_) | BlankVerdict::Unchecked
        )
    };
    let words = sentence_words(&word.base).await.unwrap_or_default();
    // Before the stem: 高いすぎる starts with the 高 of 高すぎる too.
    if let Some(after) = word.after_base(&typed, &words) {
        let (_, verdict) = judge_in(point, example, narrow, after).await;
        if has_point(&verdict) {
            let verdict = if word.takes_base() {
                verdict
            } else {
                BlankVerdict::Word(WordSlip::Form)
            };
            return (typed, verdict);
        }
    }
    if let Some(rest) = word.rest(&typed, &words) {
        let (_, verdict) = judge_in(point, example, narrow, rest).await;
        return (typed, verdict);
    }
    if !word.has_word(&typed, &words) {
        // The point alone, or after another word: only the word is asked.
        let (_, alone) = judge_in(point, example, narrow, &typed).await;
        if has_point(&alone) {
            return (typed, BlankVerdict::Word(WordSlip::Missing));
        }
    } else if word.ends_with_point(&typed) {
        return (typed, BlankVerdict::Word(WordSlip::Form));
    }
    judge_in(point, example, &word.blank, &typed).await
}

/// Checks `answer` in `blank`, one of `example`.
async fn judge_in(
    point: &GrammarEntry,
    example: &Example,
    blank: &Blank,
    answer: &str,
) -> (String, BlankVerdict) {
    let fitted = blank.fit(answer);
    if blank.matches(&fitted, example) {
        return (fitted, BlankVerdict::Right);
    }
    let filled = blank.fill(&fitted);
    let reference = plain(&example.ja);
    // まえに for 前に: the same words, compared by their readings.
    if let (Ok(a), Ok(b)) = (
        sentence_words(&filled).await,
        sentence_words(&reference).await,
    ) && sentence_diff(&filled, Some(&a), &reference, Some(&b), false).marks() == 0
    {
        return (fitted, BlankVerdict::Right);
    }
    let id = point.id.as_str();
    let verdict = match (
        grammar_check(id, &filled).await,
        grammar_check(id, &blank.fill("")).await,
    ) {
        (Ok(found), Ok(empty)) => match blank_verdict(found, &empty) {
            // The rest of the sentence isn't the answer's.
            BlankVerdict::RightPoint | BlankVerdict::Misused(..) => {
                if let Some(slip) = form_slip(&point.pattern, &blank.mark, &fitted) {
                    BlankVerdict::Slip(slip)
                } else if let Some(s) = blank.extra_kana(&fitted) {
                    BlankVerdict::Stray(s)
                } else {
                    stray_in(example, &filled).await
                }
            }
            v => v,
        },
        (Err(e), _) | (_, Err(e)) => {
            warn!("grammar_check({id}) failed: {e}");
            BlankVerdict::Unchecked
        }
    };
    (fitted, verdict)
}

/// Checks `answer` as the whole sentence of `example`: the point has to be
/// there, then the reference's words, in their roles ([`sentence_gaps`]).
async fn judge_whole(point: &GrammarEntry, example: &Example, answer: &str) -> BlankVerdict {
    let reference = plain(&example.ja);
    let same = |s: &str| sentence_diff(answer, None, s, None, false).marks() == 0;
    if same(&reference) || example.also.iter().any(|a| same(a)) {
        return BlankVerdict::Right;
    }
    match grammar_check(point.id.as_str(), answer).await {
        Ok(v) => match blank_verdict(v, &Verdict::NotFound) {
            BlankVerdict::RightPoint => match whole_gaps(example, answer).await {
                Some(g) if !g.is_empty() => BlankVerdict::Differs(g),
                _ => stray_in(example, answer).await,
            },
            v => v,
        },
        Err(e) => {
            warn!("grammar_check({}) failed: {e}", point.id);
            BlankVerdict::Unchecked
        }
    }
}

/// The verdict on `answer`, which has the point: right, unless a typing slip
/// shows against the sentence of `example` and each of its `also`.
async fn stray_in(example: &Example, answer: &str) -> BlankVerdict {
    let Ok(theirs) = sentence_words(answer).await else {
        return BlankVerdict::RightPoint;
    };
    let mut found = None;
    for s in std::iter::once(plain(&example.ja)).chain(example.also.iter().cloned()) {
        let Ok(ours) = sentence_words(&s).await else {
            return BlankVerdict::RightPoint;
        };
        match stray(answer, &theirs, &s, &ours) {
            Some(left) => found = Some(left),
            None => return BlankVerdict::RightPoint,
        }
    }
    found.map_or(BlankVerdict::RightPoint, BlankVerdict::Stray)
}

/// What `answer` lacks of the reference; `None` when its words can't be had.
async fn whole_gaps(example: &Example, answer: &str) -> Option<Gaps> {
    let sentences = [answer.to_owned(), plain(&example.ja)]
        .into_iter()
        .chain(example.also.iter().cloned());
    let mut words = HashMap::new();
    for s in sentences {
        match sentence_words(&s).await {
            Ok(w) => {
                words.insert(s, w);
            }
            Err(e) => warn!("sentence_words failed: {e}"),
        }
    }
    sentence_gaps(answer, example, |s| words.get(s).map(Vec::as_slice))
}

/// What differs, in a few words: the reference's 今日は → the answer's 今日です.
fn gaps_note(g: &Gaps) -> String {
    if g.unrelated {
        return "none of the main words".to_owned();
    }
    let mut out = Vec::new();
    if !g.missing.is_empty() {
        out.push(format!("no {}", g.missing.join("、")));
    }
    for s in &g.roles {
        out.push(format!("{} → {}", s.reference, s.answer));
    }
    for f in &g.forms {
        let what = match f.slip {
            Slip::NeedsPast => "should be past",
            Slip::NotPast => "past",
            Slip::NeedsNegative => "should be negative",
            Slip::NotNegative => "negative",
        };
        out.push(format!("{what}: {}", f.word));
    }
    out.join(" · ")
}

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

#[component]
pub fn GrammarTrain() -> Element {
    let mut setup = use_signal(|| crate::rt::kv_get::<Setup>(SETUP_KEY).unwrap_or_default());
    // Every point, level by level in study order.
    let mut points = use_signal(Vec::<GrammarSummary>::new);
    let mut deck = use_signal(HashMap::<u32, DeckPoint>::new);
    // Without the deck every point would pass for a new one: no session then.
    let mut deck_err = use_signal(|| Option::<String>::None);
    let mut trained = use_signal(HashMap::<CardItem, u32>::new);
    let mut loading = use_signal(|| true);
    let mut err = use_signal(|| Option::<String>::None);
    // Points unticked in the list, by `seq`.
    let mut skipped = use_signal(HashSet::<u32>::new);
    let mut show_points = use_signal(|| false);
    // The settings under the summary line are open.
    let mut changing = use_signal(|| false);
    let mut starting = use_signal(|| false);

    let mut session = use_signal(|| Option::<TrainSession>::None);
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
    let mut mode = use_signal(|| TrainMode::Practise);
    // The session's points, by `seq`.
    let mut entries = use_signal(HashMap::<u32, GrammarEntry>::new);
    // Points whose first answer of the session is logged.
    let mut logged = use_signal(HashSet::<u32>::new);

    let reload_deck = move || async move {
        match load_deck().await {
            Ok(d) => {
                deck.set(d);
                deck_err.set(None);
            }
            Err(e) => {
                warn!("grammar training: reading the deck failed: {e}");
                deck_err.set(Some(e));
            }
        }
        trained.set(drill_log::load().await);
    };
    use_hook(move || {
        spawn(async move {
            let mut all = Vec::new();
            for l in Jlpt::ALL {
                match grammar_level(l).await {
                    Ok(p) => all.extend(p),
                    Err(e) => {
                        err.set(Some(e));
                        break;
                    }
                }
            }
            points.set(all);
            reload_deck().await;
            loading.set(false);
        });
    });
    // Not mid-session: the recap would lose what was new when it started.
    use_reload_on_sync(move || {
        if session.peek().is_none() {
            spawn(reload_deck());
        }
    });

    let mut change = move |f: &dyn Fn(&mut Setup)| {
        setup.with_mut(f);
        if let Err(e) = crate::rt::kv_set(SETUP_KEY, &*setup.peek()) {
            warn!("grammar training: keeping the setup failed: {e}");
        }
    };

    // Starts a session on `seqs`, in their order; a `retry` goes on with the
    // examples the session on screen has not shown.
    let mut start = move |m: TrainMode, with: AnswerWith, seqs: Vec<u32>, retry: bool| {
        if *starting.peek() || seqs.is_empty() {
            return;
        }
        starting.set(true);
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
                                trained: trained
                                    .peek()
                                    .get(&CardItem::Grammar(*seq))
                                    .copied()
                                    .unwrap_or(0),
                                resume: session
                                    .peek()
                                    .as_ref()
                                    .filter(|_| retry)
                                    .and_then(|s| s.points.iter().find(|p| p.seq == *seq))
                                    .map(|p| p.next_example),
                            })
                        })
                        .collect();
                    entries.set(found);
                    logged.set(HashSet::new());
                    mode.set(m);
                    err.set(None);
                    session.set(Some(TrainSession::new(m, with, &inputs)));
                }
                Err(e) => err.set(Some(e)),
            }
            starting.set(false);
        });
    };

    // Logs a deck point's first answer of the session.
    let mut log_first = move |seq: u32, right: bool| {
        if logged.peek().contains(&seq) {
            return;
        }
        let Some(card) = deck.peek().get(&seq).map(|p| p.card.clone()) else {
            return;
        };
        logged.write().insert(seq);
        drill_log::record_drill(&card, if right { 3 } else { 1 });
        *trained.write().entry(CardItem::Grammar(seq)).or_default() += 1;
    };

    if let Some(s) = session.read().clone() {
        let Some(card) = s.current() else {
            return rsx! {
                Recap {
                    session: s,
                    discover: *mode.read() == TrainMode::Discover,
                    entries: entries.read().clone(),
                    on_retry: move |seqs: Vec<u32>| {
                        // Points met a minute ago stay on blanks.
                        let with = match *mode.peek() {
                            TrainMode::Discover => AnswerWith::Blank,
                            TrainMode::Practise => setup.peek().with,
                        };
                        // The points just staged have cards and counts now.
                        spawn(async move {
                            reload_deck().await;
                            start(TrainMode::Practise, with, seqs, true);
                        });
                    },
                    on_done: move |()| {
                        session.set(None);
                        spawn(reload_deck());
                    },
                }
            };
        };
        let point = s
            .points
            .get(card.point)
            .and_then(|p| entries.read().get(&p.seq).cloned());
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
                                    log_first(seq, right);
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

    let s = setup.read().clone();
    let m = s.mode();
    let all = points.read();
    let d = deck.read();
    let status = |seq: u32| d.get(&seq).map(|p| p.card.status);
    let in_tab: Vec<(usize, &GrammarSummary)> = all
        .iter()
        .filter(|p| s.tab.holds(p))
        .enumerate()
        .map(|(i, p)| (i + 1, p))
        .collect();
    let total = in_tab.len();
    let (from, to) = s.range(total);
    let in_range: Vec<(usize, &GrammarSummary)> = in_tab
        .into_iter()
        .filter(|(n, _)| (from..=to).contains(n))
        .collect();
    let count = |m: TrainMode| {
        in_range
            .iter()
            .filter(|(_, p)| s.takes(m, status(p.seq)))
            .count()
    };
    let (new, seen) = (count(TrainMode::Discover), count(TrainMode::Practise));
    let offered: Vec<(usize, GrammarSummary, Option<CardStatus>)> = in_range
        .iter()
        .filter(|(_, p)| s.takes(m, status(p.seq)))
        .map(|(n, p)| (*n, (*p).clone(), status(p.seq)))
        .collect();
    let ticked: Vec<u32> = offered
        .iter()
        .map(|(_, p, _)| p.seq)
        .filter(|q| !skipped.read().contains(q))
        .collect();
    let session_size = s.size.of(m, ticked.len());
    let (session_offered, session_ticked) = (offered.len(), ticked.len());
    let offered_seqs: Vec<u32> = offered.iter().map(|(_, p, _)| p.seq).collect();
    let none_ticked = ticked.is_empty() && !offered.is_empty();
    let on_start = move |_| {
        let picked = match m {
            TrainMode::Discover => ticked.iter().copied().take(session_size).collect(),
            TrainMode::Practise => {
                let (d, t) = (deck.peek(), trained.peek());
                let candidates = ticked
                    .iter()
                    .map(|&seq| Candidate {
                        seq,
                        trained: t.get(&CardItem::Grammar(seq)).copied().unwrap_or(0),
                        forgotten: d.get(&seq).map_or(0, |p| p.forgotten),
                    })
                    .collect();
                shuffle(pick_practice(candidates, session_size))
                    .into_iter()
                    .map(|c| c.seq)
                    .collect()
            }
        };
        start(m, setup.peek().with, picked, false);
    };
    let holds = |st: CardStatus| in_range.iter().any(|(_, p)| status(p.seq) == Some(st));
    // Why there is nothing to train on; an error speaks for itself.
    let nothing = if session_offered > 0 || err.read().is_some() || deck_err.read().is_some() {
        None
    } else if s.discover {
        Some("Every point here is in your deck already. Practise them, or pick another range.")
    } else if holds(CardStatus::Graduated) {
        Some(
            "You have learned every point of your deck here. To train them, tick Include graduated points under Change.",
        )
    } else if holds(CardStatus::Known) {
        Some("You marked the points of your deck here as known. Pick another range.")
    } else {
        Some(
            "None of these points is in your deck yet. Discover some first, or pick another range.",
        )
    };
    let summary = {
        let mut parts = vec![if (from, to) == (1, total) {
            format!("All {total} points")
        } else {
            format!("Points {from}–{to}")
        }];
        if session_offered != session_ticked {
            parts.push(format!("{session_ticked} ticked"));
        }
        parts.push(match s.size {
            SessionSize::All => "all at once".to_owned(),
            n => format!("{} at a time", size_name(n)),
        });
        if !s.discover {
            parts.push(with_name(s.with).to_owned());
            if s.learned {
                parts.push("graduated too".to_owned());
            }
        }
        parts.join(" · ")
    };
    let small = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let last = small(total.max(1));

    rsx! {
        div { class: "train-setup",
            if let Some(e) = err.read().clone() {
                div { class: "card error", "Couldn't load the grammar: {e}" }
            }
            if let Some(e) = deck_err.read().clone() {
                div { class: "card error", "Couldn't read your deck: {e}" }
            }
            div { class: "train-modes",
                for (discover, name, helper, n) in [
                    (true, "Discover", "Points not in your deck: a short lesson, then questions", new),
                    (false, "Practise", "Points staged or in review; your schedule doesn't move", seen),
                ] {
                    button {
                        key: "{name}",
                        class: if s.discover == discover { "active" } else { "" },
                        title: helper,
                        "aria-pressed": s.discover == discover,
                        onclick: move |_| change(&|s| s.discover = discover),
                        "{name} · {n}"
                    }
                }
            }
            div { class: "page-tabs",
                for t in Tab::ALL {
                    button {
                        key: "{t}",
                        class: if t == s.tab { "active" } else { "" },
                        onclick: move |_| change(&|s| {
                            if s.tab != t {
                                (s.tab, s.from, s.to) = (t, None, None);
                            }
                        }),
                        "{t}"
                    }
                }
            }
            div { class: "train-summary",
                span { "{summary}" }
                button { class: "link",
                    "aria-expanded": *changing.read(),
                    onclick: move |_| changing.toggle(),
                    if *changing.read() { "Close ▴" } else { "Change ▾" }
                }
            }
            if *changing.read() {
            div { class: "card train-settings",
            div { class: "train-range",
                span { "Points" }
                Stepper {
                    label: "First point",
                    value: s.from.map(small),
                    empty: 1,
                    min: 1,
                    max: last,
                    on_change: move |n: Option<u32>| change(&|s| s.from = n.map(|n| n as usize)),
                }
                span { "to" }
                Stepper {
                    label: "Last point",
                    value: s.to.map(small),
                    empty: last,
                    min: 1,
                    max: last,
                    on_change: move |n: Option<u32>| change(&|s| s.to = n.map(|n| n as usize)),
                }
                span { class: "muted", "of {total}" }
            }
            div {
                div { class: "train-range",
                    span { "Points per session" }
                    div { class: "page-tabs",
                        for (size, name) in SessionSize::EACH.map(|n| (n, size_name(n))) {
                            button {
                                key: "{name}",
                                class: if s.size == size { "active" } else { "" },
                                "aria-pressed": s.size == size,
                                onclick: move |_| change(&|s| s.size = size),
                                "{name}"
                            }
                        }
                    }
                }
                if s.discover && s.size == SessionSize::All {
                    div { class: "muted", style: "font-size: 13px; margin-top: 6px;",
                        "At most {MAX_NEW} new points at once."
                    }
                }
            }
            if !s.discover {
                div {
                    div { class: "train-range",
                        span { "Answer with" }
                        div { class: "page-tabs",
                            for (with, name) in [AnswerWith::Blank, AnswerWith::StepUp, AnswerWith::Whole]
                                .map(|w| (w, with_name(w)))
                            {
                                button {
                                    key: "{name}",
                                    class: if s.with == with { "active" } else { "" },
                                    "aria-pressed": s.with == with,
                                    onclick: move |_| change(&|s| s.with = with),
                                    "{name}"
                                }
                            }
                        }
                    }
                    div { class: "muted", style: "font-size: 13px; margin-top: 6px;",
                        match s.with {
                            AnswerWith::Blank => "Fill in the point, in its sentence.",
                            AnswerWith::StepUp => "Fill a point's blank; once it's right, write a whole sentence with it.",
                            AnswerWith::Whole => "Read the English, write the Japanese.",
                        }
                    }
                }
                label { class: "grammar-list-hide",
                    input {
                        r#type: "checkbox",
                        checked: s.learned,
                        onchange: move |e| {
                            let on = e.checked();
                            change(&|s| s.learned = on);
                        },
                    }
                    "Include graduated points"
                }
            }
            if !offered.is_empty() {
                div { class: "row", style: "gap: 16px;",
                    button { class: "link",
                        "aria-expanded": *show_points.read(),
                        onclick: move |_| show_points.toggle(),
                        if *show_points.read() { "Hide the points ▴" } else { "Choose the points ▾" }
                    }
                    if *show_points.read() {
                        button { class: "link",
                            onclick: move |_| {
                                let mut sk = skipped.write();
                                for q in &offered_seqs {
                                    if none_ticked { sk.remove(q); } else { sk.insert(*q); }
                                }
                            },
                            if none_ticked { "Tick all" } else { "Untick all" }
                        }
                    }
                }
                if *show_points.read() {
                    div { class: "train-points",
                        for (n, p, st) in offered {
                            label { key: "{p.seq}", class: "word-row grammar-list-row train-row",
                                input {
                                    r#type: "checkbox",
                                    checked: !skipped.read().contains(&p.seq),
                                    onchange: move |e| {
                                        if e.checked() {
                                            skipped.write().remove(&p.seq);
                                        } else {
                                            skipped.write().insert(p.seq);
                                        }
                                    },
                                }
                                span { class: "n", "{n}" }
                                span { class: "w", lang: "ja", "{p.pattern}" }
                                span { class: "g", "{p.meaning}" }
                                if st == Some(CardStatus::Staging) {
                                    span { class: "badge staging", "Staged" }
                                } else if st == Some(CardStatus::Graduated) {
                                    span { class: "badge active", "Graduated" }
                                }
                            }
                        }
                    }
                }
            }
            }
            }
            if let Some(why) = nothing {
                div { class: "helper muted", "{why}" }
            }
            button { class: "primary",
                disabled: session_size == 0 || deck_err.read().is_some() || *starting.read(),
                onclick: on_start,
                if session_size == 0 {
                    "Start"
                } else if s.discover {
                    "Start: {session_size} new"
                } else {
                    "Start: {session_size} to practise"
                }
            }
        }
    }
}

fn size_name(size: SessionSize) -> &'static str {
    match size {
        SessionSize::Three => "3",
        SessionSize::Five => "5",
        SessionSize::Ten => "10",
        SessionSize::All => "All",
    }
}

fn with_name(with: AnswerWith) -> &'static str {
    match with {
        AnswerWith::Blank => "The blank",
        AnswerWith::StepUp => "Step up",
        AnswerWith::Whole => "Whole sentence",
    }
}

/// A key no other question of the session has: how many the point has had
/// tells apart two on the same example.
fn question_key(s: &TrainSession, c: TrainCard) -> String {
    let asked = s.points.get(c.point).map_or(0, |p| p.asked);
    format!("{}-{:?}-{}-{asked}", c.point, c.step, c.example)
}

/// A new point: what a glance needs, the rest a tap away.
#[component]
fn Lesson(point: GrammarEntry, example: Example, on_next: EventHandler<()>) -> Element {
    let mut full = use_signal(|| false);
    // The other examples are the questions to come.
    let taught = GrammarEntry {
        examples: vec![example.clone()],
        ..point.clone()
    };
    rsx! {
        div { class: "face",
            div { class: "word", lang: "ja", "{point.pattern}" }
            if !point.reading.is_empty() {
                div { class: "reading", lang: "ja", "{point.reading}" }
            }
            if !point.covers.is_empty() {
                div { class: "pattern-covers", lang: "ja", {point.covers.join("・")} }
            }
            div { class: "grammar-prompt-meaning", "{point.meaning}" }
        }
        div { class: "grammar-back",
            if *full.read() {
                GrammarExplanation { entry: taught }
            } else {
                Formation { lines: point.formation.clone() }
                ExampleList { examples: vec![example] }
            }
            button { class: "link",
                onclick: move |_| full.toggle(),
                if *full.read() { "Hide full explanation ▴" } else { "Full explanation ▾" }
            }
        }
        div { class: "row train-actions",
            button { class: "primary",
                onmounted: focus,
                onclick: move |_| on_next.call(()),
                "Try it"
            }
        }
    }
}

#[component]
fn Formation(lines: Vec<String>) -> Element {
    rsx! {
        ul { class: "grammar-patterns", lang: "ja",
            for (k, line) in lines.into_iter().enumerate() {
                li { key: "{k}", Struck { text: line } }
            }
        }
    }
}

/// Focuses the element, so Enter goes on without the mouse.
async fn focus(e: MountedEvent) {
    if let Err(err) = e.set_focus(true).await {
        warn!("grammar training: focus failed: {err:?}");
    }
}

/// An example with its point blanked, or its English alone (`whole`), then
/// the answer.
#[component]
fn Question(
    point: GrammarEntry,
    example: Example,
    /// Right after the lesson: the formation shows from the start.
    easy: bool,
    /// The whole sentence is asked, from its English.
    whole: bool,
    /// (right, another example of this point next)
    on_answer: EventHandler<(bool, bool)>,
    /// Asks on another example instead, nothing counted.
    on_swap: EventHandler<()>,
) -> Element {
    let mut turn = use_signal(|| Turn {
        formation: easy,
        ..Turn::default()
    });
    let word = BlankWord::of(&example);
    let blank = word
        .as_ref()
        .map(|w| w.blank.clone())
        .or_else(|| Blank::of(&example))
        .unwrap_or_default();
    let base = {
        let (point, example, blank) = (point.clone(), example.clone(), blank.clone());
        use_resource(move || {
            let (point, example, blank) = (point.clone(), example.clone(), blank.clone());
            async move {
                // Only a point that is a word's form needs it.
                if whole
                    || !example.word.is_empty()
                    || (point.check == AnswerCheck::Forms && point.reads.is_empty())
                {
                    return None;
                }
                let words = sentence_words(&plain(&example.ja)).await.ok()?;
                blank.base_word(&point, &words)
            }
        })
    };
    let base = word
        .map(|w| w.base)
        .or_else(|| base.read().clone().flatten());

    let mut check = {
        let (point, example) = (point.clone(), example.clone());
        move || {
            let answer = turn.peek().answer.clone();
            if turn.peek().checking || turn.peek().revealed {
                return;
            }
            // Nothing typed: answered in the head, the user judges.
            if answer.trim().is_empty() {
                turn.with_mut(|t| t.revealed = true);
                return;
            }
            if whole && !has_japanese(&answer) {
                turn.with_mut(|t| {
                    t.romaji = true;
                    t.verdict = None;
                });
                return;
            }
            turn.with_mut(|t| t.checking = true);
            let checked = answer.clone();
            let (point, example) = (point.clone(), example.clone());
            spawn(async move {
                let (fitted, verdict) = if whole {
                    let verdict = judge_whole(&point, &example, &answer).await;
                    (answer, verdict)
                } else {
                    judge(&point, &example, &answer).await
                };
                turn.with_mut(|t| {
                    t.checking = false;
                    // Shown meanwhile: the answer was given away.
                    if t.revealed {
                        return;
                    }
                    // The same answer again: the user stands by it.
                    let verdict = match verdict {
                        BlankVerdict::Slip(_)
                        | BlankVerdict::Stray(_)
                        | BlankVerdict::Misused(..)
                            if t.verdict.as_ref() == Some(&verdict) && t.fitted == fitted =>
                        {
                            BlankVerdict::RightPoint
                        }
                        v => v,
                    };
                    t.right = match verdict {
                        BlankVerdict::Right | BlankVerdict::RightPoint => Some(true),
                        BlankVerdict::Wrong(_) => Some(false),
                        BlankVerdict::Close(_)
                        | BlankVerdict::Slip(_)
                        | BlankVerdict::Stray(_)
                        | BlankVerdict::Misused(..)
                        | BlankVerdict::Word(_)
                        | BlankVerdict::Differs(_)
                        | BlankVerdict::Unchecked => None,
                    };
                    t.revealed = !matches!(
                        verdict,
                        BlankVerdict::Close(_)
                            | BlankVerdict::Slip(_)
                            | BlankVerdict::Stray(_)
                            | BlankVerdict::Misused(..)
                            | BlankVerdict::Word(_)
                    );
                    // What was checked, whatever was typed meanwhile.
                    if t.revealed {
                        t.answer = checked;
                    }
                    t.fitted = fitted;
                    t.verdict = Some(verdict);
                });
            });
        }
    };

    let show_words = {
        let example = example.clone();
        move |_| {
            if turn.peek().words_loading {
                return;
            }
            turn.with_mut(|t| t.words_loading = true);
            let example = example.clone();
            spawn(async move {
                let words = match sentence_words(&plain(&example.ja)).await {
                    Ok(w) => hint_words(&w, &example),
                    Err(e) => {
                        warn!("sentence_words failed: {e}");
                        Vec::new()
                    }
                };
                turn.with_mut(|t| {
                    t.words_loading = false;
                    t.words = Some(words);
                });
            });
        }
    };

    let t = turn.read().clone();
    if !t.revealed {
        let shown = if t.answer.trim().is_empty() {
            "　".to_owned()
        } else {
            t.answer.clone()
        };
        let empty = t.answer.trim().is_empty();
        let mut on_key = check.clone();
        return rsx! {
            div { class: "face grammar-prompt",
                if whole {
                    div { class: "grammar-prompt-en", "{example.en}" }
                } else {
                    div { class: "train-sentence", lang: "ja",
                        "{blank.before}"
                        span { class: "train-blank", "{shown}" }
                        if let Some(base) = base {
                            span { class: "train-base", "（{base}）" }
                        }
                        "{blank.after}"
                    }
                    div { class: "muted grammar-prompt-meaning", "{example.en}" }
                }
                div { class: "grammar-prompt-meaning", "{point.meaning}" }
            }
            if t.formation {
                Formation { lines: point.formation.clone() }
            }
            if let Some(words) = t.words.clone() {
                WordHints { words }
            }
            div { class: "grammar-answer",
                input {
                    r#type: "text",
                    lang: "ja",
                    class: "grammar-answer-input",
                    placeholder: if whole {
                        "Write the sentence"
                    } else {
                        "Fill the blank"
                    },
                    autocomplete: "off",
                    autocapitalize: "none",
                    "aria-label": if whole { "Your sentence in Japanese" } else { "What goes in the blank" },
                    onmounted: focus,
                    // No `value`: echoing it back breaks Japanese IME
                    // composition on Android (see the lookup search box).
                    oninput: move |e| turn.with_mut(|t| {
                        t.romaji = false;
                        // A sentence is kept as typed: it may hold words in
                        // Latin letters.
                        t.answer = if whole {
                            e.value()
                        } else {
                            answer_to_kana(&e.value())
                        };
                    }),
                    onkeydown: move |e| {
                        // Enter also ends an IME composition: that one isn't
                        // a submit.
                        if e.key() == Key::Enter && !e.is_composing() {
                            e.prevent_default();
                            on_key();
                        }
                    },
                }
                if t.romaji {
                    div { class: "grammar-verdict close", role: "status",
                        "Type this one in Japanese: romaji only works in the blank."
                    }
                }
                if let Some(BlankVerdict::Close(pattern)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        "{pattern} is close, but this one practises another point. Try again."
                    }
                }
                if let Some(BlankVerdict::Misused(why, instead)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        {misused_note(&point.pattern, *why, instead.as_deref())}
                    }
                }
                if let Some(BlankVerdict::Word(slip)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        match slip {
                            WordSlip::Missing => "The blank holds ",
                            WordSlip::Form => "Right point, but ",
                        }
                        span { lang: "ja", "{example.word}" }
                        match slip {
                            WordSlip::Missing => " too: write it before the point, in the right form.",
                            WordSlip::Form => " isn\u{2019}t in the right form before it. Try again.",
                        }
                    }
                }
                if let Some(BlankVerdict::Stray(left)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        "The point is there, but "
                        span { lang: "ja", "{left}" }
                        " looks like a typo. Fix it, or check again to keep it."
                    }
                }
                if let Some(BlankVerdict::Slip(slip)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        "Right point, wrong form: "
                        match slip {
                            Slip::NeedsNegative => "the sentence is negative.",
                            Slip::NotNegative => "the sentence isn't negative.",
                            Slip::NeedsPast => "the sentence is in the past.",
                            Slip::NotPast => "the sentence isn't in the past.",
                        }
                        " Try again."
                    }
                }
                div { class: "train-links",
                    if !t.formation {
                        button { class: "link",
                            onclick: move |_| turn.with_mut(|t| t.formation = true),
                            "Formation"
                        }
                    }
                    if whole && t.words.is_none() {
                        button { class: "link", disabled: t.words_loading,
                            onclick: show_words,
                            if t.words_loading { "Words…" } else { "Words" }
                        }
                    }
                    button { class: "link",
                        onclick: move |_| turn.with_mut(|t| {
                            t.revealed = true;
                            // Nothing typed: answered in the head, the user
                            // judges. Typed, it is given up.
                            t.right = (!empty).then_some(false);
                        }),
                        "Show answer"
                    }
                }
                button { class: "primary",
                    disabled: empty || t.checking,
                    onclick: move |_| check(),
                    if t.checking { "Checking…" } else { "Check" }
                    kbd { "aria-hidden": "true", "Enter" }
                }
            }
        };
    }

    // Without its other examples: they are the questions to come.
    let bare = GrammarEntry {
        examples: Vec::new(),
        ..point.clone()
    };
    let used_note = |used: &[String], none: &str| {
        if used.is_empty() {
            none.to_owned()
        } else {
            format!("You used {}", used.join(", "))
        }
    };
    let note = match &t.verdict {
        Some(BlankVerdict::RightPoint) if !whole => {
            Some(("ok", "✓ Right, in another form".to_owned()))
        }
        Some(BlankVerdict::Right | BlankVerdict::RightPoint) => Some(("ok", "✓ Right".to_owned())),
        Some(BlankVerdict::Differs(g)) => Some(("close", format!("Still right? {}", gaps_note(g)))),
        Some(BlankVerdict::Wrong(used)) => Some((
            "miss",
            used_note(
                used,
                if whole {
                    "The point is missing"
                } else {
                    "Not this one"
                },
            ),
        )),
        Some(
            BlankVerdict::Close(_)
            | BlankVerdict::Slip(_)
            | BlankVerdict::Stray(_)
            | BlankVerdict::Misused(..)
            | BlankVerdict::Word(_)
            | BlankVerdict::Unchecked,
        )
        | None => None,
    };
    let differs = matches!(t.verdict, Some(BlankVerdict::Differs(_)));
    rsx! {
        if let Some((class, text)) = note {
            div { class: "grammar-verdict {class}", role: "status", "{text}" }
        }
        if whole {
            ProductionBack {
                point: point.clone(),
                example,
                compact: true,
                answer: t.answer.clone(),
                accepted: matches!(
                    t.verdict,
                    Some(BlankVerdict::Right | BlankVerdict::RightPoint)
                ),
            }
        } else {
            div { class: "grammar-back",
                if !t.fitted.is_empty() && t.verdict != Some(BlankVerdict::Right) {
                    div { class: "grammar-your-answer",
                        div { class: "muted", "Your answer" }
                        div { class: "jp", lang: "ja",
                            "{blank.before}"
                            span { class: "train-blank", "{t.fitted}" }
                            "{blank.after}"
                        }
                    }
                }
                ExampleList { examples: vec![example] }
            }
        }
        PointLine { point: bare }
        div { class: "row train-actions",
            div { class: "train-links",
                // The check can be wrong either way: the user has the last word.
                if let Some(right) = t.right
                    && t.verdict.is_some()
                {
                    button { class: "link",
                        onclick: move |_| turn.with_mut(|t| t.right = Some(!right)),
                        match (right, &t.verdict) {
                            (false, Some(BlankVerdict::Wrong(_))) => "I was right",
                            (false, _) => "Missed · undo",
                            (true, Some(BlankVerdict::Wrong(_))) => "Right · undo",
                            (true, _) => "Count as missed",
                        }
                    }
                }
                button { class: "link",
                    onclick: move |_| match t.right {
                        Some(right) => on_answer.call((right, true)),
                        None => on_swap.call(()),
                    },
                    "Another example"
                }
            }
            if let Some(right) = t.right {
                button { class: "primary",
                    onmounted: focus,
                    onclick: move |_| on_answer.call((right, false)),
                    "Next"
                    kbd { "aria-hidden": "true", "Enter" }
                }
            } else {
                button { class: "outline",
                    onclick: move |_| on_answer.call((false, false)),
                    "Missed it"
                }
                // Not one Enter away when the sentences differ: that is to
                // be looked at.
                if differs {
                    button { class: "primary",
                        onclick: move |_| on_answer.call((true, false)),
                        "It's right"
                    }
                } else {
                    button { class: "primary",
                        onmounted: focus,
                        onclick: move |_| on_answer.call((true, false)),
                        "Knew it"
                        kbd { "aria-hidden": "true", "Enter" }
                    }
                }
            }
        }
    }
}

/// The point in one line; a tap unfolds its explanation.
#[component]
fn PointLine(point: GrammarEntry) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        button { class: "train-point",
            "aria-expanded": *open.read(),
            onclick: move |_| open.toggle(),
            span { class: "w", lang: "ja", "{point.pattern}" }
            span { class: "g", "{point.meaning}" }
            span { "aria-hidden": "true", if *open.read() { "▴" } else { "▾" } }
        }
        if *open.read() {
            GrammarExplanation { entry: point }
        }
    }
}

/// The end: how each point went and, after Discover, which ones to stage.
#[component]
fn Recap(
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
                    div { class: "muted", style: "font-size: 13px;", "Tick the points to keep in your deck." }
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
            div { class: "helper", style: "text-align: center; margin-top: 12px;",
                "{n} staged. Accept them in "
                Link { to: Route::NewGrammar {}, "Staged" }
                " to start reviewing."
            }
        }
        div { class: "row", style: "justify-content: center; gap: 8px; margin-top: 16px; flex-wrap: wrap;",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_says_what_differs() {
        use crate::grammar::{FormSlip, RoleSlip};
        let g = Gaps {
            missing: vec!["日曜日".into()],
            roles: vec![RoleSlip {
                reference: "今日は".into(),
                answer: "今日が".into(),
            }],
            forms: vec![FormSlip {
                slip: Slip::NeedsPast,
                word: "でした".into(),
            }],
            unrelated: false,
        };
        assert_eq!(
            gaps_note(&g),
            "no 日曜日 · 今日は → 今日が · should be past: でした"
        );
    }

    #[test]
    fn the_range_takes_open_swapped_and_outside_ends() {
        let range = |from, to| {
            Setup {
                from,
                to,
                ..Setup::default()
            }
            .range(40)
        };
        assert_eq!(range(None, None), (1, 40));
        assert_eq!(range(Some(20), None), (20, 40));
        assert_eq!(range(None, Some(5)), (1, 5));
        assert_eq!(range(Some(30), Some(21)), (21, 30));
        assert_eq!(range(Some(0), Some(500)), (1, 40));
        assert_eq!(range(Some(50), None), (40, 40));
        assert_eq!(Setup::default().range(0), (1, 1));
    }

    #[test]
    fn a_setup_kept_before_sizes_still_loads() {
        let mut old = serde_json::to_value(Setup::default()).unwrap();
        old.as_object_mut().unwrap().remove("size");
        let s: Setup = serde_json::from_value(old).unwrap();
        assert_eq!(s.size, SessionSize::Five);
    }

    #[test]
    fn each_mode_takes_its_points() {
        use CardStatus as C;
        let mut s = Setup::default();
        let taken = |s: &Setup, m| {
            [
                None,
                Some(C::Staging),
                Some(C::Active),
                Some(C::Graduated),
                Some(C::Known),
            ]
            .map(|st| s.takes(m, st))
        };
        assert_eq!(
            taken(&s, TrainMode::Discover),
            [true, false, false, false, false]
        );
        assert_eq!(
            taken(&s, TrainMode::Practise),
            [false, true, true, false, false]
        );
        s.learned = true;
        assert_eq!(
            taken(&s, TrainMode::Practise),
            [false, true, true, true, false]
        );
    }
}
