//! The search of a section (Words, Grammar): one box above its tabs for all of
//! them, how many items each tab has for it, and what a tab without a match
//! shows. What is found, and how, is in [`super::word_search`] and
//! [`super::grammar_search`].

use std::collections::HashSet;

use dioxus::prelude::*;

use crate::app::Route;
use crate::icons::{Icon, IconName};
use crate::routes::grammar_search::{self, ElsewherePoints};
use crate::routes::word_search::{self, ElsewhereWords};
use crate::sync::deck_generation;
use crate::types::{CardItem, CardKind, CardStatus, SrsCard};

/// Results shown on a tab that has no match of its own; Coverage lists the
/// rest.
pub(crate) const ELSEWHERE_MAX: usize = 10;

/// How many items the search finds, for the tabs' labels.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct MatchCounts {
    pub(crate) staged: usize,
    /// Under review or graduated, as List shows them.
    pub(crate) list: usize,
    pub(crate) coverage: usize,
}

/// The items of the deck, as the Staged and List tabs show them. One whose
/// cards differ, as a point's whose production card came later, is in both.
#[derive(Default)]
pub(crate) struct DeckItems {
    /// With a card in staging.
    pub(crate) staged: HashSet<CardItem>,
    /// With a card under review or graduated.
    pub(crate) listed: HashSet<CardItem>,
}

impl DeckItems {
    /// Those of `kind` among `cards`.
    pub(crate) fn of(cards: &[SrsCard], kind: CardKind) -> Self {
        let mut items = Self::default();
        for c in cards.iter().filter(|c| c.kind() == kind) {
            match c.status {
                CardStatus::Staging => items.staged.insert(c.item),
                CardStatus::Active | CardStatus::Graduated => items.listed.insert(c.item),
                _ => false,
            };
        }
        items
    }
}

/// The text of the search of `kind`'s section, kept from tab to tab and over a
/// trip to the lookup.
pub(crate) fn search_of(kind: CardKind) -> Signal<String> {
    if kind == CardKind::Grammar {
        grammar_search::SEARCH.resolve()
    } else {
        word_search::SEARCH.resolve()
    }
}

/// The text typed in a search box, as a `PreparedQuery` takes it.
pub(crate) fn query_text(search: Signal<String>) -> String {
    search.read().trim().to_lowercase()
}

/// Whether a word of the English `meaning` starts with `text`: "act" does in
/// "call to action", "te" doesn't in "polite". Both in lowercase.
pub(crate) fn starts_a_word(meaning: &str, text: &str) -> bool {
    meaning.match_indices(text).any(|(i, _)| {
        meaning
            .get(..i)
            .and_then(|before| before.chars().next_back())
            .is_none_or(|c| !c.is_alphanumeric())
    })
}

/// Everything a section's search looks in, `None` until it is loaded.
pub(crate) type Loaded<T> = Option<Result<T, String>>;

/// Loads what `search` looks in once there is a text: `all`, kept from then
/// on, and the `deck`, again after each change to the cards. Gives whether
/// there is a text.
pub(crate) fn use_search_data<T, D, LoadAll, LoadDeck>(
    search: Signal<String>,
    mut all: Signal<Loaded<T>>,
    load_all: LoadAll,
    mut deck: Signal<Option<D>>,
    load_deck: LoadDeck,
) -> Memo<bool>
where
    T: 'static,
    D: 'static,
    LoadAll: AsyncFn() -> Result<T, String> + Copy + 'static,
    LoadDeck: AsyncFn() -> Result<D, String> + Copy + 'static,
{
    let searching = use_memo(move || !search.read().trim().is_empty());
    use_resource(move || async move {
        if searching() && !matches!(&*all.peek(), Some(Ok(_))) {
            let loaded = load_all().await;
            all.set(Some(loaded));
        }
    });
    use_resource(move || async move {
        deck_generation();
        if !searching() {
            return;
        }
        match load_deck().await {
            Ok(d) => deck.set(Some(d)),
            Err(e) => warn!("search: reading the deck failed: {e}"),
        }
    });
    searching
}

/// What the search finds outside the tab's own list, for one without a match.
#[component]
pub(crate) fn Elsewhere(
    kind: CardKind,
    filter: String,
    /// Told when an item is added to the deck or taken out of it here.
    on_deck_change: EventHandler<()>,
) -> Element {
    if kind == CardKind::Grammar {
        rsx! { ElsewherePoints { filter, on_deck_change } }
    } else {
        rsx! { ElsewhereWords { filter, on_deck_change } }
    }
}

/// The frame of those results: `children` are the first [`ELSEWHERE_MAX`] rows
/// of `total`, and `coverage` shows them all.
#[component]
pub(crate) fn ElsewhereList(
    title: &'static str,
    total: usize,
    coverage: Route,
    children: Element,
) -> Element {
    rsx! {
        div { class: "section-elsewhere",
            div { class: "section-title", "{title}" }
            div { class: "grammar-list", {children} }
            if total > ELSEWHERE_MAX {
                button {
                    class: "link",
                    onclick: move |_| {
                        navigator().push(coverage.clone());
                    },
                    "Show all {total} in Coverage →"
                }
            }
        }
    }
}

/// The box itself. In the tabs' layout, so that it stays as it is, caret and
/// all, from tab to tab.
#[component]
pub(crate) fn SearchBox(
    /// The section's search, kept over a trip to the lookup.
    search: Signal<String>,
    label: &'static str,
    placeholder: &'static str,
    /// Where typing goes, from a tab with nothing to search.
    leave_to: Option<Route>,
) -> Element {
    // The input's text when it was last made, and a count to make it anew.
    // Clearing does that rather than set a `value`: echoing one back breaks
    // Japanese IME composition on Android (see the lookup search box).
    let mut made = use_signal(|| (0u32, search.peek().clone()));
    rsx! {
        div { class: "toolbar section-search",
            for (generation, seed) in std::iter::once(made.read().clone()) {
                input {
                    key: "{generation}",
                    r#type: "search",
                    placeholder,
                    "aria-label": label,
                    initial_value: "{seed}",
                    oninput: {
                        let leave_to = leave_to.clone();
                        move |e| {
                            let text = e.value();
                            if let Some(to) = leave_to.clone().filter(|_| !text.trim().is_empty()) {
                                navigator().push(to);
                            }
                            search.set(text);
                        }
                    },
                }
            }
            if !search.read().is_empty() {
                button {
                    class: "icon-btn",
                    title: "Clear the search",
                    "aria-label": "Clear the search",
                    onclick: move |_| {
                        search.write().clear();
                        made.with_mut(|(generation, seed)| {
                            *generation += 1;
                            seed.clear();
                        });
                    },
                    Icon { name: IconName::X }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::CardDirection;

    #[test]
    fn a_meaning_is_found_from_the_start_of_a_word() {
        assert!(starts_a_word("let's (call to action)", "act"));
        assert!(starts_a_word("let's (call to action)", "call to"));
        assert!(starts_a_word("-ly, how an action is done", "-ly"));
        assert!(starts_a_word("is, am, are", "am"));
        assert!(!starts_a_word("polite", "te"));
        // Also when an earlier word only holds it.
        assert!(starts_a_word("weather; to eat", "eat"));
    }

    #[test]
    fn a_point_with_one_card_staged_is_on_both_tabs() {
        let card = |item, direction, status| {
            let mut c = SrsCard::new(item, direction, 0.0);
            c.status = status;
            c
        };
        let (old, new, known) = (
            CardItem::Grammar(1),
            CardItem::Grammar(2),
            CardItem::Grammar(3),
        );
        let cards = [
            card(old, CardDirection::Recognition, CardStatus::Active),
            card(old, CardDirection::Production, CardStatus::Staging),
            card(new, CardDirection::Recognition, CardStatus::Staging),
            card(new, CardDirection::Production, CardStatus::Staging),
            card(known, CardDirection::Recognition, CardStatus::Known),
            card(CardItem::Word(4), CardDirection::Recall, CardStatus::Active),
        ];
        let deck = DeckItems::of(&cards, CardKind::Grammar);
        assert_eq!(deck.staged, HashSet::from([old, new]));
        assert_eq!(deck.listed, HashSet::from([old]));
    }
}
