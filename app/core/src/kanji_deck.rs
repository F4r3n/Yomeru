//! The kanji deck: one card per kanji appearing in a word under review.
//!
//! Kanji cards are never added by hand. Every time the Kanji review tab loads,
//! [`ensure_kanji_cards`] creates cards for any kanji the active/graduated words
//! use that don't have one yet. Reconciling on load (rather than hooking every
//! word mutation) picks up promotions made on other devices and imports too.
//! Kanji cards outlive the words that introduced them, so removing a word never
//! throws away kanji progress.

use std::collections::{HashMap, HashSet};

use japanese_utils::is_kanji;

use crate::idb::{Deck, put_cards};
use crate::platform::Platform;
use crate::srs::now_ms;
use crate::studied::{StudiedWord, studied_words};
use crate::types::SrsCard;

/// Cards for the kanji in `words` that have none yet, deduplicated, in `words`
/// order. Due now, staggered by a millisecond each to keep that order.
pub fn missing_kanji_cards(
    words: &[StudiedWord],
    existing_ids: &HashSet<&str>,
    now: f64,
) -> Vec<SrsCard> {
    let mut seen = HashSet::new();
    words
        .iter()
        .flat_map(|w| w.headword.chars())
        .filter(|&c| is_kanji(c) && seen.insert(c))
        .map(|c| SrsCard::new_kanji(c, now))
        .filter(|card| !existing_ids.contains(card.id.as_str()))
        .enumerate()
        .map(|(i, mut card)| {
            card.due_ms = now + i as f64;
            card
        })
        .collect()
}

/// Each kanji mapped to the studied words containing it, in `words` order and
/// without repeats — the "Your words" list on the back of a kanji card.
pub fn words_by_kanji(words: &[StudiedWord]) -> HashMap<char, Vec<StudiedWord>> {
    let mut map: HashMap<char, Vec<StudiedWord>> = HashMap::new();
    for w in words {
        for c in w.headword.chars().filter(|&c| is_kanji(c)) {
            let list = map.entry(c).or_default();
            // A kanji used twice in `w` finds `w` already last.
            if list.last() != Some(w) {
                list.push(w.clone());
            }
        }
    }
    map
}

/// Creates the missing kanji cards for the words under review in `deck` and
/// adds them to it. Returns [`words_by_kanji`] for those words. Schedules a
/// sync when anything was added.
pub async fn ensure_kanji_cards(
    platform: &Platform,
    deck: &mut Deck,
) -> Result<HashMap<char, Vec<StudiedWord>>, String> {
    let existing_ids: HashSet<&str> = deck.cards().iter().map(|c| c.id.as_str()).collect();
    let words = studied_words(platform, deck.cards()).await?;
    let missing = missing_kanji_cards(&words, &existing_ids, now_ms());
    if !missing.is_empty() {
        put_cards(&missing).await?;
        platform.settings.schedule_sync();
        deck.extend(missing);
    }
    Ok(words_by_kanji(&words))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CardDirection, CardStatus};

    fn word(added_ms: f64, headword: &str) -> StudiedWord {
        StudiedWord {
            sequence: 0,
            added_ms,
            headword: headword.into(),
            reading: String::new(),
            gloss: String::new(),
        }
    }

    fn kanji_of(cards: &[SrsCard]) -> String {
        cards.iter().filter_map(SrsCard::kanji_char).collect()
    }

    #[test]
    fn one_active_card_per_kanji_skipping_kana() {
        let cards = missing_kanji_cards(&[word(0.0, "食べる")], &HashSet::new(), 1_000.0);
        assert_eq!(kanji_of(&cards), "食");
        assert_eq!(cards[0].direction, CardDirection::Meaning);
        assert_eq!(cards[0].status, CardStatus::Active);
        assert_eq!(cards[0].id, "kanji:食:meaning");
    }

    #[test]
    fn shared_kanji_get_one_card() {
        let cards = missing_kanji_cards(
            &[word(0.0, "学校"), word(1.0, "大学")],
            &HashSet::new(),
            0.0,
        );
        assert_eq!(kanji_of(&cards), "学校大");
    }

    #[test]
    fn cards_follow_word_order_and_stay_ordered_by_due() {
        let cards = missing_kanji_cards(
            &[word(1.0, "猫"), word(5.0, "電車")],
            &HashSet::new(),
            100.0,
        );
        assert_eq!(kanji_of(&cards), "猫電車");
        assert!(cards.windows(2).all(|w| w[0].due_ms < w[1].due_ms));
    }

    #[test]
    fn existing_cards_are_left_alone() {
        let card = SrsCard::new_kanji('学', 0.0);
        let existing: HashSet<&str> = [card.id.as_str()].into();
        let cards = missing_kanji_cards(&[word(0.0, "学校")], &existing, 0.0);
        assert_eq!(kanji_of(&cards), "校");
    }

    #[test]
    fn words_by_kanji_lists_each_word_once() {
        let map = words_by_kanji(&[
            word(0.0, "学校"),
            word(1.0, "学生"),
            word(2.0, "人々"),
            word(3.0, "九十九"),
        ]);
        let headwords =
            |k: char| -> Vec<&str> { map[&k].iter().map(|w| w.headword.as_str()).collect() };
        assert_eq!(headwords('学'), ["学校", "学生"]);
        assert_eq!(headwords('人'), ["人々"]);
        assert_eq!(headwords('九'), ["九十九"]);
        assert!(!map.contains_key(&'々'));
    }
}
