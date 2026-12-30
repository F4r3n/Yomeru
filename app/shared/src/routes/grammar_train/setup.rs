//! The Train tab's start page: what to train on, how, and which points.

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

use crate::components::Stepper;
use crate::grammar::train::{
    AnswerWith, Candidate, MAX_NEW, SessionSize, TrainMode, pick_practice,
};
use crate::grammar::{GrammarSummary, Jlpt};
use crate::types::{CardItem, CardStatus};

use super::Train;
use crate::routes::grammar_coverage::Tab;
use crate::routes::review::shuffle;

/// The setup last used, kept on this device.
pub(super) const SETUP_KEY: &str = "yomeru.grammar_train";

/// What to train on.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Setup {
    tab: Tab,
    /// Places in the tab's study order, from 1; `None` for its ends.
    from: Option<usize>,
    to: Option<usize>,
    discover: bool,
    /// Practise graduated points too.
    learned: bool,
    #[serde(default)]
    pub(super) with: AnswerWith,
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

/// A point the setup offers: its place in the study order, and its card's
/// status if it is in the deck.
type Offered = (usize, GrammarSummary, Option<CardStatus>);

/// The page before a session.
#[component]
pub(super) fn SetupPage(train: Train) -> Element {
    let mut changing = train.changing;
    let s = train.setup.read().clone();
    let m = s.mode();
    let all = train.points.read();
    let d = train.deck.read();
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
    let offered: Vec<Offered> = in_range
        .iter()
        .filter(|(_, p)| s.takes(m, status(p.seq)))
        .map(|(n, p)| (*n, (*p).clone(), status(p.seq)))
        .collect();
    let ticked: Vec<u32> = offered
        .iter()
        .map(|(_, p, _)| p.seq)
        .filter(|q| !train.skipped.read().contains(q))
        .collect();
    let session_size = s.size.of(m, ticked.len());
    let (session_offered, session_ticked) = (offered.len(), ticked.len());
    let on_start = move |_| {
        let picked = match m {
            TrainMode::Discover => ticked.iter().copied().take(session_size).collect(),
            TrainMode::Practise => {
                let (d, t) = (train.deck.peek(), train.trained.peek());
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
        train.start(m, train.setup.peek().with, picked, false);
    };
    let holds = |st: CardStatus| in_range.iter().any(|(_, p)| status(p.seq) == Some(st));
    // Why there is nothing to train on; an error speaks for itself.
    let nothing = if session_offered > 0
        || train.err.read().is_some()
        || train.deck_err.read().is_some()
    {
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
    let summary = summary(&s, (from, to), total, session_offered, session_ticked);

    rsx! {
        div { class: "train-setup",
            if let Some(e) = train.err.read().clone() {
                div { class: "card error", "Couldn't load the grammar: {e}" }
            }
            if let Some(e) = train.deck_err.read().clone() {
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
                        onclick: move |_| train.change(|s| s.discover = discover),
                        "{name} · {n}"
                    }
                }
            }
            div { class: "page-tabs",
                for t in Tab::ALL {
                    button {
                        key: "{t}",
                        class: if t == s.tab { "active" } else { "" },
                        onclick: move |_| train.change(|s| {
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
                    "aria-expanded": *train.changing.read(),
                    onclick: move |_| changing.toggle(),
                    if *train.changing.read() { "Close ▴" } else { "Change ▾" }
                }
            }
            if *train.changing.read() {
                Settings { train, s: s.clone(), total, offered }
            }
            if let Some(why) = nothing {
                div { class: "helper muted", "{why}" }
            }
            button { class: "primary",
                disabled: session_size == 0 || train.deck_err.read().is_some() || *train.starting.read(),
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

/// The settings under the summary line.
#[component]
fn Settings(train: Train, s: Setup, total: usize, offered: Vec<Offered>) -> Element {
    let small = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let last = small(total.max(1));
    rsx! {
            div { class: "card train-settings",
            div { class: "train-range",
                span { "Points" }
                Stepper {
                    label: "First point",
                    value: s.from.map(small),
                    empty: 1,
                    min: 1,
                    max: last,
                    on_change: move |n: Option<u32>| train.change(|s| s.from = n.map(|n| n as usize)),
                }
                span { "to" }
                Stepper {
                    label: "Last point",
                    value: s.to.map(small),
                    empty: last,
                    min: 1,
                    max: last,
                    on_change: move |n: Option<u32>| train.change(|s| s.to = n.map(|n| n as usize)),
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
                                onclick: move |_| train.change(|s| s.size = size),
                                "{name}"
                            }
                        }
                    }
                }
                if s.discover && s.size == SessionSize::All {
                    div { class: "muted", style: "font-size: var(--text-sm); margin-top: var(--space-2);",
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
                                    onclick: move |_| train.change(|s| s.with = with),
                                    "{name}"
                                }
                            }
                        }
                    }
                    div { class: "muted", style: "font-size: var(--text-sm); margin-top: var(--space-2);",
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
                            train.change(|s| s.learned = on);
                        },
                    }
                    "Include graduated points"
                }
            }
            if !offered.is_empty() {
                PointPicker { train, offered }
            }
            }
    }
}

/// The points offered, to untick those to leave out.
#[component]
fn PointPicker(train: Train, offered: Vec<Offered>) -> Element {
    let (mut skipped, mut show_points) = (train.skipped, train.show_points);
    let offered_seqs: Vec<u32> = offered.iter().map(|(_, p, _)| p.seq).collect();
    let none_ticked = offered_seqs.iter().all(|q| skipped.read().contains(q));
    rsx! {
                div { class: "row", style: "gap: var(--space-4);",
                    button { class: "link",
                        "aria-expanded": *train.show_points.read(),
                        onclick: move |_| show_points.toggle(),
                        if *train.show_points.read() { "Hide the points ▴" } else { "Choose the points ▾" }
                    }
                    if *train.show_points.read() {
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
                if *train.show_points.read() {
                    div { class: "train-points",
                        for (n, p, st) in offered {
                            label { key: "{p.seq}", class: "word-row grammar-list-row train-row",
                                input {
                                    r#type: "checkbox",
                                    checked: !train.skipped.read().contains(&p.seq),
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

/// The setup in one line, over the settings a tap unfolds.
fn summary(
    s: &Setup,
    (from, to): (usize, usize),
    total: usize,
    offered: usize,
    ticked: usize,
) -> String {
    let mut parts = vec![if (from, to) == (1, total) {
        format!("All {total} points")
    } else {
        format!("Points {from}–{to}")
    }];
    if offered != ticked {
        parts.push(format!("{ticked} ticked"));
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

#[cfg(test)]
mod tests {
    use super::*;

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
