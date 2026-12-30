use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use examples_types::ExampleEntry;
use jmdict_types::{PartOfSpeech, WordEntry};

use crate::dict::{frequency_label, preferred_headword, primary_reading};
use crate::idb::{bump_priority, delete_card, get_cards_of, mark_known, put_cards, reset_card};
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardItem, CardStatus, MAX_PRIORITY, SrsCard};

/// An on/off setting: `label`, then a checkbox drawn as a sliding switch.
/// Clicking the label flips it too; screen readers hear a switch.
/// Rows a long list renders at first; [`ShowMore`] adds this many again.
pub const PAGE: usize = 200;

/// "Show N more" under a list cut at a page, when `more` rows are hidden.
#[component]
pub fn ShowMore(more: usize, onclick: EventHandler<MouseEvent>) -> Element {
    if more == 0 {
        return rsx! {};
    }
    rsx! {
        div { style: "text-align: center; margin-top: var(--space-2);",
            button { class: "link", onclick: move |e| onclick.call(e), "Show {more.min(PAGE)} more" }
        }
    }
}

#[component]
pub fn Switch(label: String, checked: bool, on_change: EventHandler<bool>) -> Element {
    rsx! {
        label { class: "switch-row",
            span { "{label}" }
            input {
                r#type: "checkbox",
                role: "switch",
                class: "switch",
                checked,
                onchange: move |e| on_change.call(e.checked()),
            }
        }
    }
}

/// How long a [`Stepper`] button is held before it repeats, then how often.
const HOLD_MS: u32 = 400;
const REPEAT_MS: u32 = 70;

/// `value` one up or down, within `min..=max`.
fn stepped(value: u32, up: bool, min: u32, max: u32) -> u32 {
    let next = if up {
        value.saturating_add(1)
    } else {
        value.saturating_sub(1)
    };
    next.min(max).max(min)
}

/// A number between − and + buttons, which repeat while held. It can be
/// typed too: `on_change` gets what is there, even out of bounds, and `None`
/// when that isn't a number. A narrow screen has only the number.
#[component]
pub fn Stepper(
    /// What the number is, for screen readers.
    label: String,
    value: Option<u32>,
    /// Shown greyed when there is no value, and what the buttons start from.
    #[props(default)]
    empty: u32,
    min: u32,
    #[props(default = u32::MAX)] max: u32,
    on_change: EventHandler<Option<u32>>,
) -> Element {
    let shown = value.unwrap_or(empty);
    // The number now, for a held button, which outlives the render.
    let mut now = use_hook(|| CopyValue::new(shown));
    now.set(shown);
    let mut hold = use_hook(|| CopyValue::new(Option::<dioxus::core::Task>::None));
    // The press on hand has repeated: its click is not one more step.
    let mut repeated = use_hook(|| CopyValue::new(false));

    // Whether the number moved.
    let mut step = move |up: bool| {
        let from = *now.peek();
        let to = stepped(from, up, min, max);
        if to != from {
            now.set(to);
            on_change.call(Some(to));
        }
        to != from
    };
    let mut release = move || {
        if let Some(t) = hold.write().take() {
            t.cancel();
        }
    };
    let mut press = move |up: bool| {
        release();
        repeated.set(false);
        hold.set(Some(spawn(async move {
            crate::rt::sleep_ms(HOLD_MS).await;
            while step(up) {
                repeated.set(true);
                crate::rt::sleep_ms(REPEAT_MS).await;
            }
        })));
    };
    let button = move |up: bool, name: String| {
        let at_end = if up { shown >= max } else { shown <= min };
        rsx! {
            button {
                r#type: "button",
                "aria-label": name,
                // Not `disabled`: it would lose the focus, and the release
                // of a button held down to the end.
                "aria-disabled": at_end,
                onpointerdown: move |e| {
                    if e.trigger_button() == Some(MouseButton::Primary) {
                        press(up);
                    }
                },
                onpointerup: move |_| release(),
                onpointerleave: move |_| release(),
                onpointercancel: move |_| release(),
                // A long touch.
                oncontextmenu: move |e| e.prevent_default(),
                onclick: move |_| {
                    if !repeated.replace(false) {
                        step(up);
                    }
                },
                if up { "+" } else { "−" }
            }
        }
    };
    rsx! {
        div { class: "stepper",
            {button(false, format!("{label}: less"))}
            input {
                r#type: "number",
                inputmode: "numeric",
                min: "{min}",
                max: "{max}",
                "aria-label": label.clone(),
                placeholder: "{empty}",
                value: value.map(|n| n.to_string()).unwrap_or_default(),
                oninput: move |e| on_change.call(e.value().parse().ok()),
            }
            {button(true, format!("{label}: more"))}
        }
    }
}

pub fn pos_label(p: &PartOfSpeech) -> String {
    // Debug repr is "Adjective" / "AdjectiveNa" etc — readable enough for now.
    format!("{p:?}")
}

pub fn pos_list(ps: &[PartOfSpeech]) -> String {
    ps.iter().map(pos_label).collect::<Vec<_>>().join(", ")
}

#[component]
pub fn EntryCard(
    entry: WordEntry,
    on_add: Option<EventHandler<u32>>,
    on_reset: Option<EventHandler<u32>>,
    on_select: Option<EventHandler<()>>,
    #[props(default)] status: Option<CardStatus>,
    /// Current priority score, for the Staging button's label. Irrelevant
    /// once `status` is `Active` (priority is staging-only).
    #[props(default)]
    priority: u32,
    /// True while a deck change for this word is in flight (or, in lookup,
    /// until the next search): disables the deck buttons so a slow write
    /// can't be raced by another click.
    #[props(default)]
    locked: bool,
    /// The spelling the text used (活かす): the title when it is one of the
    /// entry's kanji forms, the usual one (生かす) shown beside it.
    #[props(default)]
    spelling: Option<String>,
    /// Marks the word known; shown beside Add while it isn't studied yet.
    #[props(default)]
    on_known: Option<EventHandler<u32>>,
    /// Takes a known word back to not studied; replaces Reset when given.
    #[props(default)]
    on_unknown: Option<EventHandler<u32>>,
) -> Element {
    let preferred = preferred_headword(&entry).to_string();
    let title = spelling
        .filter(|s| *s != preferred && entry.kanji_forms.iter().any(|k| k.text == *s))
        .unwrap_or_else(|| preferred.clone());
    let reading = primary_reading(&entry).to_string();
    // When the title is the kana reading (kana-preferred entry), surface the
    // kanji writing underneath in smaller text. Otherwise show the reading.
    // A title in the text's own spelling shows the usual one beside it.
    let kana_titled = title == reading;
    let sub_kanji = if kana_titled {
        entry.kanji_forms.first().map(|k| k.text.clone())
    } else if title != preferred {
        Some(preferred)
    } else {
        None
    };
    let show_reading = !kana_titled && !reading.is_empty() && reading != title;
    let freq = frequency_label(&entry);
    let on_add_for = entry.sequence;
    let sense_count = entry.senses.len();
    let clickable = on_select.is_some();
    let card_class = if clickable { "card clickable" } else { "card" };
    let known_handler = on_known.filter(|_| matches!(status, None | Some(CardStatus::Staging)));

    rsx! {
        div {
            class: "{card_class}",
            onclick: move |_| {
                if let Some(s) = on_select {
                    s.call(());
                }
            },
            div { class: "row", style: "justify-content: space-between; align-items: baseline; margin-bottom: var(--space-3);",
                div {
                    div { class: "row", style: "align-items: baseline; gap: var(--space-2);",
                        div { class: "headword", "{title}" }
                        if let Some(k) = sub_kanji {
                            div { class: "kanji-sub", "{k}" }
                        }
                        if let Some(f) = freq {
                            span { class: "freq-badge", "{f}" }
                        }
                    }
                    if show_reading {
                        div { class: "reading", "{reading}" }
                    }
                }
                div { class: "row", style: "gap: var(--space-2); align-items: baseline;",
                if let Some(known) = known_handler {
                    button {
                        class: "outline",
                        title: "I already know this word: keep it out of my reviews",
                        disabled: locked,
                        onclick: move |e| {
                            e.stop_propagation();
                            known.call(on_add_for);
                        },
                        "I know it"
                    }
                }
                if let Some(handler) = on_add {
                    if status == Some(CardStatus::Active) && on_reset.is_some() {
                        button {
                            class: "success",
                            onclick: move |e| {
                                e.stop_propagation();
                                if let Some(reset) = on_reset {
                                    reset.call(on_add_for);
                                }
                            },
                            "✓ In list · Reset"
                        }
                    } else if status == Some(CardStatus::Active) {
                        button { class: "success", disabled: true, "✓ Added" }
                    } else if status == Some(CardStatus::Graduated) && on_reset.is_some() {
                        button {
                            class: "success",
                            onclick: move |e| {
                                e.stop_propagation();
                                if let Some(reset) = on_reset {
                                    reset.call(on_add_for);
                                }
                            },
                            "✓ Graduated · Reset"
                        }
                    } else if status == Some(CardStatus::Graduated) {
                        button { class: "success", disabled: true, "✓ Graduated" }
                    } else if let Some(unknown) = on_unknown.filter(|_| status == Some(CardStatus::Known)) {
                        button {
                            class: "success",
                            title: "Take this word off my known words",
                            disabled: locked,
                            onclick: move |e| {
                                e.stop_propagation();
                                unknown.call(on_add_for);
                            },
                            "✓ Known · Undo"
                        }
                    } else if status == Some(CardStatus::Known) && on_reset.is_some() {
                        button {
                            class: "success",
                            title: "Reset to start studying it",
                            onclick: move |e| {
                                e.stop_propagation();
                                if let Some(reset) = on_reset {
                                    reset.call(on_add_for);
                                }
                            },
                            "✓ Known · Reset"
                        }
                    } else if status == Some(CardStatus::Known) {
                        button { class: "success", disabled: true, "✓ Known" }
                    } else if status == Some(CardStatus::Staging) {
                        if priority >= MAX_PRIORITY {
                            button {
                                class: "success",
                                disabled: true,
                                "★ Staged · Priority maxed ({MAX_PRIORITY})"
                            }
                        } else if locked {
                            button {
                                class: "success",
                                disabled: true,
                                "☆ Staged · +Priority (★{priority})"
                            }
                        } else {
                            button {
                                class: "success",
                                onclick: move |e| {
                                    e.stop_propagation();
                                    handler.call(on_add_for);
                                },
                                "☆ Staged · +Priority (★{priority})"
                            }
                        }
                    } else if locked {
                        button { class: "primary", disabled: true, "+ Add" }
                    } else {
                        button {
                            class: "primary",
                            onclick: move |e| {
                                e.stop_propagation();
                                handler.call(on_add_for);
                            },
                            "+ Add"
                        }
                    }
                }
                }
            }
            for (si, sense) in entry.senses.iter().enumerate() {
                {
                    let needs_divider = si > 0;
                    rsx! {
                        if needs_divider {
                            hr { class: "divider" }
                        }
                        div {
                            if !sense.pos.is_empty() {
                                div { class: "pos", "{pos_list(&sense.pos)}" }
                            }
                            for gloss in sense.glosses.iter() {
                                div { class: "gloss",
                                    if sense_count > 1 {
                                        span { class: "muted", style: "margin-right: var(--space-1);", "{si + 1}." }
                                    }
                                    "{gloss.text}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Where `word` is in an example's text, in bytes: where the build marked
/// it, else its first literal occurrence.
fn word_in_example(ex: &ExampleEntry, word: &str) -> Option<std::ops::Range<usize>> {
    let s = ex.japanese.as_str();
    let (start, end) = match ex.mark {
        Some((from, len)) => {
            let byte = |c: u32| s.char_indices().nth(c as usize).map_or(s.len(), |(i, _)| i);
            (byte(from), byte(from + len))
        }
        None => {
            let i = s.find(word).filter(|_| !word.is_empty())?;
            (i, i + word.len())
        }
    };
    s.get(start..end).map(|_| start..end)
}

/// An example sentence in runs, the looked-up word's marked.
pub fn example_parts(example: &ExampleEntry, word: &str) -> Vec<(String, bool)> {
    let s = example.japanese.as_str();
    match word_in_example(example, word) {
        Some(mark) => vec![
            (s[..mark.start].to_owned(), false),
            (s[mark.clone()].to_owned(), true),
            (s[mark.end..].to_owned(), false),
        ],
        None => vec![(example.japanese.clone(), false)],
    }
}

/// What a [`DeckButton`] does to its item.
#[derive(Clone, Copy, PartialEq)]
enum DeckAction {
    /// Stages the item, or bumps its priority once staged.
    Add,
    Known,
    /// Takes a known item off: its cards are deleted.
    Unknown,
    Reset,
}

impl DeckAction {
    async fn apply(self, item: CardItem, exists: bool) -> Result<(), String> {
        match self {
            Self::Add if exists => bump_priority(item).await,
            Self::Add => put_cards(&SrsCard::new_cards(item, now_ms())).await,
            Self::Known => mark_known(item, now_ms()).await,
            Self::Unknown => delete_card(item).await,
            Self::Reset => reset_card(item, now_ms()).await,
        }
    }
}

/// The card a [`DeckButton`] shows: the one of `item`'s first direction,
/// which its other cards follow on add, promote and reset.
async fn shown_card(item: CardItem) -> Option<SrsCard> {
    let first = item.directions().first().copied();
    match get_cards_of(item).await {
        Ok(cards) => cards.into_iter().find(|c| Some(c.direction) == first),
        Err(e) => {
            warn!("get_cards_of({item:?}) failed: {e}");
            None
        }
    }
}

/// An item's place in the deck: Add, then the staging priority like a word,
/// then its state. `noun` names the item in titles and prompts.
#[component]
pub fn DeckButton(
    item: CardItem,
    noun: &'static str,
    /// Extra class on the button row.
    #[props(default)]
    class: &'static str,
    on_change: Option<EventHandler<()>>,
) -> Element {
    let mut card = use_signal(|| None::<SrsCard>);
    let mut busy = use_signal(|| false);
    use_effect(use_reactive!(|item| {
        spawn(async move { card.set(shown_card(item).await) });
    }));

    let act = move |action: DeckAction| {
        move |e: MouseEvent| {
            e.stop_propagation();
            if *busy.peek() {
                return;
            }
            busy.set(true);
            spawn(async move {
                let confirmed = action != DeckAction::Reset
                    || crate::rt::confirm(&format!(
                        "Reset this {noun}'s SRS progress? This can't be undone."
                    ))
                    .await;
                if confirmed {
                    let exists = card.peek().is_some();
                    match action.apply(item, exists).await {
                        Ok(()) => schedule_sync(),
                        Err(e) => warn!("deck change on {item:?} failed: {e}"),
                    }
                    card.set(shown_card(item).await);
                    if let Some(f) = on_change {
                        f.call(());
                    }
                }
                busy.set(false);
            });
        }
    };

    let current = card.read().clone();
    let disabled = *busy.read();
    rsx! {
        div { class: "deck-buttons {class}",
            if current.as_ref().is_none_or(|c| c.status == CardStatus::Staging) {
                button {
                    class: "link",
                    title: "I already know this {noun}: keep it out of my reviews",
                    disabled,
                    onclick: act(DeckAction::Known),
                    "I know it"
                }
            }
            match current {
                None => rsx! {
                    button { class: "primary", disabled, onclick: act(DeckAction::Add), "+ Add to deck" }
                },
                Some(c) if c.status == CardStatus::Staging && c.priority >= MAX_PRIORITY => rsx! {
                    button { class: "success", disabled: true, "★ Staged · Priority maxed ({MAX_PRIORITY})" }
                },
                Some(c) if c.status == CardStatus::Staging => rsx! {
                    button { class: "success", disabled, onclick: act(DeckAction::Add), "☆ Staged · +Priority (★{c.priority})" }
                },
                Some(c) if c.status == CardStatus::Known => rsx! {
                    button {
                        class: "success",
                        title: "Take this {noun} off my known ones",
                        disabled,
                        onclick: act(DeckAction::Unknown),
                        "✓ Known · Undo"
                    }
                },
                Some(c) => rsx! {
                    button { class: "success", disabled, onclick: act(DeckAction::Reset),
                        if c.status == CardStatus::Graduated { "✓ Graduated · Reset" } else { "✓ In deck · Reset" }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_stays_in_bounds_and_comes_back_to_them() {
        assert_eq!(stepped(5, true, 1, 10), 6);
        assert_eq!(stepped(5, false, 1, 10), 4);
        assert_eq!(stepped(10, true, 1, 10), 10);
        assert_eq!(stepped(1, false, 1, 10), 1);
        // Typed out of bounds.
        assert_eq!(stepped(500, false, 1, 10), 10);
        assert_eq!(stepped(0, true, 1, 10), 1);
        assert_eq!(stepped(u32::MAX, true, 0, u32::MAX), u32::MAX);
    }
}
