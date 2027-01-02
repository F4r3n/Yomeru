//! How the Staged and List pages name their items, words or grammar points,
//! and how a search finds them.

use std::collections::HashMap;

use crate::dict::{WordLabel, grammar_by_seq, word_labels};
use crate::grammar::GrammarEntry;
use crate::romaji::PreparedQuery;
use crate::routes::grammar_search::{FoundBy, Searched};
use crate::routes::word_search::WordMatch;
use crate::types::CardItem;

/// A word's label, or the point itself.
pub(crate) enum ItemLabel {
    Word(WordLabel),
    Point(Box<GrammarEntry>),
}

/// What a row shows of a match its name doesn't explain.
#[derive(Default, PartialEq, Debug)]
pub(crate) struct Explained {
    /// The point's other spelling that was found.
    pub(crate) also: Option<String>,
    /// The meaning, when only it was found.
    pub(crate) meaning: Option<String>,
}

impl ItemLabel {
    /// The word's headword, or what the point is called.
    pub(crate) fn head(&self) -> &str {
        match self {
            Self::Word(w) => &w.headword,
            Self::Point(p) => p.name(),
        }
    }

    /// The kana reading, unless the head is already that.
    pub(crate) fn reading(&self) -> Option<&str> {
        let reading = match self {
            Self::Word(w) => &w.reading,
            Self::Point(p) => &p.reading,
        };
        (!reading.is_empty() && reading != self.head()).then_some(reading)
    }

    /// How common the word is, or the point's level.
    pub(crate) fn badge(&self) -> Option<&'static str> {
        match self {
            Self::Word(w) => w.frequency_label(),
            Self::Point(p) => Some(p.badge()),
        }
    }

    /// Whether `query` finds the item, and what its row then has to show.
    pub(crate) fn find(&self, query: &PreparedQuery<'_>) -> Option<Explained> {
        Some(match self {
            Self::Word(w) => Explained {
                also: None,
                meaning: WordMatch::of(w, query)?
                    .by_meaning()
                    .then(|| w.gloss.clone()),
            },
            Self::Point(p) => match Searched::from(&**p).find(query)? {
                FoundBy::Name => Explained::default(),
                FoundBy::Meaning => Explained {
                    also: None,
                    meaning: Some(p.meaning.clone()),
                },
                FoundBy::Form(f) => Explained {
                    also: Some(f.to_owned()),
                    meaning: None,
                },
            },
        })
    }
}

/// The labels of `items`, words and grammar points; one the dictionary lacks
/// is left out.
pub(crate) async fn item_labels(
    items: impl Iterator<Item = CardItem>,
) -> Result<HashMap<CardItem, ItemLabel>, String> {
    let (mut words, mut points) = (Vec::new(), Vec::new());
    for item in items {
        match item {
            CardItem::Word(seq) => words.push(seq),
            CardItem::Grammar(seq) => points.push(seq),
            CardItem::Kanji(_) => {}
        }
    }
    let words = word_labels(&words).await?;
    let points = grammar_by_seq(&points).await?;
    Ok(words
        .into_iter()
        .map(|(seq, w)| (CardItem::Word(seq), ItemLabel::Word(w)))
        .chain(
            points
                .into_iter()
                .flatten()
                .map(|p| (CardItem::Grammar(p.seq), ItemLabel::Point(Box::new(p)))),
        )
        .collect())
}
