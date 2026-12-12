use dioxus::prelude::*;
use examples_types::ExampleEntry;
use jmdict_types::{PartOfSpeech, WordEntry};

use crate::dict::{frequency_label, preferred_headword, primary_reading};
use crate::types::{CardStatus, MAX_PRIORITY};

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
            div { class: "row", style: "justify-content: space-between; align-items: baseline; margin-bottom: 10px;",
                div {
                    div { class: "row", style: "align-items: baseline; gap: 8px;",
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
                div { class: "row", style: "gap: 8px; align-items: baseline;",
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
                                        span { class: "muted", style: "margin-right: 4px;", "{si + 1}." }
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
