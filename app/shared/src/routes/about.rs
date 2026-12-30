use dioxus::prelude::*;

use crate::app::Route;

#[component]
pub fn AboutTab() -> Element {
    let version = env!("CARGO_PKG_VERSION");

    rsx! {
        div {
            div { class: "page-header",
                div { class: "actions",
                    span { class: "pill", "v{version}" }
                }
            }

            div { class: "card",
                div { class: "section-title", "Data sources" }
                h3 { style: "margin-bottom: var(--space-3);", "Dictionaries & corpora" }
                div { class: "col", style: "gap: var(--space-3);",
                    div { class: "row", style: "justify-content: space-between; align-items: baseline;",
                        div {
                            div { style: "font-weight: 600;", "JMdict" }
                            div { class: "muted", style: "font-size: var(--text-sm);", "Japanese-Multilingual Dictionary" }
                        }
                        a { href: "https://www.edrdg.org/jmdict/j_jmdict.html", target: "_blank",
                            class: "link", "EDRDG ↗" }
                    }
                    hr { class: "divider" }
                    div { class: "row", style: "justify-content: space-between; align-items: baseline;",
                        div {
                            div { style: "font-weight: 600;", "KANJIDIC" }
                            div { class: "muted", style: "font-size: var(--text-sm);", "Kanji information" }
                        }
                        a { href: "https://www.edrdg.org/wiki/index.php/KANJIDIC_Project", target: "_blank",
                            class: "link", "EDRDG ↗" }
                    }
                    hr { class: "divider" }
                    div { class: "row", style: "justify-content: space-between; align-items: baseline;",
                        div {
                            div { style: "font-weight: 600;", "KanjiVG" }
                            div { class: "muted", style: "font-size: var(--text-sm);", "Kanji parts" }
                        }
                        a { href: "https://kanjivg.tagaini.net", target: "_blank",
                            class: "link", "kanjivg.tagaini.net ↗" }
                    }
                    hr { class: "divider" }
                    div { class: "row", style: "justify-content: space-between; align-items: baseline;",
                        div {
                            div { style: "font-weight: 600;", "Kanji frequency" }
                            div { class: "muted", style: "font-size: var(--text-sm);", "Kanji usage on Wikipedia, by scriptin (with Tatoeba)" }
                        }
                        a { href: "https://github.com/scriptin/kanji-frequency", target: "_blank",
                            class: "link", "GitHub ↗" }
                    }
                    hr { class: "divider" }
                    div { class: "row", style: "justify-content: space-between; align-items: baseline;",
                        div {
                            div { style: "font-weight: 600;", "Tatoeba" }
                            div { class: "muted", style: "font-size: var(--text-sm);", "Example sentences" }
                        }
                        a { href: "https://tatoeba.org/", target: "_blank",
                            class: "link", "tatoeba.org ↗" }
                    }
                }
                p { class: "muted", style: "margin-top: var(--space-4); font-size: var(--text-xs);",
                    "EDRDG files are used in conformance with the "
                    a { href: "https://www.edrdg.org/edrdg/licence.html", target: "_blank",
                        class: "link", "EDRDG licence" }
                    " and licensed under CC BY-SA 4.0. KanjiVG is © Ulrich Apel, licensed under CC BY-SA 3.0. Tatoeba sentences are licensed under CC BY 2.0 FR. The kanji frequency data is licensed under CC BY 4.0."
                }
            }

            div { class: "card",
                div { class: "section-title", "License" }
                p { class: "muted", style: "font-size: var(--text-sm);",
                    "Yomeru is © F4r3n, licensed under the Apache License 2.0. Its kanji mnemonics and part names are licensed under CC BY-SA 4.0. "
                    a { href: "https://github.com/F4r3n/Yomeru", target: "_blank",
                        class: "link", "Source code ↗" }
                }
            }

            div { class: "card",
                div { class: "section-title", "Scheduler" }
                h3 { style: "margin-bottom: var(--space-1);", "FSRS-7" }
                p { class: "muted", style: "font-size: var(--text-sm);",
                    "Reviews use the FSRS-7 algorithm via "
                    a { href: "https://github.com/open-spaced-repetition/fsrs-rs", target: "_blank",
                        class: "link", "fsrs-rs ↗" }
                    ". Tune it from the Review tab."
                }
            }

            div { class: "card",
                div { class: "section-title", "Privacy" }
                p { class: "muted", style: "font-size: var(--text-sm);",
                    "No ads, no analytics, no tracking. What a sync server stores, and how to delete it: "
                    Link { to: Route::Privacy {}, class: "link", "privacy policy" }
                    "."
                }
            }
        }
    }
}
