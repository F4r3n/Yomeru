//! Grammar results on the lookup page.
//!
//! A card per grammar point. Closed, it shows what a glance needs: the
//! pattern, its level, the meaning, how it attaches and two examples.
//! Open, it adds every construction, the explanation, the notes, all the
//! examples and the points worth comparing.

use dioxus::prelude::*;

use crate::audio::example_audio_url;
use crate::example_words::TappableExample;
use crate::grammar::{Example, GrammarEntry, PointId, Span};
use crate::icons::{Icon, IconName};
use crate::idb::{bump_priority, delete_card, get_cards_of, mark_known, put_cards, reset_card};
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardDirection, CardItem, CardStatus, MAX_PRIORITY, SrsCard};

/// Examples a closed card previews.
const PREVIEW_EXAMPLES: usize = 2;
/// Other spellings listed before "+N".
const FORMS_SHOWN: usize = 6;

/// A grammar section titled `title`: `entries` as cards. `on_search`
/// searches a pattern a card links to.
#[component]
pub fn GrammarResults(
    title: String,
    entries: Vec<GrammarEntry>,
    on_search: EventHandler<String>,
) -> Element {
    if entries.is_empty() {
        return rsx! { Fragment {} };
    }
    rsx! {
        div { class: "result-block grammar-results",
            div { class: "section-title", "{title}" }
            for entry in entries {
                GrammarEntryCard { key: "{entry.id}", entry, on_search: Some(on_search) }
            }
        }
    }
}

/// One point's card, closed at first (also the Sentence tab's).
#[component]
pub fn GrammarEntryCard(
    entry: GrammarEntry,
    /// Searches a pattern the card links to (none: no links).
    on_search: Option<EventHandler<String>>,
    /// The add-to-deck button; a review's card is in the deck already.
    #[props(default = true)]
    deck_button: bool,
    /// Told when the add-to-deck button changes the point's cards.
    on_deck_change: Option<EventHandler<()>>,
) -> Element {
    let mut open = use_signal(|| false);
    let is_open = *open.read();
    let shown_examples = if is_open {
        entry.examples.len()
    } else {
        PREVIEW_EXAMPLES
    };
    let hidden_forms = entry.forms.len().saturating_sub(FORMS_SHOWN);
    let forms = entry
        .forms
        .iter()
        .take(FORMS_SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join("、");

    rsx! {
        div { class: if is_open { "card grammar-card open" } else { "card grammar-card" },
            div {
                class: "grammar-head clickable",
                onclick: move |_| open.toggle(),
                div { class: "grammar-title",
                    span { class: "pattern-stack",
                        span { class: "headword", lang: "ja", "{entry.pattern}" }
                        if !entry.reading.is_empty() {
                            span { class: "pattern-reading", lang: "ja", "{entry.reading}" }
                        }
                        if !entry.covers.is_empty() {
                            span { class: "pattern-covers", lang: "ja", {entry.covers.join("・")} }
                        }
                    }
                    span { class: "freq-badge", "{entry.jlpt}" }
                    span {
                        class: "grammar-chevron",
                        title: if is_open { "Close" } else { "Open" },
                        Icon { name: IconName::ChevronDown, size: 18 }
                    }
                }
                div { class: "gloss grammar-meaning", "{entry.meaning}" }
                if deck_button {
                    GrammarDeckButton { id: entry.id, seq: entry.seq, on_change: on_deck_change }
                }
                if !is_open {
                    if let Some(first) = entry.formation.first() {
                        div { class: "grammar-structure", lang: "ja", "{first}" }
                    }
                }
            }
            if is_open {
                if !forms.is_empty() {
                    div { class: "grammar-forms muted", lang: "ja",
                        "Also: {forms}"
                        if hidden_forms > 0 { " +{hidden_forms}" }
                    }
                }
                div { class: "grammar-section",
                    div { class: "grammar-section-title", "Formation" }
                    ul { class: "grammar-patterns", lang: "ja",
                        for (i, line) in entry.formation.iter().enumerate() {
                            li { key: "{i}", "{line}" }
                        }
                    }
                }
                p { class: "grammar-p", "{entry.explanation}" }
                if !entry.notes.is_empty() {
                    div { class: "grammar-section",
                        div { class: "grammar-section-title", "Notes" }
                        p { class: "grammar-p", "{entry.notes}" }
                    }
                }
            }
            if !entry.examples.is_empty() {
                div { class: if is_open { "grammar-section" } else { "" },
                    if is_open {
                        div { class: "grammar-section-title", "Examples" }
                    }
                    ExampleList {
                        examples: entry.examples.iter().take(shown_examples).cloned().collect::<Vec<_>>(),
                        on_search,
                    }
                }
            }
            if is_open && on_search.is_some() && !entry.related.is_empty() {
                div { class: "grammar-see",
                    span { class: "muted", "Compare" }
                    for rel in entry.related.iter().cloned() {
                        button {
                            key: "{rel.id}",
                            class: "chip",
                            lang: "ja",
                            onclick: move |_| {
                                if let Some(f) = on_search {
                                    f.call(rel.pattern.clone());
                                }
                            },
                            "{rel.pattern}"
                        }
                    }
                }
            }
            if is_open {
                a {
                    class: "grammar-more-link",
                    href: "{bee_search_url(&entry.pattern)}",
                    target: "_blank",
                    rel: "noopener",
                    "More on Bee's Ultimate Grammar Dictionary ↗"
                }
            }
        }
    }
}

/// Bee-san's grammar dictionary site, searched for `pattern`: a search
/// rather than a page, so nothing of theirs is stored here and no id can go
/// stale. No `level`: theirs can differ from ours (Bunpro's).
fn bee_search_url(pattern: &str) -> String {
    use std::fmt::Write;
    const SEARCH: &str = "https://bee-san.github.io/bees-ultimate-grammar-dictionary/?q=";
    let mut url = String::from(SEARCH);
    for b in pattern.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            write!(url, "%{b:02X}").expect("writing to a String cannot fail");
        }
    }
    url
}

/// The point's cards in the deck: Add, then the staging priority like a
/// word, then its state. Add makes both cards of the entry's `seq`
/// (recognition and production); the button shows the recognition card's
/// state, which the production card's follows on Add, promote and reset.
/// The recognition card among a point's cards, the one its button shows.
fn recognition(cards: Vec<SrsCard>) -> Option<SrsCard> {
    cards
        .into_iter()
        .find(|c| c.direction == CardDirection::Recognition)
}

#[component]
fn GrammarDeckButton(id: PointId, seq: u32, on_change: Option<EventHandler<()>>) -> Element {
    let item = CardItem::Grammar(seq);
    let mut card = use_signal(|| None::<SrsCard>);
    let mut busy = use_signal(|| false);
    use_effect(use_reactive!(|item| {
        spawn(async move {
            match get_cards_of(item).await {
                Ok(cards) => card.set(recognition(cards)),
                Err(e) => warn!("get_cards_of(grammar {seq}) failed: {e}"),
            }
        });
    }));

    let refresh = move || async move {
        match get_cards_of(item).await {
            Ok(cards) => card.set(recognition(cards)),
            Err(e) => warn!("get_cards_of(grammar {seq}) failed: {e}"),
        }
        if let Some(f) = on_change {
            f.call(());
        }
    };
    let on_add = move |e: MouseEvent| {
        e.stop_propagation();
        if *busy.peek() {
            return;
        }
        busy.set(true);
        spawn(async move {
            let current = card.peek().clone();
            let res = match current {
                None => put_cards(&SrsCard::new_cards(item, now_ms())).await,
                Some(_) => bump_priority(item).await,
            };
            match res {
                Ok(()) => schedule_sync(),
                Err(e) => warn!("adding grammar card {id} failed: {e}"),
            }
            refresh().await;
            busy.set(false);
        });
    };
    let on_known = move |e: MouseEvent| {
        e.stop_propagation();
        if *busy.peek() {
            return;
        }
        busy.set(true);
        spawn(async move {
            match mark_known(item, now_ms()).await {
                Ok(()) => schedule_sync(),
                Err(e) => warn!("marking grammar {seq} known failed: {e}"),
            }
            refresh().await;
            busy.set(false);
        });
    };
    let on_unknown = move |e: MouseEvent| {
        e.stop_propagation();
        if *busy.peek() {
            return;
        }
        busy.set(true);
        spawn(async move {
            match delete_card(item).await {
                Ok(()) => schedule_sync(),
                Err(e) => warn!("unmarking grammar {seq} failed: {e}"),
            }
            refresh().await;
            busy.set(false);
        });
    };
    let on_reset = move |e: MouseEvent| {
        e.stop_propagation();
        spawn(async move {
            let confirmed = crate::rt::confirm(
                "Reset this grammar point's SRS progress? This can't be undone.",
            )
            .await;
            if !confirmed {
                return;
            }
            match reset_card(item, now_ms()).await {
                Ok(()) => schedule_sync(),
                Err(e) => warn!("reset_card(grammar {seq}) failed: {e}"),
            }
            refresh().await;
        });
    };

    let current = card.read().clone();
    let disabled = *busy.read();
    rsx! {
        div { class: "grammar-deck",
            if current.as_ref().is_none_or(|c| c.status == CardStatus::Staging) {
                button {
                    class: "outline",
                    title: "I already know this grammar point: keep it out of my reviews",
                    disabled,
                    onclick: on_known,
                    "I know it"
                }
            }
            match current {
                None => rsx! {
                    button { class: "primary", disabled, onclick: on_add, "+ Add to deck" }
                },
                Some(c) if c.status == CardStatus::Staging && c.priority >= MAX_PRIORITY => rsx! {
                    button { class: "success", disabled: true, "★ Staged · Priority maxed ({MAX_PRIORITY})" }
                },
                Some(c) if c.status == CardStatus::Staging => rsx! {
                    button { class: "success", disabled, onclick: on_add, "☆ Staged · +Priority (★{c.priority})" }
                },
                Some(c) if c.status == CardStatus::Known => rsx! {
                    button {
                        class: "success",
                        title: "Take this grammar point off my known ones",
                        disabled,
                        onclick: on_unknown,
                        "✓ Known · Undo"
                    }
                },
                Some(c) => rsx! {
                    button { class: "success", onclick: on_reset,
                        if c.status == CardStatus::Graduated { "✓ Graduated · Reset" } else { "✓ In deck · Reset" }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::bee_search_url;

    #[test]
    fn the_bee_link_searches_the_encoded_pattern() {
        assert_eq!(
            bee_search_url("くらい"),
            "https://bee-san.github.io/bees-ultimate-grammar-dictionary/?q=%E3%81%8F%E3%82%89%E3%81%84"
        );
        assert_eq!(
            bee_search_url("a b&c"),
            "https://bee-san.github.io/bees-ultimate-grammar-dictionary/?q=a%20b%26c"
        );
    }
}

/// Everything an open entry holds, for the back of a review card: forms,
/// every construction, the explanation, the notes, all the examples and the
/// points worth comparing. The comparisons are plain text there, so reading
/// them never leaves the session.
#[component]
pub(crate) fn GrammarExplanation(entry: GrammarEntry) -> Element {
    let forms = entry.forms.join("、");
    let related = entry
        .related
        .iter()
        .map(|r| r.pattern.as_str())
        .collect::<Vec<_>>()
        .join("、");
    rsx! {
        div { class: "grammar-full",
            if !forms.is_empty() {
                div { class: "grammar-forms muted", lang: "ja", "Also: {forms}" }
            }
            div { class: "grammar-section",
                div { class: "grammar-section-title", "Formation" }
                ul { class: "grammar-patterns", lang: "ja",
                    for (i, line) in entry.formation.iter().enumerate() {
                        li { key: "{i}", "{line}" }
                    }
                }
            }
            p { class: "grammar-p", "{entry.explanation}" }
            if !entry.notes.is_empty() {
                div { class: "grammar-section",
                    div { class: "grammar-section-title", "Notes" }
                    p { class: "grammar-p", "{entry.notes}" }
                }
            }
            if !entry.examples.is_empty() {
                div { class: "grammar-section",
                    div { class: "grammar-section-title", "Examples" }
                    ExampleList { examples: entry.examples.clone() }
                }
            }
            if !related.is_empty() {
                div { class: "grammar-see",
                    span { class: "muted", "Compare" }
                    span { lang: "ja", "{related}" }
                }
            }
        }
    }
}

/// The examples, Japanese over English; a tap on a word opens its cards
/// under the example. `on_search` is for those grammar cards' links.
#[component]
pub(crate) fn ExampleList(
    examples: Vec<Example>,
    on_search: Option<EventHandler<String>>,
) -> Element {
    rsx! {
        div { class: "grammar-examples",
            for (i, ex) in examples.into_iter().enumerate() {
                div { key: "{i}", class: "grammar-example",
                    TappableExample {
                        parts: ex
                            .ja
                            .iter()
                            .map(|s| match s {
                                Span::Text { text } => (text.clone(), false),
                                Span::Highlight { text } => (text.clone(), true),
                            })
                            .collect::<Vec<_>>(),
                        en: ex.en.clone(),
                        on_search,
                        audio: example_audio_url(&ex.audio),
                    }
                }
            }
        }
    }
}
