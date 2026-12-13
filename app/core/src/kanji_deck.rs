//! The kanji deck: one card per kanji appearing in a word under review, plus
//! the kanji added by hand.
//!
//! Every time a kanji screen loads, [`ensure_kanji_cards`] stages a card for
//! any kanji the active/graduated words use that doesn't have one yet.
//! Reconciling on load (rather than hooking every word mutation) picks up
//! promotions made on other devices and imports too. Staged kanji wait in
//! Kanji → New until accepted; a rejected one is marked known so it isn't
//! staged again. Kanji cards outlive the words that introduced them, so
//! removing a word never throws away kanji progress.
//!
//! Like [`crate::idb::ensure_grammar_production_cards`], these derived writes
//! are stored as if synced, stamped older than any real edit: every device
//! derives them alike, and an accept or reject made elsewhere must win.

use std::collections::{HashMap, HashSet};

use japanese_utils::is_kanji;

use crate::idb::{Deck, put_cards_synced};
use crate::platform::Platform;
use crate::srs::now_ms;
use crate::studied::{StudiedWord, studied_words};
use crate::types::{CardDirection, CardStatus, MAX_PRIORITY, SrsCard};

/// A staged kanji's priority from the studied words using it: kanji shared by
/// more of them come first.
fn priority_of(k: char, by_kanji: &HashMap<char, Vec<StudiedWord>>) -> u32 {
    by_kanji
        .get(&k)
        .map_or(0, |w| u32::try_from(w.len()).unwrap_or(u32::MAX))
        .min(MAX_PRIORITY)
}

/// Staged cards for the kanji in `words` that have none yet, deduplicated, in
/// `words` order, with [`priority_of`]. Staggered by a millisecond each to keep
/// that order once accepted. Stamped with the first word's `added_ms`, which
/// any edit to the kanji on another device postdates.
pub fn missing_kanji_cards(
    words: &[StudiedWord],
    by_kanji: &HashMap<char, Vec<StudiedWord>>,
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
            if let Some(k) = card.kanji_char() {
                card.priority = priority_of(k, by_kanji);
                if let Some(first) = by_kanji.get(&k).and_then(|w| w.first()) {
                    card.updated_ms = first.added_ms;
                }
            }
            card
        })
        .collect()
}

/// Staged kanji cards whose priority is below [`priority_of`], raised to it:
/// a kanji climbs as more of the studied words use it. `updated_ms` is kept.
pub fn raised_kanji_priorities(
    cards: &[SrsCard],
    by_kanji: &HashMap<char, Vec<StudiedWord>>,
) -> Vec<SrsCard> {
    cards
        .iter()
        .filter(|c| matches!(c.status, CardStatus::Staging))
        .filter_map(|c| {
            let p = priority_of(c.kanji_char()?, by_kanji);
            (p > c.priority).then(|| SrsCard {
                priority: p,
                ..c.clone()
            })
        })
        .collect()
}

/// How long, in days, a kanji's meaning must hold (FSRS stability) before
/// its writing card comes: recall the kanji before drawing it.
pub const WRITING_AFTER_DAYS: f64 = 7.0;

/// Writing cards for the kanji whose meaning card has held for
/// [`WRITING_AFTER_DAYS`] and that have none yet: active and new, so they
/// come after any due review. Stamped with the meaning card's `added_ms`
/// like the staged cards, so a device that made it first wins.
pub fn missing_writing_cards(cards: &[SrsCard], now: f64) -> Vec<SrsCard> {
    let have: HashSet<&str> = cards.iter().map(|c| c.id.as_str()).collect();
    cards
        .iter()
        .filter(|c| c.is_kanji() && c.direction == CardDirection::Meaning)
        .filter(|c| matches!(c.status, CardStatus::Active | CardStatus::Graduated))
        .filter(|c| c.stability >= WRITING_AFTER_DAYS)
        .map(|m| SrsCard {
            status: CardStatus::Active,
            priority: m.priority,
            updated_ms: m.added_ms,
            ..SrsCard::new(m.item, CardDirection::Writing, now)
        })
        .filter(|c| !have.contains(c.id.as_str()))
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

/// Stages the missing kanji cards for the words under review in `deck`,
/// raises staged kanji priorities, adds the [`missing_writing_cards`] when
/// this device has writing on, and writes them all to it as synced (see the
/// module doc). Returns [`words_by_kanji`] for those words.
pub async fn ensure_kanji_cards(
    platform: &Platform,
    deck: &mut Deck,
) -> Result<HashMap<char, Vec<StudiedWord>>, String> {
    let words = studied_words(platform, deck.cards()).await?;
    let by_kanji = words_by_kanji(&words);
    let existing_ids: HashSet<&str> = deck.cards().iter().map(|c| c.id.as_str()).collect();
    let mut changed = missing_kanji_cards(&words, &by_kanji, &existing_ids, now_ms());
    changed.extend(raised_kanji_priorities(deck.cards(), &by_kanji));
    if crate::settings::kanji_writing() {
        changed.extend(missing_writing_cards(deck.cards(), now_ms()));
    }
    if !changed.is_empty() {
        put_cards_synced(&changed).await?;
        deck.absorb(changed);
    }
    Ok(by_kanji)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn missing(words: &[StudiedWord], existing: &HashSet<&str>, now: f64) -> Vec<SrsCard> {
        missing_kanji_cards(words, &words_by_kanji(words), existing, now)
    }

    #[test]
    fn one_staged_card_per_kanji_skipping_kana() {
        let cards = missing(&[word(0.0, "食べる")], &HashSet::new(), 1_000.0);
        assert_eq!(kanji_of(&cards), "食");
        assert_eq!(cards[0].direction, CardDirection::Meaning);
        assert_eq!(cards[0].status, CardStatus::Staging);
        assert_eq!(cards[0].id, "kanji:食:meaning");
    }

    #[test]
    fn new_cards_are_stamped_with_their_first_word() {
        let cards = missing(
            &[word(3.0, "学校"), word(7.0, "大学")],
            &HashSet::new(),
            100.0,
        );
        let stamps: Vec<f64> = cards.iter().map(|c| c.updated_ms).collect();
        assert_eq!(stamps, [3.0, 3.0, 7.0]);
    }

    #[test]
    fn raises_keep_the_stamp() {
        let words = [word(0.0, "学校"), word(1.0, "大学")];
        let card = SrsCard::new_kanji('学', 50.0);
        let raised = raised_kanji_priorities(std::slice::from_ref(&card), &words_by_kanji(&words));
        assert_eq!(raised[0].updated_ms, card.updated_ms);
    }

    #[test]
    fn shared_kanji_get_one_card() {
        let cards = missing(
            &[word(0.0, "学校"), word(1.0, "大学")],
            &HashSet::new(),
            0.0,
        );
        assert_eq!(kanji_of(&cards), "学校大");
    }

    #[test]
    fn priority_counts_the_words_using_the_kanji() {
        let cards = missing(
            &[word(0.0, "学校"), word(1.0, "大学"), word(2.0, "学生")],
            &HashSet::new(),
            0.0,
        );
        let p: Vec<(char, u32)> = cards
            .iter()
            .map(|c| (c.kanji_char().unwrap(), c.priority))
            .collect();
        assert_eq!(p, [('学', 3), ('校', 1), ('大', 1), ('生', 1)]);
    }

    #[test]
    fn priority_is_capped() {
        let words: Vec<StudiedWord> = (0..MAX_PRIORITY + 5)
            .map(|i| StudiedWord {
                sequence: i,
                ..word(f64::from(i), "学")
            })
            .collect();
        let cards = missing(&words, &HashSet::new(), 0.0);
        assert_eq!(cards[0].priority, MAX_PRIORITY);
    }

    #[test]
    fn cards_follow_word_order_and_stay_ordered_by_due() {
        let cards = missing(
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
        let cards = missing(&[word(0.0, "学校")], &existing, 0.0);
        assert_eq!(kanji_of(&cards), "校");
    }

    #[test]
    fn only_staged_kanji_below_their_count_are_raised() {
        let words = [word(0.0, "学校"), word(1.0, "大学")];
        let by_kanji = words_by_kanji(&words);
        let low = SrsCard::new_kanji('学', 0.0);
        let high = SrsCard {
            priority: 5,
            ..SrsCard::new_kanji('校', 0.0)
        };
        let active = SrsCard {
            status: CardStatus::Active,
            ..SrsCard::new_kanji('大', 0.0)
        };
        let raised = raised_kanji_priorities(&[low, high, active], &by_kanji);
        assert_eq!(kanji_of(&raised), "学");
        assert_eq!(raised[0].priority, 2);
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

    fn meaning(k: char, status: CardStatus, stability: f64) -> SrsCard {
        SrsCard {
            status,
            stability,
            ..SrsCard::new_kanji(k, 10.0)
        }
    }

    #[test]
    fn writing_cards_come_once_the_meaning_holds() {
        let cards = [
            meaning('猫', CardStatus::Active, WRITING_AFTER_DAYS),
            meaning('犬', CardStatus::Active, 2.0),
            meaning('鳥', CardStatus::Staging, 30.0),
            meaning('魚', CardStatus::Graduated, 90.0),
        ];
        let made = missing_writing_cards(&cards, 1_000.0);
        assert_eq!(kanji_of(&made), "猫魚");
        assert!(made.iter().all(|c| c.direction == CardDirection::Writing
            && c.status == CardStatus::Active
            && c.updated_ms == 10.0));
    }

    #[test]
    fn a_kanji_gets_one_writing_card() {
        let mut cards = vec![meaning('猫', CardStatus::Active, 30.0)];
        cards.extend(missing_writing_cards(&cards, 0.0));
        assert_eq!(cards[1].id, "kanji:猫:writing");
        assert!(missing_writing_cards(&cards, 0.0).is_empty());
    }
}
