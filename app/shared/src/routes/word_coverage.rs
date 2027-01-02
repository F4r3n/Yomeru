//! The Words coverage view, built like the kanji one: the JLPT vocabulary in
//! bands by everyday use, or by level, with how much of each group the deck
//! knows. Below, the group's words to pick from: their place in the deck, the
//! full card on a tap, and "Add next 10" for the first ones not in it yet.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use jmdict_types::WordEntry;

use crate::components::{EntryCard, PAGE, ShowMore};
use crate::dict::{WordLabel, lookup_by_sequence, word_labels};
use crate::grammar::Jlpt;
use crate::idb::{delete_card, get_all_cards, mark_known, put_cards, reset_card};
use crate::romaji::PreparedQuery;
use crate::routes::lookup::add_or_bump;
use crate::routes::section_search::query_text;
use crate::routes::word_search::{NoWords, SEARCH, WORDS, ranked};
use crate::srs::now_ms;
use crate::sync::{schedule_sync, use_reload_on_sync};
use crate::types::{CardItem, CardStatus, SrsCard};
use crate::word_groups::{band, band_count, level_of, words_at};

use super::kanji_coverage::{
    BandBar, BandCell, Counts, CoverageSummary, Progress, counts, rank_tick,
};

/// Words "Add next" stages at once.
const ADD_NEXT: usize = 10;

/// How the view groups words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Frequency,
    Level,
}

/// A tab of the view.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Group {
    /// A frequency band, by index.
    Band(usize),
    Level(Jlpt),
}

impl Group {
    fn all(mode: Mode) -> Vec<Group> {
        match mode {
            Mode::Frequency => (0..band_count()).map(Group::Band).collect(),
            Mode::Level => Jlpt::ALL.into_iter().map(Group::Level).collect(),
        }
    }

    /// The group's words, most used first, and the rank of its first one.
    fn words(self) -> (usize, &'static [u32]) {
        match self {
            Group::Band(i) => band(i),
            Group::Level(l) => (1, words_at(l)),
        }
    }

    /// Ranks covered by band `i`, as "1–1000".
    fn ranks(i: usize) -> String {
        let (first, words) = band(i);
        format!("{first}–{}", first + words.len().saturating_sub(1))
    }

    fn short(self) -> String {
        match self {
            Group::Band(i) => Self::ranks(i),
            Group::Level(l) => l.to_string(),
        }
    }

    fn label(self) -> String {
        match self {
            Group::Band(i) => format!(
                "JLPT words most used in everyday Japanese, {}",
                Self::ranks(i)
            ),
            Group::Level(l) => format!("JLPT {l} words, most used first"),
        }
    }
}

/// The grouping and the group shown, kept across visits. The Review page's
/// empty deck opens N5.
pub(crate) static MODE: GlobalSignal<Mode> = Signal::global(|| Mode::Frequency);
pub(crate) static GROUP: GlobalSignal<Group> = Signal::global(|| Group::Band(0));

/// Where each word of the deck stands: its least known direction, or
/// staged when none has started.
#[derive(Default)]
pub(crate) struct Deck {
    progress: HashMap<u32, Progress>,
    staged: HashSet<u32>,
    /// Marked as already known: mature in `progress` too.
    known: HashSet<u32>,
    /// Staging priority, for the card's Add button.
    priority: HashMap<u32, u32>,
}

/// Each word's least known direction among `cards`, staged ones left out.
pub(crate) fn word_progress(cards: Vec<SrsCard>) -> HashMap<u32, Progress> {
    Deck::of(cards).progress
}

/// Every word the frequency bands hold, most used first.
pub(crate) fn all_banded_words() -> Vec<u32> {
    (0..band_count())
        .flat_map(|i| band(i).1.iter().copied())
        .collect()
}

impl Deck {
    pub(crate) fn of(cards: Vec<SrsCard>) -> Self {
        let mut by_word: HashMap<u32, Vec<SrsCard>> = HashMap::new();
        for c in cards {
            if let Some(seq) = c.word_seq() {
                by_word.entry(seq).or_default().push(c);
            }
        }
        let mut deck = Deck::default();
        for (seq, cs) in by_word {
            let started = cs
                .iter()
                .filter(|c| !matches!(c.status, CardStatus::Staging))
                .map(Progress::of)
                .min();
            if cs.iter().all(|c| c.status == CardStatus::Known) {
                deck.known.insert(seq);
            }
            match started {
                Some(p) => {
                    deck.progress.insert(seq, p);
                }
                None => {
                    deck.staged.insert(seq);
                }
            }
            deck.priority
                .insert(seq, cs.iter().map(|c| c.priority).max().unwrap_or(0));
        }
        deck
    }

    pub(crate) fn row(&self, seq: u32) -> Row {
        if self.known.contains(&seq) {
            Row::Known
        } else if let Some(&p) = self.progress.get(&seq) {
            Row::Studying(p)
        } else if self.staged.contains(&seq) {
            Row::Staged
        } else {
            Row::New
        }
    }

    fn contains(&self, seq: u32) -> bool {
        self.progress.contains_key(&seq) || self.staged.contains(&seq)
    }

    /// For [`EntryCard`]'s buttons.
    fn status(&self, seq: u32) -> Option<CardStatus> {
        if self.known.contains(&seq) {
            Some(CardStatus::Known)
        } else if self.staged.contains(&seq) {
            Some(CardStatus::Staging)
        } else {
            self.progress
                .contains_key(&seq)
                .then_some(CardStatus::Active)
        }
    }
}

/// Where a row's word stands, for its badge and button.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Row {
    New,
    Staged,
    Known,
    Studying(Progress),
}

/// A word's line in a list of them (the search results' too).
#[component]
pub(crate) fn WordRow(
    word: WordLabel,
    /// Its place by use, when the list shows it.
    n: Option<usize>,
    /// Whether to show its JLPT level, for a list mixing them.
    level: bool,
    place: Row,
    on_toggle: EventHandler<()>,
) -> Element {
    let level = level_of(word.sequence).filter(|_| level);
    rsx! {
        div {
            class: "word-row grammar-list-row clickable",
            onclick: move |_| on_toggle.call(()),
            if let Some(n) = n {
                span { class: "n", "{n}" }
            }
            if let Some(l) = level {
                span { class: "freq-badge", "{l}" }
            }
            span { class: "w", lang: "ja", "{word.headword}" }
            if word.reading != word.headword {
                span { class: "r", lang: "ja", "{word.reading}" }
            }
            span { class: "g", "{word.gloss}" }
            match place {
                Row::Studying(p) => rsx! { span { class: "badge {p.name()}", "{p.name()}" } },
                Row::Staged => rsx! { span { class: "badge staging", "staged" } },
                Row::Known => rsx! { span { class: "badge mature", "known" } },
                Row::New => rsx! {},
            }
        }
    }
}

#[component]
pub fn WordCoverage() -> Element {
    let mode = *MODE.read();
    let groups = Group::all(mode);
    // The saved group, unless it belongs to the other mode.
    let group = Some(*GROUP.read())
        .filter(|g| groups.contains(g))
        .or(groups.first().copied())
        .unwrap_or(Group::Band(0));
    // Labels of the groups shown so far, by JMdict id.
    let mut labels = use_signal(HashMap::<u32, WordLabel>::new);
    // Full entries of the words opened, for their card.
    let mut entries = use_signal(HashMap::<u32, WordEntry>::new);
    let mut loaded = use_signal(HashSet::<Group>::new);
    let mut deck = use_signal(Deck::default);
    // The deck's statuses and priorities, as `add_or_bump` updates them.
    let mut status = use_signal(HashMap::<u32, CardStatus>::new);
    let mut priority = use_signal(HashMap::<u32, u32>::new);
    let mut loaded_deck = use_signal(|| false);
    let mut err = use_signal(|| Option::<String>::None);
    let mut hide_in_deck = use_signal(|| false);
    let mut adding = use_signal(|| false);
    let mut shown_max = use_signal(|| PAGE);
    use_effect(move || {
        let _ = SEARCH.read();
        shown_max.set(PAGE);
    });
    let mut open = use_signal(HashSet::<u32>::new);
    // Words whose Add was pressed, so a slow add can't run twice.
    let mut locked = use_signal(HashSet::<u32>::new);

    let reload_deck = move || async move {
        match get_all_cards().await {
            Ok(cards) => {
                let d = Deck::of(cards);
                status.set(
                    d.progress
                        .keys()
                        .chain(&d.staged)
                        .filter_map(|&s| Some((s, d.status(s)?)))
                        .collect(),
                );
                priority.set(d.priority.clone());
                deck.set(d);
            }
            Err(e) => warn!("word coverage: reading the deck failed: {e}"),
        }
        loaded_deck.set(true);
    };
    use_reload_on_sync(move || {
        spawn(reload_deck());
    });
    use_hook(move || {
        spawn(reload_deck());
    });

    // The group's labels, the first time it is shown.
    use_effect(move || {
        let mode = *MODE.read();
        let group = Some(*GROUP.read())
            .filter(|g| Group::all(mode).contains(g))
            .or(Group::all(mode).first().copied())
            .unwrap_or(Group::Band(0));
        if loaded.peek().contains(&group) {
            return;
        }
        spawn(async move {
            let have = labels.peek();
            let seqs: Vec<u32> = group
                .words()
                .1
                .iter()
                .copied()
                .filter(|s| !have.contains_key(s))
                .collect();
            drop(have);
            match word_labels(&seqs).await {
                Ok(found) => {
                    if found.len() < seqs.len() {
                        warn!(
                            "word coverage: {} of {}'s words aren't in the dictionary",
                            seqs.len() - found.len(),
                            group.short()
                        );
                    }
                    labels.write().extend(found);
                    loaded.write().insert(group);
                }
                Err(e) => err.set(Some(e)),
            }
        });
    });

    // The full entry of a word opened, once.
    let fetch_entry = move |seq: u32| {
        if entries.peek().contains_key(&seq) {
            return;
        }
        spawn(async move {
            match lookup_by_sequence(&[seq]).await {
                Ok(mut found) => {
                    if let Some(e) = found.pop().flatten() {
                        entries.write().insert(seq, e);
                    }
                }
                Err(e) => warn!("word coverage: looking up word {seq} failed: {e}"),
            }
        });
    };

    let (first_rank, seqs) = group.words();
    let d = deck.read();
    let next: Vec<u32> = seqs
        .iter()
        .copied()
        .filter(|&s| !d.contains(s))
        .take(ADD_NEXT)
        .collect();
    let on_add_next = {
        let next = next.clone();
        move |_| {
            if *adding.peek() || next.is_empty() {
                return;
            }
            adding.set(true);
            let next = next.clone();
            spawn(async move {
                let now = now_ms();
                let cards: Vec<SrsCard> = next
                    .iter()
                    .flat_map(|&seq| SrsCard::new_cards(CardItem::Word(seq), now))
                    .collect();
                match put_cards(&cards).await {
                    Ok(()) => schedule_sync(),
                    Err(e) => warn!("word coverage: adding the next words failed: {e}"),
                }
                reload_deck().await;
                adding.set(false);
            });
        }
    };
    let on_add = EventHandler::new(move |seq: u32| {
        if !locked.write().insert(seq) {
            return;
        }
        spawn(async move {
            add_or_bump(seq, status, priority).await;
            reload_deck().await;
            locked.write().remove(&seq);
        });
    });
    let on_known = EventHandler::new(move |seq: u32| {
        if !locked.write().insert(seq) {
            return;
        }
        spawn(async move {
            match mark_known(CardItem::Word(seq), now_ms()).await {
                Ok(()) => schedule_sync(),
                Err(e) => warn!("word coverage: marking word {seq} known failed: {e}"),
            }
            reload_deck().await;
            locked.write().remove(&seq);
        });
    });
    let on_unknown = EventHandler::new(move |seq: u32| {
        if !locked.write().insert(seq) {
            return;
        }
        spawn(async move {
            match delete_card(CardItem::Word(seq)).await {
                Ok(()) => schedule_sync(),
                Err(e) => warn!("word coverage: unmarking word {seq} failed: {e}"),
            }
            reload_deck().await;
            locked.write().remove(&seq);
        });
    });
    let on_reset = EventHandler::new(move |seq: u32| {
        spawn(async move {
            if !crate::rt::confirm("Reset this word's SRS progress? This can't be undone.").await {
                return;
            }
            if let Err(e) = reset_card(CardItem::Word(seq), now_ms()).await {
                warn!("word coverage: resetting word {seq} failed: {e}");
                return;
            }
            schedule_sync();
            reload_deck().await;
        });
    });

    let c = counts(seqs, &d.progress);
    let q = query_text(SEARCH.resolve());
    let query = PreparedQuery::new(&q);
    let hide = *hide_in_deck.read();
    // A search looks in every group, best match first; otherwise the group
    // picked is listed.
    let searching = !query.is_empty();
    let all = labels.read();
    let words = WORDS.read();
    let words_ready = if searching {
        words.is_some()
    } else {
        loaded.read().contains(&group)
    };
    let loading = !words_ready || !*loaded_deck.read();
    let err = match &*words {
        Some(Err(e)) if searching => Some(e.clone()),
        _ => err.read().clone(),
    };
    let found = match &*words {
        Some(Ok(words)) if searching => ranked(words, &query),
        _ => Vec::new(),
    };
    let in_group = seqs
        .iter()
        .enumerate()
        .filter(|_| !searching)
        .filter_map(|(i, s)| Some((first_rank + i, all.get(s)?)));
    let mut matching = found
        .iter()
        .map(|w| (w.rank, &w.label))
        .chain(in_group)
        .filter(|(_, l)| !(hide && d.contains(l.sequence)));
    // Only the rows shown are cloned for the render.
    let rows: Vec<(usize, WordLabel)> = matching
        .by_ref()
        .take(*shown_max.read())
        .map(|(n, l)| (n, l.clone()))
        .collect();
    let more = matching.count();
    let none_found = searching && found.is_empty();
    drop(all);
    let group_counts: Vec<(Group, Counts)> = groups
        .iter()
        .map(|&g| (g, counts(g.words().1, &d.progress)))
        .collect();
    let row_states: Vec<Row> = rows.iter().map(|(_, l)| d.row(l.sequence)).collect();
    drop(d);
    let opened = open.read();

    rsx! {
        div { class: "coverage",
            div { class: "seg-tabs coverage-modes",
                for (m, label) in [(Mode::Frequency, "By frequency"), (Mode::Level, "By JLPT level")] {
                    button {
                        class: if m == mode { "active" } else { "" },
                        onclick: move |_| {
                            *MODE.write() = m;
                            open.write().clear();
                            shown_max.set(PAGE);
                        },
                        "{label}"
                    }
                }
            }
            BandBar {
                cells: group_counts
                    .iter()
                    .map(|&(g, gc)| BandCell {
                        tick: match g {
                            Group::Band(_) => rank_tick(g.words().0 + gc.total - 1),
                            Group::Level(l) => l.to_string(),
                        },
                        title: format!("{}: {}/{} mature", g.short(), gc.mature, gc.total),
                        counts: gc,
                    })
                    .collect(),
                active: groups.iter().position(|&g| g == group).unwrap_or(0),
                onselect: move |i| {
                    if let Some(&g) = Group::all(mode).get(i) {
                        *GROUP.write() = g;
                    }
                    open.write().clear();
                    shown_max.set(PAGE);
                },
            }
            if searching {
                span { class: "muted grammar-list-progress", "Searching every JLPT word" }
            } else {
                CoverageSummary { title: group.label(), counts: c }
            }

            div { class: "toolbar",
                label { class: "grammar-list-hide",
                    input {
                        r#type: "checkbox",
                        checked: hide,
                        onchange: move |e| hide_in_deck.set(e.checked()),
                    }
                    "Hide those in my deck"
                }
                if !searching {
                    button {
                        class: "primary",
                        disabled: loading || next.is_empty() || *adding.read(),
                        title: "Stage the most used words of this group that aren't in your deck yet",
                        onclick: on_add_next,
                        if next.is_empty() && !loading { "All in your deck" } else { "+ Add next {ADD_NEXT}" }
                    }
                }
            }
            if let Some(e) = err {
                div { class: "card error", "Couldn't load the words: {e}" }
            } else if loading {
                div { class: "loading", "Loading…" }
            } else if none_found {
                NoWords { filter: q.clone() }
            } else if rows.is_empty() {
                div { class: "empty-state",
                    div { class: "helper", "Nothing matches." }
                }
            } else {
                div { class: "grammar-list",
                    for ((n, label), state) in rows.into_iter().zip(row_states) {
                        {
                            let seq = label.sequence;
                            let entry = entries.read().get(&seq).cloned();
                            rsx! {
                                div { key: "{seq}", class: "grammar-list-item",
                                    WordRow {
                                        word: label,
                                        n,
                                        level: searching || mode == Mode::Frequency,
                                        place: state,
                                        on_toggle: move |()| {
                                            let was_open = open.read().contains(&seq);
                                            if was_open {
                                                open.write().remove(&seq);
                                            } else {
                                                open.write().insert(seq);
                                                fetch_entry(seq);
                                            }
                                        },
                                    }
                                    if opened.contains(&seq) && entry.is_none() {
                                        div { class: "loading", "Loading…" }
                                    }
                                    if let Some(entry) = entry.filter(|_| opened.contains(&seq)) {
                                        EntryCard {
                                            entry,
                                            on_add: Some(on_add),
                                            on_reset: Some(on_reset),
                                            on_select: None,
                                            status: status.read().get(&seq).copied(),
                                            priority: priority.read().get(&seq).copied().unwrap_or(0),
                                            locked: locked.read().contains(&seq),
                                            on_known: Some(on_known),
                                            on_unknown: Some(on_unknown),
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ShowMore { more, onclick: move |_| shown_max += PAGE }
            }
        }
    }
}
