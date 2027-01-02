//! The one search box of the Grammar pages: how its text finds a point, how
//! many it finds on each tab, and what a tab without a match shows.

use std::collections::HashMap;

use dioxus::prelude::*;
use futures_util::future::join_all;

use crate::app::Route;
use crate::dict::{grammar_by_seq, grammar_level};
use crate::grammar::{GrammarEntry, GrammarSummary, Jlpt};
use crate::icons::{Icon, IconName};
use crate::romaji::PreparedQuery;
use crate::routes::grammar_coverage::deck_states;
use crate::routes::lookup::{back_on_lookup, search_on_open};
use crate::routes::lookup_grammar::GrammarEntryCard;
use crate::sync::deck_generation;
use crate::types::CardStatus;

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
    /// What `q` finds the point by; an empty one finds every point.
    pub(crate) fn find(self, q: &PreparedQuery<'_>) -> Option<FoundBy<'a>> {
        let reading = if self.reading.is_empty() {
            self.pattern
        } else {
            self.reading
        };
        if q.matches(self.pattern, reading) || q.matches(self.name, "") {
            Some(FoundBy::Name)
        } else if q.matches(&self.meaning.to_lowercase(), "") {
            Some(FoundBy::Meaning)
        } else {
            q.find_form(self.forms).map(FoundBy::Form)
        }
    }
}

/// Every point, level by level in study order.
pub(crate) async fn all_points() -> Result<Vec<GrammarSummary>, String> {
    let mut all = Vec::new();
    for points in join_all(Jlpt::ALL.map(grammar_level)).await {
        all.extend(points?);
    }
    Ok(all)
}

/// What the Grammar pages' one search box holds, kept from tab to tab and
/// over a trip to the lookup.
pub(crate) static SEARCH: GlobalSignal<String> = Signal::global(String::new);

/// Every point, once a search has asked for them.
static POINTS: GlobalSignal<Option<Result<Vec<GrammarSummary>, String>>> = Signal::global(|| None);

/// The deck's points by `seq`, as of the last change to the cards.
static STATUS: GlobalSignal<HashMap<u32, CardStatus>> = Signal::global(HashMap::new);

/// How many points the search finds, for the tabs' labels.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct MatchCounts {
    pub(crate) staged: usize,
    /// Under review or graduated, as List shows them.
    pub(crate) list: usize,
    pub(crate) all: usize,
}

impl MatchCounts {
    fn of(
        points: &[GrammarSummary],
        status: &HashMap<u32, CardStatus>,
        q: &PreparedQuery<'_>,
    ) -> Self {
        let mut counts = Self::default();
        for p in points
            .iter()
            .filter(|p| Searched::from(*p).find(q).is_some())
        {
            counts.all += 1;
            match status.get(&p.seq) {
                Some(CardStatus::Staging) => counts.staged += 1,
                Some(CardStatus::Active | CardStatus::Graduated) => counts.list += 1,
                _ => {}
            }
        }
        counts
    }
}

/// Loads what a search needs and keeps it current, for the Grammar pages'
/// layout. The counts are `None` while nothing is searched or loaded.
pub(crate) fn use_match_counts() -> Memo<Option<MatchCounts>> {
    let searching = use_memo(|| !SEARCH.read().trim().is_empty());
    use_resource(move || async move {
        if searching() && !matches!(&*POINTS.peek(), Some(Ok(_))) {
            let points = all_points().await;
            *POINTS.write() = Some(points);
        }
    });
    use_resource(move || async move {
        deck_generation();
        if !searching() {
            return;
        }
        match deck_states().await {
            Ok(d) => *STATUS.write() = d.status,
            Err(e) => warn!("grammar search: reading the deck failed: {e}"),
        }
    });
    use_memo(move || {
        if !searching() {
            return None;
        }
        let points = POINTS.read();
        let points = points.as_ref()?.as_ref().ok()?;
        let filter = SEARCH.read().trim().to_lowercase();
        Some(MatchCounts::of(
            points,
            &STATUS.read(),
            &PreparedQuery::new(&filter),
        ))
    })
}

/// The search box above the Grammar tabs, for all of them. In their layout,
/// so that it stays as it is, caret and all, from tab to tab.
#[component]
pub(crate) fn GrammarSearchBox() -> Element {
    let on_train = use_route::<Route>() == Route::GrammarTrain {};
    // The input's text when it was last made, and a count to make it anew.
    // Clearing does that rather than set a `value`: echoing one back breaks
    // Japanese IME composition on Android (see the lookup search box).
    let mut made = use_signal(|| (0u32, SEARCH.peek().clone()));
    rsx! {
        div { class: "toolbar grammar-search",
            for (generation, seed) in std::iter::once(made.read().clone()) {
                input {
                    key: "{generation}",
                    r#type: "search",
                    placeholder: "Search grammar by pattern, romaji or meaning…",
                    "aria-label": "Search grammar",
                    initial_value: "{seed}",
                    oninput: move |e| {
                        let text = e.value();
                        // Train has no list to search.
                        if on_train && !text.trim().is_empty() {
                            navigator().push(Route::GrammarCoverage {});
                        }
                        *SEARCH.write() = text;
                    },
                }
            }
            if !SEARCH.read().is_empty() {
                button {
                    class: "icon-btn",
                    title: "Clear the search",
                    "aria-label": "Clear the search",
                    onclick: move |_| {
                        SEARCH.write().clear();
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

/// Points shown on a page that has no match of its own; Coverage lists the rest.
const ELSEWHERE_MAX: usize = 10;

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
pub(crate) fn ElsewhereResults(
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
    let status = STATUS.read();
    let found = ranked(points, &PreparedQuery::new(&filter));
    let total = found.len();
    if total == 0 {
        return rsx! { div { class: "muted", "No grammar point matches 「{filter}」." } };
    }
    rsx! {
        div { class: "grammar-elsewhere",
            div { class: "section-title", "In all grammar" }
            div { class: "grammar-list",
                for (p, by) in found.into_iter().take(ELSEWHERE_MAX) {
                    ElsewhereRow {
                        key: "{p.seq}",
                        point: p.clone(),
                        also: by.form(),
                        status: status.get(&p.seq).copied(),
                        on_deck_change,
                    }
                }
            }
            if total > ELSEWHERE_MAX {
                button {
                    class: "link",
                    onclick: move |_| {
                        navigator().push(Route::GrammarCoverage {});
                    },
                    "Show all {total} in Coverage →"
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

        let status = HashMap::from([
            (1, CardStatus::Staging),
            (2, CardStatus::Known),
            (3, CardStatus::Active),
            (5, CardStatus::Staging),
        ]);
        let counts = MatchCounts::of(&points, &status, &PreparedQuery::new("です"));
        assert_eq!(
            counts,
            MatchCounts {
                staged: 1,
                list: 1,
                all: 3
            }
        );
    }
}
