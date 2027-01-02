//! The one search box of the Words pages: how its text finds a word, how many
//! it finds on each tab, and what a tab without a match shows.

use std::borrow::Cow;
use std::collections::HashSet;

use dioxus::prelude::*;

use crate::app::Route;
use crate::components::{DeckButton, EntryCard};
use crate::dict::{WordLabel, lookup_by_sequence, word_labels};
use crate::idb::get_all_cards;
use crate::romaji::{PreparedQuery, is_romaji, romaji_to_hiragana};
use crate::routes::lookup::{back_on_lookup, search_on_open};
use crate::routes::section_search::{
    DeckItems, ELSEWHERE_MAX, ElsewhereList, Loaded, MatchCounts, query_text, use_search_data,
};
use crate::routes::word_coverage::{Deck, Row, WordRow, all_banded_words};
use crate::types::{CardItem, CardKind};

/// How well a search finds a word, best first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum WordMatch {
    /// It is the word or its reading, also typed in romaji.
    Spelled,
    /// It is one of the word's meanings: "eat" for "to eat".
    Meaning,
    /// The word or its reading starts with it.
    Start,
    /// The word or its reading holds it.
    Inside,
    /// A word of its meanings starts with it: "eat" for "eating out", not
    /// for "weather".
    InMeaning,
}

impl WordMatch {
    /// What `q` finds the word by; an empty one finds every word. An empty
    /// `reading` is for a word in kana, its own reading.
    fn find(headword: &str, reading: &str, gloss: &str, q: &PreparedQuery<'_>) -> Option<Self> {
        if q.is_empty() {
            return Some(Self::Start);
        }
        let reading = if reading.is_empty() {
            headword
        } else {
            reading
        };
        let meaning = Self::in_gloss(gloss, q.text());
        if q.spells(headword) || q.spells(reading) {
            Some(Self::Spelled)
        } else if meaning == Some(Self::Meaning) {
            meaning
        } else if q.starts(headword) || q.starts(reading) {
            Some(Self::Start)
        } else if q.matches(headword, reading) {
            Some(Self::Inside)
        } else {
            meaning
        }
    }

    pub(crate) fn of(w: &WordLabel, q: &PreparedQuery<'_>) -> Option<Self> {
        Self::find(&w.headword, &w.reading, &w.gloss, q)
    }

    fn in_gloss(gloss: &str, text: &str) -> Option<Self> {
        // Glosses are English: Japanese text isn't worth looking for.
        if !text.is_ascii() {
            return None;
        }
        let gloss = if gloss.chars().any(char::is_uppercase) {
            Cow::Owned(gloss.to_lowercase())
        } else {
            Cow::Borrowed(gloss)
        };
        let whole = gloss.split(';').any(|g| {
            let g = g.split(" (").next().unwrap_or(g).trim();
            g == text || g.strip_prefix("to ") == Some(text)
        });
        if whole {
            return Some(Self::Meaning);
        }
        gloss
            .match_indices(text)
            .any(|(i, _)| {
                gloss
                    .get(..i)
                    .and_then(|before| before.chars().next_back())
                    .is_none_or(|c| !c.is_alphanumeric())
            })
            .then_some(Self::InMeaning)
    }

    /// Whether only the meaning was found, which a row then has to show.
    pub(crate) fn by_meaning(self) -> bool {
        matches!(self, Self::Meaning | Self::InMeaning)
    }
}

/// A word of the JLPT lists.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct RankedWord {
    /// Its place among them by everyday use, from 1.
    pub(crate) rank: usize,
    pub(crate) label: WordLabel,
}

/// The words `q` finds, best match first, then most used first.
pub(crate) fn ranked<'a>(words: &'a [RankedWord], q: &PreparedQuery<'_>) -> Vec<&'a RankedWord> {
    let mut found: Vec<_> = words
        .iter()
        .filter_map(|w| Some((WordMatch::of(&w.label, q)?, w)))
        .collect();
    found.sort_by_key(|&(m, _)| m);
    found.into_iter().map(|(_, w)| w).collect()
}

/// The deck's words, as of the last change to the cards. They needn't be on
/// the JLPT lists.
struct DeckWords {
    places: Deck,
    /// What Staged shows.
    staged: Vec<WordLabel>,
    /// What List shows.
    listed: Vec<WordLabel>,
}

async fn deck_words() -> Result<DeckWords, String> {
    let cards = get_all_cards().await?;
    let DeckItems { staged, listed } = DeckItems::of(&cards, CardKind::Word);
    let seq = |item: &CardItem| match *item {
        CardItem::Word(seq) => Some(seq),
        _ => None,
    };
    let seqs: Vec<u32> = staged.union(&listed).filter_map(seq).collect();
    let labels = word_labels(&seqs).await?;
    let labels_of = |items: HashSet<CardItem>| {
        items
            .iter()
            .filter_map(|i| labels.get(&seq(i)?).cloned())
            .collect()
    };
    Ok(DeckWords {
        staged: labels_of(staged),
        listed: labels_of(listed),
        places: Deck::of(cards),
    })
}

/// What the search box holds, kept from tab to tab and over a trip to the
/// lookup.
pub(crate) static SEARCH: GlobalSignal<String> = Signal::global(String::new);

/// The words of the JLPT lists, most used first, once a search has asked for
/// them.
pub(crate) static WORDS: GlobalSignal<Loaded<Vec<RankedWord>>> = Signal::global(|| None);

static DECK: GlobalSignal<Option<DeckWords>> = Signal::global(|| None);

async fn all_words() -> Result<Vec<RankedWord>, String> {
    let seqs = all_banded_words();
    let mut labels = word_labels(&seqs).await?;
    Ok(seqs
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            Some(RankedWord {
                rank: i + 1,
                label: labels.remove(s)?,
            })
        })
        .collect())
}

/// The tabs' match counts, for the Words pages' layout: `None` while nothing is
/// searched or loaded.
pub(crate) fn use_match_counts() -> Memo<Option<MatchCounts>> {
    let search = SEARCH.resolve();
    let searching = use_search_data(
        search,
        WORDS.resolve(),
        all_words,
        DECK.resolve(),
        deck_words,
    );
    use_memo(move || {
        if !searching() {
            return None;
        }
        let (words, deck) = (WORDS.read(), DECK.read());
        let (words, deck) = (words.as_ref()?.as_ref().ok()?, deck.as_ref()?);
        let text = query_text(search);
        let query = PreparedQuery::new(&text);
        let found = |w: &&WordLabel| WordMatch::of(w, &query).is_some();
        Some(MatchCounts {
            staged: deck.staged.iter().filter(found).count(),
            list: deck.listed.iter().filter(found).count(),
            coverage: words.iter().map(|w| &w.label).filter(found).count(),
        })
    })
}

/// What `filter` finds in the JLPT lists, for a tab whose own list has no
/// match: the words with their place in the deck, each opening into its card.
#[component]
pub(crate) fn ElsewhereWords(
    filter: String,
    /// Told when a word is added to the deck or taken out of it here.
    on_deck_change: EventHandler<()>,
) -> Element {
    let words = WORDS.read();
    let words = match &*words {
        None => return rsx! { div { class: "loading", "Loading…" } },
        Some(Err(e)) => {
            return rsx! { div { class: "card error", "Couldn't search the JLPT words: {e}" } };
        }
        Some(Ok(words)) => words,
    };
    let deck = DECK.read();
    let found = ranked(words, &PreparedQuery::new(&filter));
    let total = found.len();
    if total == 0 {
        return rsx! { NoWords { filter } };
    }
    let place = |seq: u32| deck.as_ref().map_or(Row::New, |d| d.places.row(seq));
    rsx! {
        ElsewhereList { title: "In JLPT words", total, coverage: Route::WordCoverage {},
            for w in found.into_iter().take(ELSEWHERE_MAX) {
                ElsewhereWord {
                    key: "{w.label.sequence}",
                    word: w.label.clone(),
                    place: place(w.label.sequence),
                    on_deck_change,
                }
            }
        }
    }
}

#[component]
fn ElsewhereWord(word: WordLabel, place: Row, on_deck_change: EventHandler<()>) -> Element {
    let mut open = use_signal(|| false);
    let seq = word.sequence;
    rsx! {
        div { class: "grammar-list-item",
            WordRow { word, level: true, place, on_toggle: move |()| open.toggle() }
            if *open.read() {
                OpenWord { seq, on_deck_change }
            }
        }
    }
}

/// The full card of the word `seq`, fetched as it opens.
#[component]
fn OpenWord(seq: u32, on_deck_change: EventHandler<()>) -> Element {
    let entry = use_resource(move || async move {
        lookup_by_sequence(&[seq])
            .await
            .map(|mut found| found.pop().flatten())
    });
    let entry = entry.read();
    match &*entry {
        None => rsx! { div { class: "loading", "Loading…" } },
        Some(Err(e)) => rsx! { div { class: "card error", "Couldn't load the word: {e}" } },
        Some(Ok(None)) => rsx! {},
        Some(Ok(Some(entry))) => rsx! {
            EntryCard { entry: entry.clone(), on_add: None, on_reset: None, on_select: None }
            DeckButton { item: CardItem::Word(seq), noun: "word", on_change: on_deck_change }
        },
    }
}

/// The text to look `filter` up by in the dictionary, which takes Japanese or
/// romaji: none for what can only be English ("weather").
fn lookup_text(filter: &str) -> Option<&str> {
    let japanese = if is_romaji(filter) {
        Cow::Owned(romaji_to_hiragana(filter))
    } else {
        Cow::Borrowed(filter)
    };
    (!japanese.chars().any(|c| c.is_ascii_alphabetic())).then_some(filter)
}

/// That no JLPT word matches `filter`, with the way to the whole dictionary.
#[component]
pub(crate) fn NoWords(filter: String) -> Element {
    let page = use_route::<Route>();
    let lookup = lookup_text(&filter).map(str::to_owned);
    rsx! {
        div { class: "section-elsewhere",
            div { class: "muted", "No JLPT word matches 「{filter}」." }
            if let Some(text) = lookup {
                button {
                    class: "link",
                    onclick: move |_| {
                        search_on_open(text.clone());
                        back_on_lookup(page.clone(), "Words");
                        navigator().push(Route::Lookup {});
                    },
                    "Look up 「{filter}」 in the dictionary →"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(rank: usize, headword: &str, reading: &str, gloss: &str) -> RankedWord {
        RankedWord {
            rank,
            label: WordLabel {
                sequence: rank as u32,
                headword: headword.to_owned(),
                reading: reading.to_owned(),
                gloss: gloss.to_owned(),
                priority: 0,
            },
        }
    }

    #[test]
    fn the_best_match_comes_first() {
        let words = [
            word(1, "天気", "てんき", "weather; the elements"),
            word(2, "外食", "がいしょく", "eating out; dining out"),
            word(3, "食べる", "たべる", "to eat; to live on (e.g. a salary)"),
            word(4, "手", "て", "hand; arm"),
            word(5, "相手", "あいて", "companion; partner"),
            word(6, "英語", "えいご", "English (language)"),
        ];
        let order = |q: &str| -> Vec<usize> {
            ranked(&words, &PreparedQuery::new(q))
                .iter()
                .map(|w| w.rank)
                .collect()
        };
        assert_eq!(order("eat"), [3, 2]);
        assert_eq!(order("to eat"), [3]);
        assert_eq!(order("te"), [4, 1, 5]);
        assert_eq!(order("手"), [4, 5]);
        assert_eq!(order("english"), [6]);
        assert_eq!(order("taberu"), [3]);
        assert_eq!(order("").len(), words.len());
    }

    #[test]
    fn only_japanese_or_romaji_goes_to_the_dictionary() {
        assert_eq!(lookup_text("食べ歩き"), Some("食べ歩き"));
        assert_eq!(lookup_text("tabearuki"), Some("tabearuki"));
        assert_eq!(lookup_text("weather"), None);
        assert_eq!(lookup_text("to eat"), None);
    }
}
