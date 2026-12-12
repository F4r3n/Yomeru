//! The words under review — Active or Graduated word cards — with what the
//! dictionary says about them.

use std::collections::HashMap;

use jmdict_types::WordEntry;

use crate::dict::{preferred_headword, primary_reading, short_gloss};
use crate::platform::Platform;
use crate::types::{CardStatus, SrsCard};

/// A word under review: an Active or Graduated word card, looked up.
#[derive(Debug, Clone, PartialEq)]
pub struct StudiedWord {
    /// The word's JMdict `ent_seq`; tells apart entries spelled alike, like
    /// 上手 じょうず and 上手 うわて.
    pub sequence: u32,
    /// When the word entered the deck.
    pub added_ms: f64,
    /// The written form being studied — the preferred headword, so a word
    /// usually written in kana contributes no kanji.
    pub headword: String,
    /// Kana reading, empty when the headword is already kana.
    pub reading: String,
    /// A reminder of the meaning, as [`short_gloss`] gives it.
    pub gloss: String,
}

impl StudiedWord {
    fn from_entry(entry: &WordEntry, added_ms: f64) -> Self {
        let headword = preferred_headword(entry).to_string();
        let reading = primary_reading(entry);
        Self {
            sequence: entry.sequence,
            added_ms,
            reading: if reading == headword {
                String::new()
            } else {
                reading.to_string()
            },
            headword,
            gloss: short_gloss(entry),
        }
    }
}

/// The Active and Graduated words among `cards`, oldest first.
pub async fn studied_words(
    platform: &Platform,
    cards: &[SrsCard],
) -> Result<Vec<StudiedWord>, String> {
    // One entry per word: its two direction cards share a sequence.
    let mut added: HashMap<u32, f64> = HashMap::new();
    for c in cards
        .iter()
        .filter(|c| matches!(c.status, CardStatus::Active | CardStatus::Graduated))
    {
        let Some(seq) = c.word_seq() else { continue };
        let t = added.entry(seq).or_insert(c.added_ms);
        *t = t.min(c.added_ms);
    }
    let sequences: Vec<u32> = added.keys().copied().collect();
    let entries = if sequences.is_empty() {
        vec![]
    } else {
        platform.dict.lookup_by_sequence(&sequences).await?
    };
    let mut words: Vec<StudiedWord> = sequences
        .iter()
        .zip(entries)
        .filter_map(|(seq, entry)| Some(StudiedWord::from_entry(&entry?, *added.get(seq)?)))
        .collect();
    words.sort_by(|a, b| a.added_ms.total_cmp(&b.added_ms));
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kanji: &[&str], reading: &str, glosses: &[&str]) -> WordEntry {
        use jmdict_types::{Gloss, KanjiElement, ReadingElement, Sense};
        WordEntry {
            classes: 0,
            sequence: 1_000_000,
            kanji_forms: kanji.iter().map(|k| KanjiElement::from_text(*k)).collect(),
            reading_forms: vec![ReadingElement::from_reading(reading)],
            senses: vec![Sense {
                glosses: glosses.iter().map(|g| Gloss::new(*g, None)).collect(),
                ..Default::default()
            }],
        }
    }

    #[test]
    fn studied_word_keeps_reading_and_a_short_gloss() {
        let w = StudiedWord::from_entry(
            &entry(
                &["学校"],
                "がっこう",
                &["school", "academy", "college", "seminary"],
            ),
            7.0,
        );
        assert_eq!(w.headword, "学校");
        assert_eq!(w.reading, "がっこう");
        assert_eq!(w.sequence, 1_000_000);
        assert_eq!(w.gloss, "school; academy");
        assert_eq!(w.added_ms, 7.0);
    }

    #[test]
    fn kana_headword_has_no_separate_reading() {
        let w = StudiedWord::from_entry(&entry(&[], "これ", &["this"]), 0.0);
        assert_eq!(w.headword, "これ");
        assert_eq!(w.reading, "");
    }
}
