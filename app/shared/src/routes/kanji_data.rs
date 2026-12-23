//! The kanji deck as the three Kanji tabs read it, loaded once per page.

use std::collections::HashMap;

use dioxus::prelude::*;
use kanjidic_types::KanjiEntry;

use crate::idb::Deck;
use crate::kanji_deck::ensure_kanji_cards;
use crate::studied::StudiedWord;
use crate::sync::{deck_changed, use_reload_on_sync};
use crate::types::{CardDirection, CardStatus, SrsCard};

use super::new_kanji::sort_staged;
use super::review_kanji::kanji_entries;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct KanjiDeck {
    /// Active and graduated kanji, oldest first.
    pub cards: Signal<Vec<SrsCard>>,
    /// Staged kanji, in [`sort_staged`] order.
    pub staged: Signal<Vec<SrsCard>>,
    pub entries: Signal<HashMap<char, KanjiEntry>>,
    /// Each kanji's studied words.
    pub used_in: Signal<HashMap<char, Vec<StudiedWord>>>,
    pub loading: Signal<bool>,
    pub error: Signal<Option<String>>,
    pub reload: Callback<()>,
}

/// The kanji meaning cards of `deck` whose status passes `keep`: one per
/// kanji, its writing card left to the review.
fn kanji_where(deck: &Deck, keep: impl Fn(CardStatus) -> bool) -> Vec<SrsCard> {
    deck.cards()
        .iter()
        .filter(|c| c.is_kanji() && c.direction == CardDirection::Meaning && keep(c.status))
        .cloned()
        .collect()
}

/// Loads the deck on mount and after each sync, staging the kanji of words
/// accepted since (the same reconciliation the Kanji review runs).
pub(crate) fn use_kanji_deck() -> KanjiDeck {
    let mut cards = use_signal(Vec::new);
    let mut staged = use_signal(Vec::new);
    let mut entries = use_signal(HashMap::new);
    let mut used_in = use_signal(HashMap::new);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(|| None);

    let reload = use_callback(move |()| {
        spawn(async move {
            let mut deck = match Deck::load().await {
                Ok(deck) => deck,
                Err(e) => {
                    warn!("kanji: reading the deck failed: {e}");
                    error.set(Some(e));
                    loading.set(false);
                    return;
                }
            };
            match ensure_kanji_cards(&mut deck).await {
                Ok(map) => {
                    used_in.set(map);
                    // It may have staged kanji, without a sync.
                    deck_changed();
                }
                Err(e) => {
                    warn!("kanji: ensure_kanji_cards failed: {e}");
                    error.set(Some(e));
                }
            }
            let mut active = kanji_where(&deck, |s| {
                matches!(s, CardStatus::Active | CardStatus::Graduated)
            });
            active.sort_by(|a, b| a.added_ms.total_cmp(&b.added_ms));
            let mut waiting = kanji_where(&deck, |s| matches!(s, CardStatus::Staging));
            sort_staged(&mut waiting);
            entries.set(
                kanji_entries(
                    active
                        .iter()
                        .chain(&waiting)
                        .filter_map(SrsCard::kanji_char),
                )
                .await,
            );
            cards.set(active);
            staged.set(waiting);
            loading.set(false);
        });
    });
    use_reload_on_sync(move || reload.call(()));

    KanjiDeck {
        cards,
        staged,
        entries,
        used_in,
        loading,
        error,
        reload,
    }
}

/// The deck's load error, if any.
#[component]
pub(crate) fn KanjiDeckError(deck: KanjiDeck) -> Element {
    match deck.error.read().as_ref() {
        Some(e) => rsx! { div { class: "muted", "Couldn't load the kanji deck: {e}" } },
        None => rsx! {},
    }
}
