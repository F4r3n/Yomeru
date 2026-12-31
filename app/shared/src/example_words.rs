//! An example sentence whose words open their card in place. The first tap
//! reads the sentence; the word tapped then shows, under the example, the
//! grammar points and expressions (意表をつく) it is part of and its
//! dictionary card. Nothing leaves the
//! page, so a review in progress goes on.

use std::collections::{HashMap, HashSet};

use dioxus::logger::tracing::warn;
use dioxus::prelude::*;
use jmdict_types::WordEntry;

use crate::audio::AudioButton;
use crate::components::EntryCard;
use crate::dict;
use crate::grammar::GrammarEntry;
use crate::idb::{get_cards_of, reset_card};
use crate::platform::{BreakdownWord, SentenceBreakdown, unsure_point};
use crate::routes::lookup::{add_or_bump, status_of};
use crate::routes::lookup_grammar::GrammarEntryCard;
use crate::routes::sentence::{available, reason_label};
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardItem, CardStatus};

/// A span of the example, which a tap opens from.
struct Piece {
    /// Its first char.
    start: usize,
    text: String,
    class: &'static str,
}

/// A run of the example's text, marked (the point's own text) or not, in
/// chars.
struct Run {
    from: usize,
    to: usize,
    marked: bool,
}

/// What a tap on char `at` opens: the chars it covers (`start`, `len`), the
/// word there when it has an entry, and the expressions and grammar points
/// over it.
struct Opened {
    start: usize,
    len: usize,
    word: Option<BreakdownWord>,
    phrases: Vec<BreakdownWord>,
    points: Vec<GrammarEntry>,
}

impl Opened {
    /// The entries of the dictionary cards it shows.
    fn sequences(&self) -> Vec<u32> {
        self.phrases
            .iter()
            .chain(&self.word)
            .filter_map(|w| Some(w.entry.as_ref()?.sequence))
            .collect()
    }
}

fn opened_at(b: &SentenceBreakdown, at: usize) -> Option<Opened> {
    let covers = |s: usize, n: usize, i: usize| s <= i && i < s + n;
    let word = b
        .words
        .iter()
        .find(|w| w.entry.is_some() && covers(w.start, w.len, at))
        .cloned();
    // The span the points are looked for in: the word, else the char.
    let (start, len) = word.as_ref().map_or((at, 1), |w| (w.start, w.len));
    let mut points: Vec<GrammarEntry> = Vec::new();
    for m in &b.grammar {
        if m.pieces
            .iter()
            .any(|&(s, n)| start < s + n && s < start + len)
        {
            for e in &m.entries {
                if !points.iter().any(|p| p.id == e.id) {
                    points.push(e.clone());
                }
            }
        }
    }
    if word.is_none() && points.is_empty() {
        return None;
    }
    // A point alone (no word there) is marked over its own piece.
    let (start, len) = match &word {
        Some(_) => (start, len),
        None => b
            .grammar
            .iter()
            .flat_map(|m| m.pieces.iter().copied())
            .find(|&(s, n)| covers(s, n, at))
            .unwrap_or((at, 1)),
    };
    // The expressions the word is in, but one that is the word itself.
    let phrases = b
        .phrases
        .iter()
        .filter(|p| p.start <= start && start + len <= p.start + p.len && len < p.len)
        .cloned()
        .collect();
    Some(Opened {
        start,
        len,
        word,
        phrases,
        points,
    })
}

/// Whether a tap on char `at` opens anything: [`opened_at`] is `Some`,
/// without cloning what it would show (asked of every span, each render).
fn opens_at(b: &SentenceBreakdown, at: usize) -> bool {
    let covers = |s: usize, n: usize, i: usize| s <= i && i < s + n;
    // A word with an entry opens; else a point with a piece on the char.
    b.words
        .iter()
        .any(|w| w.entry.is_some() && covers(w.start, w.len, at))
        || b.grammar
            .iter()
            .any(|m| !m.entries.is_empty() && m.pieces.iter().any(|&(s, n)| covers(s, n, at)))
}

/// Loads word `seq`'s deck state into the two maps.
async fn load_status(
    seq: u32,
    mut card_status: Signal<HashMap<u32, CardStatus>>,
    mut card_priority: Signal<HashMap<u32, u32>>,
) {
    let cards = get_cards_of(CardItem::Word(seq)).await.unwrap_or_default();
    card_status.with_mut(|m| match status_of(&cards) {
        Some(s) => {
            m.insert(seq, s);
        }
        None => {
            m.remove(&seq);
        }
    });
    if let Some(p) = cards.iter().map(|c| c.priority).max() {
        card_priority.with_mut(|m| {
            m.insert(seq, p);
        });
    }
}

/// An example, Japanese over English, `parts` its text in runs marked
/// (the point or word it illustrates) or not, `classes` a CSS class per
/// run if any (a review's diff). Where the platform reads sentences, a tap
/// on a word opens its cards under it. `on_search` is for the links of the
/// grammar cards opened (none: no links, as in a review). `audio` is the
/// sentence's audio url, played by a button after it.
#[component]
pub fn TappableExample(
    parts: Vec<(String, bool)>,
    #[props(default)] classes: Vec<&'static str>,
    en: String,
    on_search: Option<EventHandler<String>>,
    #[props(default)] audio: Option<String>,
) -> Element {
    let text: String = parts.iter().map(|(t, _)| t.as_str()).collect();
    // The breakdown and the tapped char, each with the text it is of: a
    // review reuses this component for the next card's example.
    let mut breakdown = use_signal(|| Option::<(String, SentenceBreakdown)>::None);
    let mut tapped = use_signal(|| Option::<(String, usize)>::None);
    // The text being read, if any: a review can move on to the next
    // card's example while the last one is still being read.
    let mut reading = use_signal(|| Option::<String>::None);
    let mut failed = use_signal(|| Option::<String>::None);
    let card_status = use_signal(HashMap::<u32, CardStatus>::new);
    let card_priority = use_signal(HashMap::<u32, u32>::new);
    let locked = use_signal(HashSet::<u32>::new);

    let on_tap = use_callback({
        let text = text.clone();
        move |at: usize| {
            let text = text.clone();
            let loaded = breakdown
                .peek()
                .as_ref()
                .filter(|(t, _)| *t == text)
                .map(|(_, b)| b.clone());
            let Some(b) = loaded else {
                if reading.peek().as_deref() == Some(text.as_str()) {
                    return;
                }
                reading.set(Some(text.clone()));
                failed.set(None);
                spawn(async move {
                    match dict::sentence_breakdown(&text).await {
                        Ok(b) => {
                            let seqs = opened_at(&b, at).map(|o| o.sequences());
                            breakdown.set(Some((text.clone(), b)));
                            tapped.set(Some((text.clone(), at)));
                            for seq in seqs.unwrap_or_default() {
                                load_status(seq, card_status, card_priority).await;
                            }
                        }
                        Err(e) => {
                            warn!("sentence_breakdown of an example failed: {e}");
                            failed.set(Some(text.clone()));
                        }
                    }
                    // Unless another example's read started meanwhile.
                    if reading.peek().as_deref() == Some(text.as_str()) {
                        reading.set(None);
                    }
                });
                return;
            };
            // A tap inside what is open closes it.
            let open = tapped
                .peek()
                .as_ref()
                .filter(|(t, _)| *t == text)
                .and_then(|&(_, i)| opened_at(&b, i));
            if open.is_some_and(|o| o.start <= at && at < o.start + o.len) {
                tapped.set(None);
                return;
            }
            let seqs = opened_at(&b, at).map(|o| o.sequences());
            tapped.set(Some((text, at)));
            for seq in seqs.unwrap_or_default() {
                spawn(load_status(seq, card_status, card_priority));
            }
        }
    });

    let chars: Vec<char> = text.chars().collect();
    let plain = !available();
    let b = breakdown
        .read()
        .as_ref()
        .filter(|(t, _)| *t == text)
        .map(|(_, b)| b.clone());
    let open = b.as_ref().zip(
        tapped
            .read()
            .as_ref()
            .filter(|(t, _)| *t == text)
            .map(|&(_, i)| i),
    );
    let open = open.and_then(|(b, i)| opened_at(b, i));

    // Where the text is cut into spans: the marked runs' ends, and the
    // words' once read (every char before: a tap must know where it fell).
    let mut cuts: Vec<usize> = vec![0, chars.len()];
    let mut runs: Vec<Run> = Vec::new();
    let mut at = 0;
    for (t, marked) in &parts {
        let n = t.chars().count();
        runs.push(Run {
            from: at,
            to: at + n,
            marked: *marked,
        });
        at += n;
        cuts.push(at);
    }
    match &b {
        Some(b) => cuts.extend(b.words.iter().flat_map(|w| [w.start, w.start + w.len])),
        None if !plain => cuts.extend(0..chars.len()),
        None => {}
    }
    cuts.retain(|&c| c <= chars.len());
    cuts.sort_unstable();
    cuts.dedup();
    // A span is tappable when a tap there opens something.
    let tappable = |s: usize| match &b {
        Some(b) => opens_at(b, s),
        None => !plain,
    };
    let groups: Vec<(bool, &'static str, Vec<Piece>)> = runs
        .iter()
        .enumerate()
        .map(|(k, &Run { from, to, marked })| {
            let spans = cuts
                .windows(2)
                .filter_map(|w| match w {
                    [s, e] if from <= *s && *e <= to && s < e => Some((*s, *e)),
                    _ => None,
                })
                .map(|(s, e)| {
                    let piece: String = chars.get(s..e).unwrap_or_default().iter().collect();
                    let class = match &open {
                        Some(o) if o.start <= s && s < o.start + o.len => "tw open",
                        _ if tappable(s) => "tw",
                        _ => "",
                    };
                    Piece {
                        start: s,
                        text: piece,
                        class,
                    }
                })
                .collect();
            (marked, classes.get(k).copied().unwrap_or_default(), spans)
        })
        .collect();

    rsx! {
        div {
            class: if plain { "jp" } else { "jp tappable" },
            lang: "ja",
            title: if plain { "" } else { "Tap a word for its card" },
            for (k, (marked, run_class, spans)) in groups.into_iter().enumerate() {
                if marked {
                    mark { key: "{k}", class: run_class,
                        for Piece { start: s, text, class } in spans {
                            span { key: "{s}", class, onclick: move |_| on_tap.call(s), "{text}" }
                        }
                    }
                } else {
                    span { key: "{k}", class: run_class,
                        for Piece { start: s, text, class } in spans {
                            span { key: "{s}", class, onclick: move |_| on_tap.call(s), "{text}" }
                        }
                    }
                }
            }
            if let Some(url) = audio {
                AudioButton { url }
            }
        }
        div { class: "en", "{en}" }
        if reading.read().as_deref() == Some(text.as_str()) {
            div { class: "muted example-note", "Reading…" }
        } else if failed.read().as_deref() == Some(text.as_str()) {
            div { class: "muted example-note", "Couldn't read this sentence." }
        }
        if let Some(o) = open {
            div { class: "example-panel",
                for w in o.phrases.iter().cloned() {
                    div { key: "p{w.start}-{w.len}", class: "example-panel-point",
                        WordForm { chars: chars.clone(), word: w.clone() }
                        if let Some(entry) = w.entry {
                            WordCard { entry, base: w.base, card_status, card_priority, locked }
                        }
                    }
                }
                if let Some(word) = o.word.clone() {
                    WordForm { chars: chars.clone(), word }
                }
                for entry in o.points.iter().cloned() {
                    div { key: "{entry.id}", class: "example-panel-point",
                        if unsure_point(entry.id) {
                            div {
                                class: "unsure-note",
                                span { class: "unsure-badge", "maybe" }
                                " This point is often misread in sentences like this one."
                            }
                        }
                        GrammarEntryCard { entry, on_search }
                    }
                }
                if let Some((base, entry)) = o.word.and_then(|w| w.entry.map(|e| (w.base, e))) {
                    WordCard {
                        key: "{entry.sequence}",
                        entry,
                        base,
                        card_status,
                        card_priority,
                        locked,
                    }
                }
            }
        }
    }
}

/// How `word` stands in the sentence `chars`, when not in its dictionary
/// form: ついた → つく · past.
#[component]
fn WordForm(chars: Vec<char>, word: BreakdownWord) -> Element {
    let surface: String = chars.iter().skip(word.start).take(word.len).collect();
    let how: Vec<String> = word.reasons.iter().map(|r| reason_label(r)).collect();
    if word.base == surface && how.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "sentence-form",
            span { lang: "ja", "{surface}" }
            span { class: "muted", " → " }
            span { lang: "ja", "{word.base}" }
            if !how.is_empty() {
                span { class: "sentence-how", {how.join(" · ")} }
            }
        }
    }
}

/// The dictionary card of a word or expression of the example, spelled
/// `base` there, with its deck buttons.
#[component]
fn WordCard(
    entry: WordEntry,
    base: String,
    card_status: Signal<HashMap<u32, CardStatus>>,
    card_priority: Signal<HashMap<u32, u32>>,
    locked: Signal<HashSet<u32>>,
) -> Element {
    let seq = entry.sequence;
    rsx! {
        EntryCard {
            entry,
            spelling: Some(base),
            on_add: Some(EventHandler::new(move |seq: u32| {
                locked.with_mut(|s| {
                    s.insert(seq);
                });
                spawn(add_or_bump(seq, card_status, card_priority));
            })),
            on_reset: Some(EventHandler::new(move |seq: u32| {
                spawn(async move {
                    if !crate::rt::confirm("Reset this word's SRS progress? This can't be undone.")
                        .await
                    {
                        return;
                    }
                    if let Err(e) = reset_card(CardItem::Word(seq), now_ms()).await {
                        warn!("reset_card(seq={seq}) failed: {e}");
                        return;
                    }
                    schedule_sync();
                    card_status.with_mut(|m| {
                        m.insert(seq, CardStatus::Active);
                    });
                });
            })),
            on_select: None,
            status: card_status.read().get(&seq).copied(),
            priority: card_priority.read().get(&seq).copied().unwrap_or(0),
            locked: locked.read().contains(&seq),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A word with an entry.
    fn word(start: usize, len: usize, base: &str) -> BreakdownWord {
        BreakdownWord {
            start,
            len,
            reasons: Vec::new(),
            base: base.to_owned(),
            entry: Some(WordEntry {
                classes: 0,
                sequence: 1,
                kanji_forms: vec![],
                reading_forms: vec![],
                senses: vec![],
            }),
        }
    }

    #[test]
    fn a_word_opens_the_expression_it_is_in() {
        // 君|の|意表|を|ついた
        let b = SentenceBreakdown {
            words: vec![
                word(0, 1, "君"),
                word(1, 1, "の"),
                word(2, 2, "意表"),
                word(4, 1, "を"),
                word(5, 3, "つく"),
            ],
            phrases: vec![word(2, 6, "意表をつく")],
            ..SentenceBreakdown::default()
        };
        let phrases = |at| -> Vec<String> {
            opened_at(&b, at)
                .map(|o| o.phrases.into_iter().map(|p| p.base).collect())
                .unwrap_or_default()
        };
        assert!(phrases(0).is_empty());
        for at in [2, 4, 7] {
            assert_eq!(phrases(at), ["意表をつく"]);
        }
    }
}
