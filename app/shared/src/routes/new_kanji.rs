//! Kanji → New: the staged kanji, highest priority first. Accept one into
//! review, or reject it as known so it isn't staged again.

use std::collections::HashSet;

use dioxus::prelude::*;

use crate::app::Route;
use crate::icons::{Icon, IconName};
use crate::idb::{mark_known, promote_card};
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardItem, SrsCard};

use super::kanji_data::{KanjiDeckError, use_kanji_deck};
use super::review_kanji::KanjiDetail;

/// Staged kanji cards in list order: priority, then the order they came in.
pub fn sort_staged(cards: &mut [SrsCard]) {
    cards.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then(a.added_ms.total_cmp(&b.added_ms))
            .then(a.due_ms.total_cmp(&b.due_ms))
    });
}

#[component]
pub fn NewKanjiTab() -> Element {
    let deck = use_kanji_deck();
    let mut open = use_signal(|| None::<char>);
    // Decided rows, hidden at once so a second tap can't decide them again.
    let pending = use_signal(HashSet::<char>::new);

    // Accept puts the kanji in review; reject marks it known, since a deleted
    // card would be staged again from the words using it.
    let decide = move |k: char, accept: bool| {
        let mut pending = pending;
        if !pending.write().insert(k) {
            return;
        }
        spawn(async move {
            let item = CardItem::Kanji(k);
            let res = if accept {
                promote_card(item).await
            } else {
                mark_known(item, now_ms()).await
            };
            match res {
                Ok(()) => schedule_sync(),
                Err(e) => {
                    warn!(
                        "staged kanji {k}: {} failed: {e}",
                        if accept { "accept" } else { "reject" }
                    );
                    pending.write().remove(&k);
                }
            }
            deck.reload.call(());
        });
    };

    let kanji: Vec<(char, u32)> = deck
        .staged
        .read()
        .iter()
        .filter_map(|c| Some((c.kanji_char()?, c.priority)))
        .filter(|(k, _)| !pending.read().contains(k))
        .collect();
    if *deck.loading.read() {
        return rsx! {
            KanjiDeckError { deck }
            div { class: "loading", "Loading…" }
        };
    }
    if kanji.is_empty() {
        return rsx! {
            KanjiDeckError { deck }
            div { class: "empty-state",
                div { class: "glyph", Icon { name: IconName::Sparkles, size: 44 } }
                div { class: "headline", "No staged kanji" }
                div { class: "helper",
                    "Kanji of the words you accept wait here. Add others from the Lookup tab or Coverage."
                }
            }
        };
    }

    let open_k = *open.read();
    let entries = deck.entries.read();
    let used_in = deck.used_in.read();
    let count = kanji.len();
    rsx! {
        KanjiDeckError { deck }
        div { class: "page-header",
            div { class: "actions",
                span { class: "pill", "{count} staged" }
            }
        }
        div { class: "col",
            for (k, priority) in kanji {
                {
                    let entry = entries.get(&k).cloned();
                    let (reading, gloss) = entry
                        .as_ref()
                        .map(|e| (e.readings(2), e.gloss(3)))
                        .unwrap_or_default();
                    let words = used_in.get(&k).cloned().unwrap_or_default();
                    let n = words.len();
                    let is_open = open_k == Some(k);
                    rsx! {
                        div {
                            key: "{k}",
                            class: if is_open { "card staged-item open" } else { "card staged-item" },
                            onclick: move |_| open.set(if is_open { None } else { Some(k) }),
                            div { class: "si-head",
                                div { class: "headword", "{k}" }
                                if !reading.is_empty() {
                                    div { class: "reading", "{reading}" }
                                }
                                if priority > 0 {
                                    span { class: "freq-badge", "★ {priority}" }
                                }
                                if n > 0 {
                                    span { class: "muted", if n == 1 { "1 word" } else { "{n} words" } }
                                }
                                span { class: "muted", "{gloss}" }
                            }
                            div { class: "si-actions",
                                button {
                                    class: "success",
                                    onclick: move |e| {
                                        e.stop_propagation();
                                        decide(k, true);
                                    },
                                    "Accept"
                                }
                                button {
                                    class: "danger",
                                    title: "Mark as known: it won't be staged again",
                                    onclick: move |e| {
                                        e.stop_propagation();
                                        decide(k, false);
                                    },
                                    "Reject"
                                }
                            }
                            if is_open {
                                div {
                                    class: "entry-detail",
                                    // Taps inside (tabs, drawing) mustn't fold the card.
                                    onclick: move |e| e.stop_propagation(),
                                    KanjiDetail {
                                        kanji: k,
                                        info: entry,
                                        used_in: words,
                                        lookup_from: (Route::NewKanji {}, "New kanji"),
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_sort_by_priority_then_arrival() {
        let card = |k, priority, added_ms| SrsCard {
            priority,
            ..SrsCard::new_kanji(k, added_ms)
        };
        let mut cards = vec![
            card('一', 1, 0.0),
            card('二', 3, 5.0),
            card('三', 1, 2.0),
            card('四', 3, 1.0),
        ];
        sort_staged(&mut cards);
        let order: String = cards.iter().filter_map(SrsCard::kanji_char).collect();
        assert_eq!(order, "四二一三");
    }
}
