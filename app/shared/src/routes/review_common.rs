//! Pieces shared by the word and kanji review tabs: the answer/rating buttons
//! and the keyboard shortcuts that drive them.

#[cfg(target_arch = "wasm32")]
use std::cell::Cell;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;

use dioxus::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

use crate::drill_log;
use crate::sync::schedule_sync;
use crate::types::{ReviewLog, SrsCard};

/// An answer from the current session that can still be taken back.
#[derive(Clone)]
pub(crate) struct Answered {
    /// The card as it was before the answer; `None` for a drill, which
    /// changes no card.
    pub prev: Option<SrsCard>,
    pub row: ReviewLog,
    /// The card's position in the session, to step back to.
    pub idx: usize,
    /// How many session results there were before this answer.
    pub results: usize,
}

/// Restores the card and retracts its logged answer, locally and on the
/// server at the next sync.
pub(crate) async fn undo_answer(a: &Answered) -> Result<(), String> {
    let undo = drill_log::undo_row(&a.row);
    crate::idb::undo_answer(a.prev.as_ref(), &a.row, &undo).await?;
    schedule_sync();
    Ok(())
}

/// One session kind a [`ModePicker`] offers.
#[derive(Clone, PartialEq)]
pub(crate) struct ModeChoice {
    pub key: &'static str,
    pub label: &'static str,
    pub helper: &'static str,
    /// Cards due in it now; none disables it.
    pub due: usize,
    /// The one picked last time, outlined.
    pub last: bool,
}

/// The list of session kinds a review tab starts from (grammar: recognition,
/// production or both), each with its due count.
#[component]
pub(crate) fn ModePicker(choices: Vec<ModeChoice>, on_pick: EventHandler<&'static str>) -> Element {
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

pub(crate) fn rating_label(r: u8) -> &'static str {
    match r {
        1 => "Again",
        2 => "Hard",
        4 => "Easy",
        _ => "Good",
    }
}

#[cfg(target_arch = "wasm32")]
fn event_target(e: &web_sys::KeyboardEvent) -> Option<web_sys::HtmlElement> {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
}

#[cfg(target_arch = "wasm32")]
/// Whether a key event is aimed at a text field, where digits and spaces are
/// input rather than review shortcuts. Checkboxes, radios and other non-text
/// inputs don't count: they would otherwise switch the shortcuts off silently
/// for as long as they keep focus.
fn typing_in_field(e: &web_sys::KeyboardEvent) -> bool {
    event_target(e).is_some_and(|el| match el.tag_name().as_str() {
        "TEXTAREA" | "SELECT" => true,
        "INPUT" => !matches!(
            el.get_attribute("type")
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "checkbox" | "radio" | "button" | "submit" | "reset" | "range" | "color" | "file"
        ),
        _ => el.is_content_editable(),
    })
}

#[cfg(target_arch = "wasm32")]
/// The rating (1–4) a key press stands for, by physical key so the digit row
/// works on any layout (AZERTY types `&é"'` there unshifted). Numpad keys only
/// count with NumLock on — off, they are End/↓/PgDn/← and mean scrolling.
fn rating_key(e: &web_sys::KeyboardEvent) -> Option<u8> {
    let code = e.code();
    let digit = if let Some(d) = code.strip_prefix("Digit") {
        d
    } else {
        code.strip_prefix("Numpad")
            .filter(|_| e.key() == code["Numpad".len()..])?
    };
    match digit.parse() {
        Ok(r @ 1..=4) => Some(r),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
/// Desktop shortcuts for a review session: Space/Enter reveals the answer,
/// 1–4 rate it, Z undoes the last answer (also from the recap screen). `in_session` says whether a card is on screen; `show_back`
/// whether its answer is showing.
///
/// Bound on the document so the keys work without focusing anything; the
/// listeners are removed when the calling component is dropped. Call it
/// unconditionally, like any hook.
pub(crate) fn use_review_shortcuts(
    in_session: impl Fn() -> bool + 'static,
    show_back: Signal<bool>,
    mut reveal: impl FnMut() + 'static,
    mut rate: impl FnMut(u8) + 'static,
    mut undo: impl FnMut() + 'static,
) {
    use_hook(move || {
        let document = web_sys::window().and_then(|w| w.document())?;
        // The DOM listener runs outside Dioxus, where `spawn` (used by both
        // actions) has no runtime. Re-entering the component's scope runs them
        // synchronously, against the same state the checks below just read.
        // Held weakly: the runtime owns this hook, so a strong handle would
        // keep both alive in a cycle.
        let runtime = Rc::downgrade(&dioxus::core::Runtime::current());
        let scope = dioxus::core::current_scope_id();
        // Whether focus last moved by Tab rather than a click. A control the
        // user tabbed to keeps its native Space/Enter; one merely left focused
        // by a click must not swallow the reveal. Tracked by hand because
        // `:focus-visible` turns on for mouse-focused elements as soon as any
        // key is pressed in Chromium.
        let tabbed = Rc::new(Cell::new(false));
        let on_pointer = {
            let tabbed = tabbed.clone();
            gloo_events::EventListener::new(&document, "pointerdown", move |_| tabbed.set(false))
        };
        let on_key = gloo_events::EventListener::new(&document, "keydown", move |e| {
            let Some(e) = e.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            if e.key() == "Tab" {
                tabbed.set(true);
                return;
            }
            // Leave browser shortcuts alone, don't let a held key rate a run of
            // cards, and never steal keys being typed into a field. Shift is
            // allowed: AZERTY users reach the digits with it.
            if e.ctrl_key() || e.alt_key() || e.meta_key() || e.repeat() || typing_in_field(e) {
                return;
            }
            let Some(runtime) = runtime.upgrade() else {
                return;
            };
            // By letter, not physical key: Z sits elsewhere on AZERTY.
            if matches!(e.key().as_str(), "z" | "Z") {
                e.prevent_default();
                runtime.in_scope(scope, &mut undo);
                return;
            }
            if !in_session() {
                return;
            }
            if *show_back.peek() {
                let Some(r) = rating_key(e) else {
                    return;
                };
                e.prevent_default();
                runtime.in_scope(scope, || rate(r));
            } else {
                let on_control =
                    tabbed.get() && event_target(e).is_some_and(|el| el.tag_name() != "BODY");
                if !matches!(e.key().as_str(), " " | "Enter") || on_control {
                    return;
                }
                // Otherwise Space also scrolls the page, and re-clicks a button
                // that kept focus from a mouse click.
                e.prevent_default();
                runtime.in_scope(scope, &mut reveal);
            }
        });
        Some(Rc::new((on_key, on_pointer)))
    });
}

/// Natively (Android) there's no keyboard to bind: touch drives the buttons.
/// Still a hook, so call sites keep the same hook order on every target.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn use_review_shortcuts(
    _in_session: impl Fn() -> bool + 'static,
    _show_back: Signal<bool>,
    _reveal: impl FnMut() + 'static,
    _rate: impl FnMut(u8) + 'static,
    _undo: impl FnMut() + 'static,
) {
    use_hook(|| ());
}

/// The full-width "Show answer" button, with its shortcut hint.
#[component]
pub(crate) fn ShowAnswerButton(on_reveal: EventHandler<()>) -> Element {
    rsx! {
        button { class: "primary", style: "width: 100%;",
            onclick: move |_| on_reveal.call(()),
            "Show answer"
            kbd { "aria-hidden": "true", "Space" }
        }
    }
}

/// Again/Hard/Good/Easy, with their shortcut hints. `disabled` while a rating
/// is being saved; ratings above `max` are off (a production card answered
/// with a hint). `failed` says the last press couldn't be saved.
#[component]
pub(crate) fn RateButtons(
    disabled: bool,
    #[props(default = 4)] max: u8,
    /// The rating a check suggests, outlined; the user still picks.
    #[props(default)]
    suggested: Option<u8>,
    failed: bool,
    on_rate: EventHandler<u8>,
) -> Element {
    rsx! {
        if failed {
            div { class: "error", role: "alert", style: "margin-bottom: 8px;",
                "Couldn't save your answer. Rate the card again to retry."
            }
        }
        div { class: "rate-grid",
            for (r, class) in [(1u8, "danger"), (2, "warning"), (3, "success"), (4, "primary")] {
                button { key: "{r}",
                    class: if suggested == Some(r) { "{class} suggested" } else { "{class}" },
                    title: if suggested == Some(r) { "Suggested by the stroke check" } else { "" },
                    disabled: disabled || r > max,
                    onclick: move |_| on_rate.call(r),
                    "{rating_label(r)}"
                    kbd { "aria-hidden": "true", "{r}" }
                }
            }
        }
    }
}

/// Takes back the last answer: a small icon, shown while there is one to take back.
#[component]
pub(crate) fn UndoButton(disabled: bool, on_undo: EventHandler<()>) -> Element {
    rsx! {
        button { class: "undo", disabled,
            title: "Undo the last answer (Z)",
            "aria-label": "Undo the last answer",
            onclick: move |_| on_undo.call(()),
            "↶"
        }
    }
}

#[component]
pub(crate) fn TabButton(
    active: bool,
    onclick: EventHandler<MouseEvent>,
    #[props(into)] label: String,
) -> Element {
    let class = if active { "active" } else { "" };
    rsx! {
        button { class: "{class}", onclick: move |e| onclick.call(e), "{label}" }
    }
}
