//! Grammar results on the lookup page.
//!
//! A card per grammar point. Closed, it shows what a glance needs: the
//! pattern, its level, the meaning, how it attaches and two examples.
//! Open, it adds every construction, the explanation, the notes, all the
//! examples and the points worth comparing.

use dioxus::prelude::*;

use crate::audio::example_audio_url;
use crate::example_words::TappableExample;
use crate::grammar::{Example, GrammarEntry, Span, form_runs, struck_runs};
use crate::icons::{Icon, IconName};
use crate::types::CardItem;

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
                    span { class: "freq-badge", "{entry.badge()}" }
                    span {
                        class: "grammar-chevron",
                        title: if is_open { "Close" } else { "Open" },
                        Icon { name: IconName::ChevronDown, size: 18 }
                    }
                }
                div { class: "gloss grammar-meaning", "{entry.meaning}" }
                if deck_button {
                    crate::components::DeckButton {
                        item: CardItem::Grammar(entry.seq),
                        noun: "grammar point",
                        class: "grammar-deck",
                        on_change: on_deck_change,
                    }
                }
                if !is_open {
                    if let Some(first) = entry.formation.first() {
                        div { class: "grammar-structure", lang: "ja", Struck { text: first.clone() } }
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
                            FormationLine { key: "{i}", line: line.clone() }
                        }
                    }
                }
                ExplanationText { text: entry.explanation.clone() }
                GrammarNotes { notes: entry.notes.clone() }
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
    const SEARCH: &str = "https://bee-san.github.io/bees-ultimate-grammar-dictionary/?q=";
    let mut url = String::from(SEARCH);
    for b in pattern.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            url.push('%');
            for nibble in [b >> 4, b & 0xF] {
                if let Some(d) = char::from_digit(u32::from(nibble), 16) {
                    url.push(d.to_ascii_uppercase());
                }
            }
        }
    }
    url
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

/// Everything an open entry holds, for the back of a review card and an
/// opened staged point: forms,
/// every construction, the explanation, the notes, all the examples and the
/// points worth comparing. The comparisons are plain text there, so reading
/// them never leaves the page.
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
                        FormationLine { key: "{i}", line: line.clone() }
                    }
                }
            }
            ExplanationText { text: entry.explanation.clone() }
            GrammarNotes { notes: entry.notes.clone() }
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

/// The explanation: paragraphs split on a blank line, their lines kept
/// apart. A paragraph of several lines whose first ends in a colon opens
/// with that line as a label, in the muted colour: a use, then its
/// examples under it.
#[component]
fn ExplanationText(text: String) -> Element {
    rsx! {
        for (i, para) in text.split("\n\n").enumerate() {
            p { key: "{i}", class: "grammar-p",
                if let Some((label, rest)) = para.split_once('\n').filter(|(l, _)| l.ends_with(':')) {
                    span { class: "grammar-use",
                        Struck { text: label.to_owned() }
                    }
                    br {}
                    Lines { text: rest.to_owned() }
                } else {
                    Lines { text: para.to_owned() }
                }
            }
        }
    }
}

/// A formation line, as a list item. A tap on a form it names (Verb［て］)
/// unfolds how to make it under the line; another tap folds it.
#[component]
fn FormationLine(line: String) -> Element {
    // Which run's rule is showing.
    let mut open = use_signal(|| None::<usize>);
    let runs = form_runs(&line);
    let shown = *open.read();
    let rule = shown.and_then(|i| runs.get(i)?.1);
    rsx! {
        li {
            for (i, (run, rule)) in runs.iter().enumerate() {
                if rule.is_some() {
                    button {
                        key: "{i}",
                        class: "grammar-form",
                        title: "How to make this form",
                        "aria-expanded": if shown == Some(i) { "true" } else { "false" },
                        onclick: move |_| open.set(if shown == Some(i) { None } else { Some(i) }),
                        Struck { text: run.to_string() }
                    }
                } else {
                    Struck { key: "{i}", text: run.to_string() }
                }
            }
            if let Some(rule) = rule {
                div { class: "grammar-form-rule",
                    for (i, step) in rule.iter().copied().flatten().enumerate() {
                        div { key: "{i}", "{step}" }
                    }
                }
            }
        }
    }
}

/// `text` with its struck letters (［い̶］) drawn struck: fonts misplace
/// the combining stroke the notation writes them with.
#[component]
pub(crate) fn Struck(text: String) -> Element {
    rsx! {
        for (i, (run, struck)) in struck_runs(&text).into_iter().enumerate() {
            if struck {
                s { key: "{i}", "{run}" }
            } else {
                span { key: "{i}", "{run}" }
            }
        }
    }
}

/// `text`'s lines, one under another: a note's fact, then its examples.
#[component]
fn Lines(text: String) -> Element {
    rsx! {
        for (i, line) in text.lines().enumerate() {
            if i > 0 {
                br {}
            }
            Struck { text: line.to_owned() }
        }
    }
}

/// The notes section: one note as a paragraph, several as a list.
#[component]
fn GrammarNotes(notes: Vec<String>) -> Element {
    rsx! {
        if let [note] = notes.as_slice() {
            div { class: "grammar-section",
                div { class: "grammar-section-title", "Notes" }
                p { class: "grammar-p",
                    Lines { text: note.clone() }
                }
            }
        } else if !notes.is_empty() {
            div { class: "grammar-section",
                div { class: "grammar-section-title", "Notes" }
                ul { class: "grammar-notes",
                    for (i, note) in notes.iter().enumerate() {
                        li { key: "{i}",
                            Lines { text: note.clone() }
                        }
                    }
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
