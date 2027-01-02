//! The one search box of the Grammar pages: how its text finds a point, how
//! many it finds on each tab, and what a tab without a match shows.

use std::collections::HashMap;

use dioxus::prelude::*;
use futures_util::future::join_all;

use crate::app::Route;
use crate::dict::{grammar_by_seq, grammar_level};
use crate::grammar::{GrammarEntry, GrammarSummary, Jlpt};
use crate::idb::get_all_cards;
use crate::romaji::PreparedQuery;
use crate::routes::grammar_coverage::Deck;
use crate::routes::lookup::{back_on_lookup, search_on_open};
use crate::routes::lookup_grammar::GrammarEntryCard;
use crate::routes::section_search::{
    DeckItems, ELSEWHERE_MAX, ElsewhereList, Loaded, MatchCounts, query_text, starts_a_word,
    use_search_data,
};
use crate::types::{CardItem, CardKind, CardStatus};

/// What a search found a point by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FoundBy<'a> {
    /// Its name, pattern or reading, also typed in romaji ("desu" finds です).
    Name,
    /// Its English meaning.
    Meaning,
    /// Only this other spelling of it.
    Form(&'a str),
}

impl FoundBy<'_> {
    /// The other spelling to show, when only it was found.
    pub(crate) fn form(self) -> Option<String> {
        match self {
            FoundBy::Form(f) => Some(f.to_owned()),
            FoundBy::Name | FoundBy::Meaning => None,
        }
    }
}

/// The parts of a point a search looks in.
#[derive(Clone, Copy)]
pub(crate) struct Searched<'a> {
    name: &'a str,
    pattern: &'a str,
    /// Empty when the pattern is kana: it is its own reading.
    reading: &'a str,
    forms: &'a [String],
    meaning: &'a str,
}

impl<'a> From<&'a GrammarSummary> for Searched<'a> {
    fn from(p: &'a GrammarSummary) -> Self {
        Self {
            name: p.name(),
            pattern: &p.pattern,
            reading: &p.reading,
            forms: &p.forms,
            meaning: &p.meaning,
        }
    }
}

impl<'a> From<&'a GrammarEntry> for Searched<'a> {
    fn from(p: &'a GrammarEntry) -> Self {
        Self {
            name: p.name(),
            pattern: &p.pattern,
            reading: &p.reading,
            forms: &p.forms,
            meaning: &p.meaning,
        }
    }
}

impl<'a> Searched<'a> {
    /// Whether the meaning holds `text`, English from the start of a word. It
    /// may quote Japanese too, which has no such starts.
    fn means(self, text: &str) -> bool {
        let meaning = self.meaning.to_lowercase();
        if text.is_ascii() {
            starts_a_word(&meaning, text)
        } else {
            meaning.contains(text)
        }
    }

    /// What `q` finds the point by; an empty one finds every point.
    pub(crate) fn find(self, q: &PreparedQuery<'_>) -> Option<FoundBy<'a>> {
        let reading = if self.reading.is_empty() {
            self.pattern
        } else {
            self.reading
        };
        if q.matches(self.pattern, reading) || q.matches(self.name, "") {
            Some(FoundBy::Name)
        } else if self.means(q.text()) {
            Some(FoundBy::Meaning)
        } else {
            q.find_form(self.forms).map(FoundBy::Form)
        }
    }
}

/// Every point, level by level in study order.
async fn all_points() -> Result<Vec<GrammarSummary>, String> {
    let mut all = Vec::new();
    for points in join_all(Jlpt::ALL.map(grammar_level)).await {
        all.extend(points?);
    }
    Ok(all)
}

/// What the Grammar pages' one search box holds, kept from tab to tab and
/// over a trip to the lookup.
pub(crate) static SEARCH: GlobalSignal<String> = Signal::global(String::new);

/// Every point, once Coverage or a search has asked for them. Kept until the
/// app is loaded again, as the dictionary only changes with a new server or app
/// version.
pub(crate) static POINTS: GlobalSignal<Loaded<Vec<GrammarSummary>>> = Signal::global(|| None);

/// Loads [`POINTS`], unless they are already.
pub(crate) async fn load_points() {
    if !matches!(&*POINTS.peek(), Some(Ok(_))) {
        let points = all_points().await;
        *POINTS.write() = Some(points);
    }
}

/// The deck's points, as of the last change to the cards.
struct DeckPoints {
    items: DeckItems,
    /// For the rows' badges.
    status: HashMap<u32, CardStatus>,
}

static DECK: GlobalSignal<Option<DeckPoints>> = Signal::global(|| None);

async fn deck_points() -> Result<DeckPoints, String> {
    let cards = get_all_cards().await?;
    Ok(DeckPoints {
        items: DeckItems::of(&cards, CardKind::Grammar),
        status: Deck::of(&cards).status,
    })
}

/// How many of `points` `q` finds on each tab.
fn count_matches(
    points: &[GrammarSummary],
    deck: &DeckItems,
    q: &PreparedQuery<'_>,
) -> MatchCounts {
    let mut counts = MatchCounts::default();
    for p in points
        .iter()
        .filter(|p| Searched::from(*p).find(q).is_some())
    {
        let item = CardItem::Grammar(p.seq);
        counts.coverage += 1;
        counts.staged += usize::from(deck.staged.contains(&item));
        counts.list += usize::from(deck.listed.contains(&item));
    }
    counts
}

/// The tabs' match counts, for the Grammar pages' layout: `None` while nothing
/// is searched or loaded.
pub(crate) fn use_match_counts() -> Memo<Option<MatchCounts>> {
    let search = SEARCH.resolve();
    let searching = use_search_data(
        search,
        POINTS.resolve(),
        all_points,
        DECK.resolve(),
        deck_points,
    );
    use_memo(move || {
        if !searching() {
            return None;
        }
        let (points, deck) = (POINTS.read(), DECK.read());
        let text = query_text(search);
        Some(count_matches(
            points.as_ref()?.as_ref().ok()?,
            &deck.as_ref()?.items,
            &PreparedQuery::new(&text),
        ))
    })
}

/// The points `q` finds, best first: those it spells whole, then by name,
/// other spelling and meaning, each in study order.
fn ranked<'a>(
    points: &'a [GrammarSummary],
    q: &PreparedQuery<'_>,
) -> Vec<(&'a GrammarSummary, FoundBy<'a>)> {
    let mut found: Vec<_> = points
        .iter()
        .filter_map(|p| Some((p, Searched::from(p).find(q)?)))
        .collect();
    found.sort_by_key(|(p, by)| match by {
        FoundBy::Name if [&p.pattern, &p.reading].into_iter().any(|t| q.spells(t)) => 0,
        FoundBy::Form(f) if q.spells(f) => 1,
        FoundBy::Name => 2,
        FoundBy::Form(_) => 3,
        FoundBy::Meaning => 4,
    });
    found
}

/// What `filter` finds in all grammar, for a page whose own list has no match:
/// the points with their place in the deck, each opening into its full card.
#[component]
pub(crate) fn ElsewherePoints(
    filter: String,
    /// Told when a point is added to the deck or taken out of it here.
    on_deck_change: EventHandler<()>,
) -> Element {
    let points = POINTS.read();
    let points = match &*points {
        None => return rsx! { div { class: "loading", "Loading…" } },
        Some(Err(e)) => {
            return rsx! { div { class: "card error", "Couldn't search all grammar: {e}" } };
        }
        Some(Ok(points)) => points,
    };
    let deck = DECK.read();
    let status = |seq: u32| deck.as_ref()?.status.get(&seq).copied();
    let found = ranked(points, &PreparedQuery::new(&filter));
    let total = found.len();
    if total == 0 {
        return rsx! { div { class: "muted", "No grammar point matches 「{filter}」." } };
    }
    rsx! {
        ElsewhereList { title: "In all grammar", total, coverage: Route::GrammarCoverage {},
            for (p, by) in found.into_iter().take(ELSEWHERE_MAX) {
                ElsewhereRow {
                    key: "{p.seq}",
                    point: p.clone(),
                    also: by.form(),
                    status: status(p.seq),
                    on_deck_change,
                }
            }
        }
    }
}

#[component]
fn ElsewhereRow(
    point: GrammarSummary,
    also: Option<String>,
    status: Option<CardStatus>,
    on_deck_change: EventHandler<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let seq = point.seq;
    rsx! {
        div { class: "grammar-list-item",
            PointRow { point, badge: true, also, status, on_toggle: move |()| open.toggle() }
            if *open.read() {
                PointCard { seq, on_deck_change }
            }
        }
    }
}

/// The full card of the point `seq`, fetched as it opens.
#[component]
fn PointCard(seq: u32, on_deck_change: EventHandler<()>) -> Element {
    let page = use_route::<Route>();
    let on_search = EventHandler::new(move |term: String| {
        search_on_open(term);
        back_on_lookup(page.clone(), "Grammar");
        navigator().push(Route::Lookup {});
    });
    let entry = use_resource(move || async move {
        grammar_by_seq(&[seq])
            .await
            .map(|mut found| found.pop().flatten())
    });
    let entry = entry.read();
    match &*entry {
        None => rsx! { div { class: "loading", "Loading…" } },
        Some(Err(e)) => rsx! { div { class: "card error", "Couldn't load the point: {e}" } },
        Some(Ok(None)) => rsx! {},
        Some(Ok(Some(entry))) => rsx! {
            GrammarEntryCard { entry: entry.clone(), on_search: Some(on_search), on_deck_change: Some(on_deck_change) }
        },
    }
}

/// A point's line in a list of them (Coverage's too).
#[component]
pub(crate) fn PointRow(
    point: GrammarSummary,
    /// Its place in the study order, when the list shows it.
    n: Option<usize>,
    /// Whether to show its level, for a list mixing them.
    badge: bool,
    /// The other spelling a search found it by.
    also: Option<String>,
    status: Option<CardStatus>,
    on_toggle: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            class: "word-row grammar-list-row clickable",
            onclick: move |_| on_toggle.call(()),
            if let Some(n) = n {
                span { class: "n", "{n}" }
            }
            if badge {
                span { class: "freq-badge", "{point.badge()}" }
            }
            span { class: "w", lang: "ja", {point.name()} }
            if !point.reading.is_empty() {
                span { class: "r", lang: "ja", "{point.reading}" }
            }
            if let Some(form) = also {
                span { class: "r", "also " span { lang: "ja", "{form}" } }
            }
            span { class: "g", "{point.meaning}" }
            match status {
                Some(CardStatus::Staging) => rsx! { span { class: "badge staging", "Staged" } },
                Some(CardStatus::Graduated) => rsx! { span { class: "badge active", "Graduated" } },
                Some(CardStatus::Known) => rsx! { span { class: "badge mature", "Known" } },
                Some(_) => rsx! { span { class: "badge active", "In deck" } },
                None => rsx! {},
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::PointId;

    fn found<'a>(p: Searched<'a>, q: &str) -> Option<FoundBy<'a>> {
        p.find(&PreparedQuery::new(q))
    }

    #[test]
    fn a_point_is_found_by_name_meaning_or_form() {
        let forms = ["ばいい".to_owned()];
        let tara = Searched {
            name: "たらいい",
            pattern: "たらいい",
            reading: "",
            forms: &forms,
            meaning: "Should, it would be good if",
        };
        assert_eq!(found(tara, ""), Some(FoundBy::Name));
        assert_eq!(found(tara, "tara"), Some(FoundBy::Name));
        assert_eq!(found(tara, "should"), Some(FoundBy::Meaning));
        assert_eq!(found(tara, "baii"), Some(FoundBy::Form("ばいい")));
        assert_eq!(found(tara, "slowly"), None);
        assert_eq!(found(tara, "ould"), None);
    }

    #[test]
    fn a_title_and_a_kanji_reading_are_searched() {
        let ku = Searched {
            name: "く／に",
            pattern: "く",
            reading: "",
            forms: &[],
            meaning: "-ly",
        };
        assert_eq!(found(ku, "に"), Some(FoundBy::Name));
        let mae = Searched {
            name: "前に",
            pattern: "前に",
            reading: "まえに",
            forms: &[],
            meaning: "before",
        };
        assert_eq!(found(mae, "maeni"), Some(FoundBy::Name));
    }

    #[test]
    fn a_point_spelled_whole_comes_first() {
        let point = |seq: u32, pattern: &str, forms: &[&str], meaning: &str| GrammarSummary {
            id: PointId::parse("desu").unwrap(),
            seq,
            pattern: pattern.to_owned(),
            title: String::new(),
            reading: String::new(),
            forms: forms.iter().map(|&f| f.to_owned()).collect(),
            meaning: meaning.to_owned(),
            rank: seq,
            jlpt: Jlpt::N5,
            variety: None,
        };
        let points = [
            point(1, "だ", &["です"], "is"),
            point(2, "のです", &[], "the fact is"),
            point(3, "です", &[], "is, am, are"),
            point(4, "ます", &[], "polite, like desu"),
            point(5, "まで", &[], "until"),
        ];
        let order = |q: &str| -> Vec<u32> {
            ranked(&points, &PreparedQuery::new(q))
                .iter()
                .map(|(p, _)| p.seq)
                .collect()
        };
        assert_eq!(order("です"), [3, 1, 2]);
        assert_eq!(order("desu"), [3, 1, 2, 4]);

        let items = |seqs: &[u32]| seqs.iter().map(|&s| CardItem::Grammar(s)).collect();
        let deck = DeckItems {
            staged: items(&[1, 3, 5]),
            listed: items(&[3]),
        };
        let counts = count_matches(&points, &deck, &PreparedQuery::new("です"));
        assert_eq!(
            counts,
            MatchCounts {
                staged: 2,
                list: 1,
                coverage: 3
            }
        );
    }
}
