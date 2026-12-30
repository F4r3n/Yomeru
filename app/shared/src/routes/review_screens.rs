//! What the word, kanji and grammar review tabs show around their cards: the
//! session kinds to start from, the items the user keeps failing, and the
//! recap at the end.

use dioxus::prelude::*;

use crate::icons::{Icon, IconName};
use crate::idb::{GrammarMode, KanjiMode};
use crate::srs::DRILL_BATCH;

use super::review_common::UndoButton;
use super::review_session::ReviewSession;

// ── Session kinds ─────────────────────────────────────────────────────

/// The kinds of session a tab offers.
pub(crate) trait SessionMode: Copy + PartialEq + 'static {
    const ALL: [Self; 3];
    /// Device key of the kind picked last.
    const KEY: &'static str;
    /// The one a new device starts on.
    const FIRST: Self;

    fn as_str(self) -> &'static str;
    fn label(self) -> &'static str;
    /// What such a session asks, under its button.
    fn helper(self) -> &'static str;

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == s)
    }
}

impl SessionMode for KanjiMode {
    const ALL: [Self; 3] = KanjiMode::ALL;
    const KEY: &'static str = "yomeru.kanji_mode";
    /// Writing cards only come once asked for.
    const FIRST: Self = KanjiMode::Meaning;

    fn as_str(self) -> &'static str {
        KanjiMode::as_str(self)
    }
    fn label(self) -> &'static str {
        KanjiMode::label(self)
    }
    fn helper(self) -> &'static str {
        match self {
            KanjiMode::Mix => "Both kinds of card, one per kanji",
            KanjiMode::Meaning => "See the kanji, recall its meaning and readings",
            KanjiMode::Writing => "See a word, write its missing kanji",
        }
    }
}

impl SessionMode for GrammarMode {
    const ALL: [Self; 3] = GrammarMode::ALL;
    const KEY: &'static str = "yomeru.grammar_mode";
    const FIRST: Self = GrammarMode::Mix;

    fn as_str(self) -> &'static str {
        GrammarMode::as_str(self)
    }
    fn label(self) -> &'static str {
        GrammarMode::label(self)
    }
    fn helper(self) -> &'static str {
        match self {
            GrammarMode::Mix => "Both kinds of card, one per point",
            GrammarMode::Recognition => "See the pattern, recall what it means",
            GrammarMode::Production => "Read the English, write the Japanese",
        }
    }
}

/// The start of a tab with several kinds of session. A handle to signals,
/// like [`ReviewSession`].
#[derive(Clone, Copy)]
pub(crate) struct ModeStart<M: 'static> {
    mode: Signal<M>,
    /// Cards due in each kind, in [`SessionMode::ALL`] order.
    counts: Signal<[usize; 3]>,
    /// Start the session as soon as the kind picked has loaded.
    autostart: Signal<bool>,
    loaded: Signal<bool>,
}

/// Starts on the kind picked last on this device.
pub(crate) fn use_mode_start<M: SessionMode>() -> ModeStart<M> {
    use_hook(|| {
        let mode = crate::rt::kv_get::<String>(M::KEY)
            .as_deref()
            .and_then(M::parse)
            .unwrap_or(M::FIRST);
        ModeStart {
            mode: Signal::new(mode),
            counts: Signal::new([0; 3]),
            autostart: Signal::new(false),
            loaded: Signal::new(false),
        }
    })
}

impl<M: SessionMode> ModeStart<M> {
    /// The kind picked, without subscribing to it.
    pub fn current(self) -> M {
        *self.mode.peek()
    }

    pub fn is_loaded(self) -> bool {
        *self.loaded.read()
    }

    pub fn set_counts(mut self, counts: [usize; 3]) {
        self.counts.set(counts);
    }

    pub fn any_due(self) -> bool {
        self.counts.read().iter().any(|&n| n > 0)
    }

    /// Starts a session of kind `m`. `load` loads its cards first, unless
    /// they are the ones on hand.
    pub fn start<R: 'static>(mut self, m: M, session: ReviewSession<R>, load: impl FnOnce()) {
        if self.current() == m {
            if !session.cards.peek().is_empty() {
                session.start();
            }
            return;
        }
        self.mode.set(m);
        if let Err(e) = crate::rt::kv_set(M::KEY, &m.as_str().to_string()) {
            warn!("saving {} failed: {e}", M::KEY);
        }
        self.autostart.set(true);
        self.loaded.set(false);
        load();
    }

    /// Ends a load, its cards in `session`: starts the one [`Self::start`]
    /// asked for. Call it last, so a load dropped on the way leaves the start
    /// to the next one.
    pub fn finish_load<R: 'static>(mut self, session: ReviewSession<R>) {
        self.loaded.set(true);
        let go = *self.autostart.peek() && !session.cards.peek().is_empty();
        self.autostart.set(false);
        if go {
            session.start();
        }
    }

    /// The kinds, each with its due count.
    pub fn picker(self, mut on_pick: impl FnMut(M) + 'static) -> Element {
        let current = *self.mode.read();
        let choices: Vec<ModeChoice> = M::ALL
            .into_iter()
            .zip(*self.counts.read())
            .map(|(m, due)| ModeChoice {
                key: m.as_str(),
                label: m.label(),
                helper: m.helper(),
                due,
                last: m == current,
            })
            .collect();
        rsx! {
            ModePicker {
                choices,
                on_pick: move |key: &'static str| {
                    if let Some(m) = M::parse(key) {
                        on_pick(m);
                    }
                },
            }
        }
    }
}

/// One session kind a [`ModePicker`] offers.
#[derive(Clone, PartialEq)]
struct ModeChoice {
    key: &'static str,
    label: &'static str,
    helper: &'static str,
    /// Cards due in it now; none disables it.
    due: usize,
    /// The one picked last time, outlined.
    last: bool,
}

/// The list of session kinds a review tab starts from (grammar: recognition,
/// production or both), each with its due count.
#[component]
fn ModePicker(choices: Vec<ModeChoice>, on_pick: EventHandler<&'static str>) -> Element {
    rsx! {
        div { class: "review-modes",
            for c in choices {
                button {
                    key: "{c.key}",
                    class: if c.last { "review-mode last" } else { "review-mode" },
                    title: if c.last { "Last used" } else { "" },
                    disabled: c.due == 0,
                    onclick: move |_| on_pick.call(c.key),
                    span { class: "review-mode-text",
                        span { class: "review-mode-name", "{c.label}" }
                        span { class: "review-mode-helper", "{c.helper}" }
                    }
                    span { class: "review-mode-count", "{c.due}" }
                }
            }
        }
    }
}

/// The start screen with nothing due: when the next card is, or `none`.
#[component]
pub(crate) fn AllCaughtUp(next_due: Option<String>, none: &'static str) -> Element {
    rsx! {
        div { class: "empty-state",
            div { class: "glyph", Icon { name: IconName::CircleCheck, size: 44 } }
            div { class: "headline", "All caught up" }
            div { class: "helper",
                if let Some(m) = next_due { "{m}" } else { "{none}" }
            }
        }
    }
}

// ── Rows ──────────────────────────────────────────────────────────────

/// A word, a kanji or a grammar point in one line.
#[derive(Clone, PartialEq, Default)]
pub(crate) struct RowText {
    pub head: String,
    /// Empty when the row shows none.
    pub reading: String,
    pub gloss: String,
    /// Marks `head` as Japanese for the browser.
    pub ja: bool,
}

#[component]
fn ItemRow(
    text: RowText,
    /// Small muted text before the badge, e.g. "drilled 2×".
    note: Option<String>,
    badge: String,
    failed: bool,
) -> Element {
    let RowText {
        head,
        reading,
        gloss,
        ja,
    } = text;
    rsx! {
        div { class: "word-row",
            span { class: "w", lang: if ja { "ja" }, "{head}" }
            if !reading.is_empty() {
                span { class: "r", "{reading}" }
            }
            span { class: "g", title: "{gloss}", "{gloss}" }
            if let Some(n) = note {
                span { class: "n", "{n}" }
            }
            span { class: if failed { "badge fail" } else { "badge" }, "{badge}" }
        }
    }
}

// ── Trouble items ─────────────────────────────────────────────────────

/// What a [`TroubleList`] lists.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum TroubleKind {
    Words,
    Kanji,
}

/// One line of a [`TroubleList`].
#[derive(Clone, PartialEq)]
pub(crate) struct TroubleRow {
    pub key: String,
    pub text: RowText,
    pub fails: u32,
    /// Drill sessions this item was in, on this device.
    pub drilled: u32,
}

/// The card under the start screen: what the user keeps failing, and the
/// button that drills the next batch of it.
#[component]
pub(crate) fn TroubleList(
    kind: TroubleKind,
    rows: Vec<TroubleRow>,
    show_all: bool,
    on_toggle_all: EventHandler<()>,
    on_drill: EventHandler<()>,
) -> Element {
    let (one, many, many_first) = match kind {
        TroubleKind::Words => ("word", "words", "Words"),
        TroubleKind::Kanji => ("kanji", "kanji", "Kanji"),
    };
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
        div { class: "card", style: "margin-top: var(--space-4);",
            div { class: "row", style: "justify-content: space-between; margin-bottom: var(--space-2);",
                div { class: "section-title", style: "margin-bottom: 0;", "Trouble {many} · {total}" }
                button { class: "outline", onclick: move |_| on_drill.call(()),
                    Icon { name: IconName::Play, size: 14 }
                    "{drill_label}"
                }
            }
            details { class: "info",
                summary { Icon { name: IconName::Info, size: 13 } "How this works" }
                ul {
                    li { "{many_first} you keep failing." }
                    li { "A {one} leaves once a real review schedules it a month or more out." }
                    li { "Drills take {DRILL_BATCH} {many} at a time, least-drilled first." }
                    li { "Drilling never changes a {one}'s schedule." }
                }
            }
            div { class: "word-rows",
                for r in rows.into_iter().take(shown) {
                    ItemRow {
                        key: "{r.key}",
                        text: r.text,
                        note: (r.drilled > 0).then(|| format!("drilled {}×", r.drilled)),
                        badge: format!("failed {}×", r.fails),
                        failed: true,
                    }
                }
            }
            if total > DRILL_BATCH {
                div { style: "text-align: center; margin-top: var(--space-2);",
                    button { class: "link",
                        onclick: move |_| on_toggle_all.call(()),
                        if show_all { "Show less" } else { "Show all ({total})" }
                    }
                }
            }
        }
    }
}

// ── Recap ─────────────────────────────────────────────────────────────

/// One answered card, kept for the recap.
#[derive(Clone, PartialEq)]
pub(crate) struct Answer {
    /// The card's id.
    pub id: String,
    pub text: RowText,
    pub rating: u8,
    pub badge: String,
}

/// The end of a session: what was forgotten, what was remembered, and the
/// last answer to take back.
pub(crate) fn recap(
    session: ReviewSession<Answer>,
    mut undo: impl FnMut() + 'static,
    mut done: impl FnMut() + 'static,
) -> Element {
    let (forgot, remembered): (Vec<Answer>, Vec<Answer>) = session
        .results
        .read()
        .iter()
        .cloned()
        .partition(|r| r.rating == 1);
    let headline = if *session.drill.read() {
        "Drill complete!"
    } else {
        "Review complete!"
    };
    let next_due = session.next_due.read().clone();
    rsx! {
        div { class: "empty-state",
            div { class: "glyph", Icon { name: IconName::CircleCheck, size: 44 } }
            div { class: "headline", "{headline}" }
            div { class: "helper",
                "{remembered.len()} remembered · {forgot.len()} forgot"
                if let Some(m) = next_due { " · {m}" }
            }
        }
        if !forgot.is_empty() || !remembered.is_empty() {
            div { class: "recap-grid",
                RecapList {
                    title: format!("Forgot · {}", forgot.len()),
                    title_class: "section-title error",
                    empty: "Nothing forgotten — clean session.",
                    results: forgot,
                }
                RecapList {
                    title: format!("Remembered · {}", remembered.len()),
                    title_class: "section-title ok",
                    empty: "Nothing remembered this time.",
                    results: remembered,
                }
            }
        }
        div { class: "row", style: "justify-content: center; gap: var(--space-2); margin-top: var(--space-4);",
            if session.can_undo() {
                UndoButton { disabled: *session.saving.read(), on_undo: move |_| undo() }
            }
            button { class: "primary", onclick: move |_| done(), "Done" }
        }
    }
}

/// One column of the recap.
#[component]
fn RecapList(
    title: String,
    title_class: &'static str,
    empty: &'static str,
    results: Vec<Answer>,
) -> Element {
    rsx! {
        div { class: "card",
            div { class: "{title_class}", "{title}" }
            if results.is_empty() {
                div { class: "muted", style: "font-size: var(--text-sm);", "{empty}" }
            } else {
                div { class: "word-rows",
                    for r in results {
                        ItemRow {
                            key: "{r.id}",
                            text: r.text,
                            badge: r.badge,
                            failed: r.rating == 1,
                        }
                    }
                }
            }
        }
    }
}
