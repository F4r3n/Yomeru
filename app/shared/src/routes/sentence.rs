//! The Lookup page's Sentence tab: a sentence read into its words and the
//! grammar they make up (`sentence_core`, through
//! [`crate::platform::DictClient::sentence_breakdown`]).
//!
//! A word shows its dictionary form and how it is conjugated; tapping it
//! opens its entry card under the sentence, to add it to the deck or open
//! it in the word lookup. A particle that is a grammar point of its own
//! (は, に) opens that point's card instead, and the に of 静かに the
//! adverb's; any other word (早く, ちょっと) offers its point above its entry
//! card. An expression
//! JMdict lists whole (と言った, 雨が降る) shows as its words on a tinted
//! background, offered above the card of a word in it, and lists under the
//! sentence, opening its own entry card. Each
//! grammar point lists under the sentence, its text marked in it while
//! selected.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dioxus::prelude::*;

use crate::app::Route;
use crate::components::EntryCard;
use crate::dict::{self, primary_headword};
use crate::grammar::PointId;
use crate::icons::{Icon, IconName};
use crate::idb::{get_cards_of, reset_card};
use crate::platform::{BreakdownGrammar, BreakdownWord, Platform, SentenceBreakdown, unsure_point};
use crate::routes::kanji_finder::{LookupMode, LookupModeTabs};
use crate::routes::lookup::{add_or_bump, status_of};
use crate::routes::lookup::{back_on_lookup, search_on_open};
use crate::routes::lookup_grammar::GrammarEntryCard;
use crate::srs::now_ms;
use crate::sync::schedule_sync;
use crate::types::{CardItem, CardStatus};
use jmdict_types::WordEntry;

/// The sentence last read, kept while the user opens a word and comes
/// back. A global signal, not a thread-local: on Android, Dioxus runs the
/// app from more than one thread.
static SENTENCE: GlobalSignal<String> = Signal::global(String::new);
/// Its breakdown, kept with it, and the text it was read from: the
/// breakdown's char offsets are that text's, so it shows only while the
/// box still holds it.
static BREAKDOWN: GlobalSignal<Option<(String, SentenceBreakdown)>> = Signal::global(|| None);

/// Longest sentence read, in chars (the server's limit on a query).
const MAX_CHARS: usize = 256;

/// Whether the platform reads sentences (not yet the extension).
pub fn available() -> bool {
    consume_context::<Platform>().dict.has_sentence_breakdown()
}

/// Opens the Sentence tab on `text`, in place of the sentence it held.
/// Nothing where sentences aren't read, or for a text with no Japanese.
#[component]
pub fn BreakDownButton(text: String, class: &'static str, label: &'static str) -> Element {
    let nav = use_navigator();
    let japanese = |c| japanese_utils::is_kana(c) || japanese_utils::is_kanji(c);
    if !available() || !text.chars().any(japanese) {
        return rsx! {};
    }
    rsx! {
        button {
            class,
            onclick: move |_| {
                *SENTENCE.write() = text.clone();
                nav.push(Route::Sentence {});
            },
            "{label}"
        }
    }
}

#[component]
pub fn SentenceBreakdownPage() -> Element {
    let nav = use_navigator();
    // The text box, to type in again once cleared.
    let mut input = use_signal(|| Option::<Rc<MountedData>>::None);
    let mut error = use_signal(|| Option::<String>::None);
    let mut reading = use_signal(|| false);
    // The grammar point selected, by its place in the breakdown's list.
    let mut selected = use_signal(|| Option::<usize>::None);
    // The word whose card is open, by its place in the breakdown's words.
    let mut word = use_signal(|| Option::<usize>::None);
    // The expression whose card is open, by its place in the phrases.
    let mut phrase = use_signal(|| Option::<usize>::None);
    // The deck state of the words opened, keyed by JMdict sequence, as on
    // the word lookup.
    let mut card_status = use_signal(HashMap::<u32, CardStatus>::new);
    let card_priority = use_signal(HashMap::<u32, u32>::new);
    let mut locked = use_signal(HashSet::<u32>::new);

    // Read once typing pauses. `use_resource` drops the previous future
    // at its sleep when the text changes, so only the last one asks.
    let _reader = use_resource(move || {
        let text = read_text();
        async move {
            if text.is_empty() {
                // A request dropped while reading left these set.
                *BREAKDOWN.write() = None;
                reading.set(false);
                error.set(None);
                return;
            }
            crate::rt::sleep_ms(300).await;
            reading.set(true);
            // The last text's error isn't this one's.
            error.set(None);
            match dict::sentence_breakdown(&text).await {
                Ok(b) => {
                    error.set(None);
                    selected.set(None);
                    word.set(None);
                    phrase.set(None);
                    *BREAKDOWN.write() = Some((text, b));
                }
                Err(e) => error.set(Some(e)),
            }
            reading.set(false);
        }
    });

    let text = read_text();
    let chars: Vec<char> = text.chars().collect();
    // Only the breakdown of the text in the box: another one's offsets
    // would mark the wrong words.
    let breakdown = BREAKDOWN
        .read()
        .as_ref()
        .filter(|(read, _)| *read == text)
        .map(|(_, b)| b.clone());
    let sel = *selected.read();

    // Opens `entry`'s card in `which` as `i` (closes it if open), with its
    // deck state; one card at a time, a word's or an expression's.
    let mut open_card =
        move |mut which: Signal<Option<usize>>, i: usize, entry: Option<WordEntry>| {
            if *which.read() == Some(i) {
                which.set(None);
                return;
            }
            let Some(entry) = entry else {
                return;
            };
            word.set(None);
            phrase.set(None);
            which.set(Some(i));
            let seq = entry.sequence;
            let mut card_priority = card_priority;
            spawn(async move {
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
            });
        };
    let on_add = move |seq: u32| {
        locked.with_mut(|s| {
            s.insert(seq);
        });
        spawn(async move { add_or_bump(seq, card_status, card_priority).await });
    };
    let on_reset = move |seq: u32| {
        spawn(async move {
            if !crate::rt::confirm("Reset this word's SRS progress? This can't be undone.").await {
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
    };
    let open_entry = breakdown.as_ref().and_then(|b| {
        let w = match (*word.read(), *phrase.read()) {
            (Some(i), _) => b.words.get(i)?,
            (_, Some(i)) => b.phrases.get(i)?,
            _ => return None,
        };
        let surface: String = chars.iter().skip(w.start).take(w.len).collect();
        // The grammar points in it: the passive of 活かされる, or one that
        // is the whole word (早く).
        let end = w.start + w.len;
        let points: Vec<InnerPoint> = b
            .grammar
            .iter()
            .enumerate()
            .filter(|(_, m)| m.pieces.iter().any(|&(s, n)| w.start < s + n && s < end))
            .filter_map(|(g, m)| {
                let e = m.entries.first()?;
                Some(InnerPoint {
                    grammar: g,
                    pattern: e.name().to_owned(),
                    meaning: e.meaning.clone(),
                })
            })
            .collect();
        Some(OpenWord {
            entry: w.entry.clone()?,
            word: w.clone(),
            surface,
            points,
        })
    });
    // The open expression's text, marked in the sentence.
    let open_phrase = breakdown
        .as_ref()
        .zip(*phrase.read())
        .and_then(|(b, i)| b.phrases.get(i))
        .map(|w| (w.start, w.len));
    // The expression the open word, or the selected point, is in.
    let in_phrase = breakdown.as_ref().and_then(|b| {
        let (start, len) = match (*word.read(), sel) {
            (Some(i), _) => b.words.get(i).map(|w| (w.start, w.len))?,
            (_, Some(g)) => b.grammar.get(g).map(|m| (m.start, m.len))?,
            _ => return None,
        };
        let i = b
            .phrases
            .iter()
            .position(|p| p.start <= start && start + len <= p.start + p.len && len < p.len)?;
        let entry = b.phrases.get(i)?.entry.clone()?;
        Some((i, entry))
    });
    let on_phrase = EventHandler::new(move |i: usize| {
        let entry = BREAKDOWN
            .read()
            .as_ref()
            .and_then(|(_, b)| b.phrases.get(i)?.entry.clone());
        selected.set(None);
        open_card(phrase, i, entry);
    });

    rsx! {
        div {
            LookupModeTabs { mode: LookupMode::Sentence }
            if let Some(err) = error.read().clone() {
                div { class: "card error", "Couldn't read the sentence: {err}" }
            }
            div { class: "hero-search sentence-box", style: "margin-bottom: var(--space-4);",
                textarea {
                    class: "sentence-input",
                    lang: "ja",
                    rows: 2,
                    placeholder: "Paste a Japanese sentence…",
                    autofocus: true,
                    value: "{SENTENCE}",
                    oninput: move |e| *SENTENCE.write() = e.value(),
                    onmounted: move |e| input.set(Some(e.data())),
                }
                if !SENTENCE.read().is_empty() {
                    button {
                        class: "sentence-clear",
                        title: "Clear",
                        "aria-label": "Clear",
                        onclick: move |_| async move {
                            SENTENCE.write().clear();
                            let input = input.peek().clone();
                            if let Some(input) = input
                                && let Err(e) = input.set_focus(true).await
                            {
                                warn!("focusing the sentence box failed: {e}");
                            }
                        },
                        Icon { name: IconName::X, size: 18 }
                    }
                }
            }
            match breakdown {
                Some(b) if !text.is_empty() => rsx! {
                    Words {
                        chars: chars.clone(),
                        words: b.words.clone(),
                        grammar: b.grammar.clone(),
                        phrases: b.phrases.clone(),
                        selected: sel,
                        open_word: *word.read(),
                        open_phrase,
                        on_phrase,
                        on_word: EventHandler::new(move |block: Block| {
                            let tapped = BREAKDOWN.read().as_ref().and_then(|(_, b)| {
                                let w = b.words.get(block.word)?;
                                Some((own_point(&b.grammar, w, block), w.entry.clone()))
                            });
                            let Some((own, entry)) = tapped else {
                                return;
                            };
                            match own {
                                // A particle, or a block of words (よう|な).
                                Some(g) => {
                                    word.set(None);
                                    phrase.set(None);
                                    select(selected, g);
                                }
                                None => {
                                    // One selection at a time: the word's
                                    // card, or a point's.
                                    selected.set(None);
                                    open_card(word, block.word, entry);
                                }
                            }
                        }),
                    }
                    if let Some((i, entry)) = in_phrase {
                        div { class: "sentence-in-phrase",
                            button {
                                class: "sentence-word-point phrase",
                                onclick: move |_| on_phrase.call(i),
                                span { class: "pattern", lang: "ja", {primary_headword(&entry).to_owned()} }
                                span { class: "meaning", {dict::short_gloss(&entry)} }
                            }
                        }
                    }
                    if let Some(OpenWord { word: w, surface, entry, points }) = open_entry {
                        {
                            let seq = entry.sequence;
                            let head = primary_headword(&entry).to_owned();
                            // How the word stands in the sentence: 言われ →
                            // 言う · passive · stem.
                            let how: Vec<String> = w.reasons.iter().map(|r| reason_label(r)).collect();
                            let conjugated = w.base != surface || !how.is_empty();
                            rsx! {
                                div { class: "sentence-entry",
                                    if conjugated {
                                        div { class: "sentence-form",
                                            span { lang: "ja", "{surface}" }
                                            span { class: "muted", " → " }
                                            span { lang: "ja", "{w.base}" }
                                            if !how.is_empty() {
                                                span { class: "sentence-how", {how.join(" · ")} }
                                            }
                                        }
                                    }
                                    if !points.is_empty() {
                                        div { class: "sentence-word-points",
                                            for InnerPoint { grammar: g, pattern, meaning } in points {
                                                button {
                                                    class: "sentence-word-point",
                                                    onclick: move |_| {
                                                        word.set(None);
                                                        phrase.set(None);
                                                        select(selected, g);
                                                    },
                                                    span { class: "pattern", lang: "ja", "{pattern}" }
                                                    span { class: "meaning", "{meaning}" }
                                                }
                                            }
                                        }
                                    }
                                    EntryCard {
                                        key: "{seq}",
                                        entry,
                                        spelling: Some(w.base.clone()),
                                        on_add: Some(EventHandler::new(on_add)),
                                        on_reset: Some(EventHandler::new(on_reset)),
                                        on_select: None,
                                        status: card_status.read().get(&seq).copied(),
                                        priority: card_priority.read().get(&seq).copied().unwrap_or(0),
                                        locked: locked.read().contains(&seq),
                                    }
                                    div { class: "row sentence-entry-actions",
                                        button {
                                            onclick: move |_| {
                                                search_on_open(head.clone());
                                                back_on_lookup(Route::Sentence {}, "the sentence");
                                                nav.push(Route::Lookup {});
                                            },
                                            "Open in word search"
                                        }
                                        button {
                                            onclick: move |_| {
                                                word.set(None);
                                                phrase.set(None);
                                            },
                                            "Close"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    PhraseList {
                        chars: chars.clone(),
                        phrases: b.phrases.clone(),
                        open: *phrase.read(),
                        on_open: on_phrase,
                    }
                    GrammarList {
                        chars,
                        words: b.words,
                        grammar: b.grammar,
                        selected: sel,
                        on_select: EventHandler::new(move |g: usize| {
                            if *selected.read() == Some(g) {
                                selected.set(None);
                            } else {
                                word.set(None);
                                phrase.set(None);
                                select(selected, g);
                            }
                        }),
                    }
                },
                _ if *reading.read() => rsx! { div { class: "loading", "Reading…" } },
                _ => rsx! {
                    div { class: "empty-state",
                        div { class: "glyph", "文" }
                        div { class: "headline", "Read a sentence" }
                        div { class: "helper", "Its words, their dictionary forms, and the grammar they make up. e.g. 彼女は買い物に行った。" }
                    }
                },
            }
        }
    }
}

/// The text the box asks to read: trimmed, cut to [`MAX_CHARS`].
fn read_text() -> String {
    SENTENCE.read().trim().chars().take(MAX_CHARS).collect()
}

/// Selects grammar point `g` and brings its card into view.
fn select(mut selected: Signal<Option<usize>>, g: usize) {
    selected.set(Some(g));
    document::eval(&format!(
        "requestAnimationFrame(() => document.getElementById('sentence-grammar-{g}')\
         ?.scrollIntoView({{behavior: 'smooth', block: 'nearest'}}));"
    ));
}

/// What a conjugation reason reads as under a word: `te-form` → "te form".
pub(crate) fn reason_label(name: &str) -> String {
    match name {
        "desiderative" => "たい".to_owned(),
        "progressive" => "ている".to_owned(),
        "masu-stem" => "stem".to_owned(),
        "suru-stem" => "する".to_owned(),
        "adverbial" => "く form".to_owned(),
        "nominalization" => "さ noun".to_owned(),
        other => other.replace('-', " "),
    }
}

/// The sentence as written, each word underlined (one that opens a grammar
/// point, a particle, in another colour), the text between them
/// (digits, punctuation) as it is. The words of an expression share a
/// tinted background. The selected grammar point's text and the open word
/// are marked.
#[component]
fn Words(
    chars: Vec<char>,
    words: Vec<BreakdownWord>,
    grammar: Vec<BreakdownGrammar>,
    phrases: Vec<BreakdownWord>,
    selected: Option<usize>,
    /// The word whose card is open, marked.
    open_word: Option<usize>,
    /// The text of the expression whose card is open, marked.
    open_phrase: Option<(usize, usize)>,
    on_phrase: EventHandler<usize>,
    on_word: EventHandler<Block>,
) -> Element {
    let marked = |start: usize, len: usize| -> bool {
        selected.and_then(|g| grammar.get(g)).is_some_and(|m| {
            m.pieces
                .iter()
                .any(|&(s, n)| start < s + n && s < start + len)
        })
    };
    let cut = |start: usize, len: usize| -> String { chars.iter().skip(start).take(len).collect() };
    // Each word, or block of words a point covers whole, and the uncovered
    // text before it.
    let mut parts: Vec<Part> = Vec::new();
    let mut at = 0;
    let blocks: Vec<Block> = blocks(&chars, &words, &grammar).collect();
    let tinted = tinted_phrases(&blocks, &phrases);
    for block in blocks {
        if block.start > at {
            parts.push(Part::Text {
                start: at,
                len: block.start - at,
            });
        }
        parts.push(Part::Block(block));
        at = block.start + block.len;
    }
    if at < chars.len() {
        parts.push(Part::Text {
            start: at,
            len: chars.len() - at,
        });
    }

    // The parts of each tinted expression together, the others alone.
    let mut groups: Vec<(Option<Tinted>, Vec<Part>)> = Vec::new();
    for part in parts {
        let start = part.start();
        let tint = tinted
            .iter()
            .copied()
            .find(|t| t.start <= start && start < t.end);
        match groups.last_mut() {
            Some((last, group)) if tint.is_some() && *last == tint => group.push(part),
            _ => groups.push((tint, vec![part])),
        }
    }

    let show = |part: Part, tint: Option<Tinted>| -> Element {
        match part {
            Part::Block(
                block @ Block {
                    word: i,
                    start,
                    len,
                },
            ) if let Some(w) = words.get(i) => {
                let mut class = String::from("sentence-word");
                if own_point(&grammar, w, block).is_some() {
                    class.push_str(" point");
                } else if w.entry.is_none() {
                    class.push_str(" unknown");
                }
                if marked(start, len) {
                    class.push_str(" marked");
                }
                if open_word == Some(i)
                    // An open expression that is tinted deepens its tint.
                    || tint.is_none()
                        && open_phrase.is_some_and(|(s, n)| s <= start && start + len <= s + n)
                {
                    class.push_str(" open");
                }
                rsx! {
                    span {
                        class,
                        role: "button",
                        title: w.entry.as_ref().map(dict::short_gloss).unwrap_or_default(),
                        onclick: move |e: MouseEvent| {
                            e.stop_propagation();
                            on_word.call(block);
                        },
                        {cut(start, len)}
                    }
                }
            }
            Part::Text { start, len } | Part::Block(Block { start, len, .. }) => rsx! {
                span { {cut(start, len)} }
            },
        }
    };

    rsx! {
        div { class: "card sentence-text", lang: "ja",
            for (tint, group) in groups {
                if let Some(t) = tint {
                    span {
                        key: "p{t.start}",
                        class: if open_phrase == Some((t.start, t.end - t.start)) { "sentence-phrase open" } else { "sentence-phrase" },
                        onclick: move |_| on_phrase.call(t.phrase),
                        for part in group {
                            Fragment { key: "{part.start()}", {show(part, tint)} }
                        }
                    }
                } else {
                    for part in group {
                        Fragment { key: "{part.start()}", {show(part, None)} }
                    }
                }
            }
        }
    }
}

/// The grammar point a tap on `block`, whose first word is `word`, opens
/// instead of the word's card: the one that is its whole text, or for the に
/// that makes a な-adjective an adverb (静かに), the adverb's. None for a word
/// of the vocabulary (早く, ちょっと): its card opens, with the point above it.
fn own_point(
    grammar: &[BreakdownGrammar],
    word: &BreakdownWord,
    Block { start, len, .. }: Block,
) -> Option<usize> {
    let vocabulary = word.entry.as_ref().is_some_and(|e| !e.is_function_word());
    if vocabulary && word.len == len {
        return None;
    }
    let whole = grammar
        .iter()
        .position(|m| (m.start, m.len) == (start, len));
    whole.or_else(|| {
        grammar.iter().position(|m| {
            word.base == "に" && m.start < start && m.start + m.len == start + len && is_adverb(m)
        })
    })
}

/// Whether `m` is the adverb of an adjective: 早く, 静かに.
fn is_adverb(m: &BreakdownGrammar) -> bool {
    m.entries.iter().any(|e| e.id == PointId::KuAdverb)
}

/// An expression whose words show on a tinted background: its place in the
/// phrases, and its span in chars.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Tinted {
    phrase: usize,
    start: usize,
    end: usize,
}

/// The expressions to tint: those made of two blocks or more. One shown as
/// a single block (ような) is a word to the eye already.
fn tinted_phrases(blocks: &[Block], phrases: &[BreakdownWord]) -> Vec<Tinted> {
    phrases
        .iter()
        .enumerate()
        .filter_map(|(phrase, p)| {
            let (start, end) = (p.start, p.start + p.len);
            let first = blocks.iter().position(|b| b.start == start)?;
            let last = blocks.iter().position(|b| b.start + b.len == end)?;
            (first < last).then_some(Tinted { phrase, start, end })
        })
        .collect()
}

/// The word or expression whose card is open.
struct OpenWord {
    word: BreakdownWord,
    /// Its text in the sentence (言われ for 言う).
    surface: String,
    entry: WordEntry,
    /// The grammar points in it (the passive of 活かされる, the く of 早く).
    points: Vec<InnerPoint>,
}

/// A grammar point in the open word.
struct InnerPoint {
    /// Its index in the breakdown's grammar.
    grammar: usize,
    pattern: String,
    meaning: String,
}

/// A word, or a block of words a point covers whole, as the sentence shows
/// it: its first word, and its start and length in chars.
#[derive(Clone, Copy)]
struct Block {
    word: usize,
    start: usize,
    len: usize,
}

/// A piece of the sentence: a block of words, or text between them.
enum Part {
    Block(Block),
    Text { start: usize, len: usize },
}

impl Part {
    fn start(&self) -> usize {
        match self {
            Part::Block(b) => b.start,
            Part::Text { start, .. } => *start,
        }
    }
}

/// The blocks the sentence shows, in order: each word, or block of words a
/// point covers whole ([`block_at`]).
fn blocks<'a>(
    chars: &'a [char],
    words: &'a [BreakdownWord],
    grammar: &'a [BreakdownGrammar],
) -> impl Iterator<Item = Block> + 'a {
    let mut i = 0;
    std::iter::from_fn(move || {
        let w = words.get(i)?;
        let n = block_at(chars, words, grammar, i);
        let len = words
            .get(i + n - 1)
            .map_or(w.len, |last| last.start + last.len - w.start);
        let block = Block {
            word: i,
            start: w.start,
            len,
        };
        i += n;
        Some(block)
    })
}

/// How many words, from `i`, show as one block: a grammar point that
/// covers two or more whole words in one piece, all in kana (よう|な as
/// ような, の|か as のか, に|なりました as になる). A word with kanji keeps
/// its own card, and so does an adjective before に (きれい|に). Otherwise 1.
fn block_at(
    chars: &[char],
    words: &[BreakdownWord],
    grammar: &[BreakdownGrammar],
    i: usize,
) -> usize {
    let Some(first) = words.get(i) else {
        return 1;
    };
    let kana = |w: &BreakdownWord| {
        chars
            .iter()
            .skip(w.start)
            .take(w.len)
            .all(|&c| ('\u{3041}'..='\u{309f}').contains(&c))
    };
    grammar
        .iter()
        .filter(|m| m.start == first.start && m.pieces.len() <= 1 && !is_adverb(m))
        .filter_map(|m| {
            let mut end = first.start;
            let mut n = 0;
            for w in words.get(i..).unwrap_or_default() {
                if w.start != end || !kana(w) || end >= m.start + m.len {
                    break;
                }
                end += w.len;
                n += 1;
            }
            (n >= 2 && end == m.start + m.len).then_some(n)
        })
        .max()
        .unwrap_or(1)
}

/// The expressions JMdict lists whole that the sentence shows as their
/// words (と言った, 雨が降る), one row each: the text, the headword and
/// its gloss. A row opens the expression's entry card.
#[component]
fn PhraseList(
    chars: Vec<char>,
    phrases: Vec<BreakdownWord>,
    open: Option<usize>,
    on_open: EventHandler<usize>,
) -> Element {
    if phrases.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "grammar-results",
            div { class: "section-title", "Expressions" }
            for (i, w) in phrases.into_iter().enumerate() {
                {
                    let text: String = chars.iter().skip(w.start).take(w.len).collect();
                    let head = w.entry.as_ref().map(|e| primary_headword(e).to_owned()).unwrap_or_default();
                    let gloss = w.entry.as_ref().map(dict::short_gloss).unwrap_or_default();
                    let is_open = open == Some(i);
                    rsx! {
                        div {
                            key: "{i}",
                            class: if is_open { "sentence-grammar selected" } else { "sentence-grammar" },
                            button {
                                class: "sentence-grammar-row",
                                title: if is_open { "Close" } else { "Open" },
                                onclick: move |_| on_open.call(i),
                                span { class: "sentence-grammar-text", lang: "ja", "{text}" }
                                span { class: "sentence-grammar-points",
                                    span { class: "sentence-grammar-point",
                                        span { class: "pattern", lang: "ja", "{head}" }
                                        span { class: "meaning", "{gloss}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The grammar points found, in sentence order, one row each: the text it
/// covers and each point's pattern, level and meaning. Only the selected
/// row shows its cards. A point the sentence shows as a block of its own (a
/// particle, ような) is left out, opened from the sentence, and the list
/// starts folded; the selected point shows either way.
#[component]
fn GrammarList(
    chars: Vec<char>,
    words: Vec<BreakdownWord>,
    grammar: Vec<BreakdownGrammar>,
    selected: Option<usize>,
    on_select: EventHandler<usize>,
) -> Element {
    let nav = use_navigator();
    let mut unfolded = use_signal(|| false);
    if grammar.is_empty() {
        return rsx! {
            div { class: "muted", style: "font-size: var(--text-sm);", "No grammar point found in this sentence." }
        };
    }
    let on_sentence: Vec<(usize, usize)> = blocks(&chars, &words, &grammar)
        .map(|b| (b.start, b.len))
        .collect();
    let listed = |m: &BreakdownGrammar| !on_sentence.contains(&(m.start, m.len));
    let count = grammar.iter().filter(|m| listed(m)).count();
    let unfolded_now = *unfolded.read();
    let shown: Vec<bool> = grammar
        .iter()
        .enumerate()
        .map(|(g, m)| selected == Some(g) || (unfolded_now && listed(m)))
        .collect();
    if count == 0 && selected.is_none() {
        return rsx! {};
    }
    let on_search = EventHandler::new(move |term: String| {
        search_on_open(term);
        back_on_lookup(Route::Sentence {}, "the sentence");
        nav.push(Route::Lookup {});
    });
    rsx! {
        div { class: "grammar-results",
            if count > 0 {
                button {
                    class: "sentence-grammar-fold",
                    title: if unfolded_now { "Hide" } else { "Show" },
                    onclick: move |_| unfolded.toggle(),
                    span { class: "section-title", "Grammar ({count})" }
                    span { class: if unfolded_now { "grammar-chevron open" } else { "grammar-chevron" },
                        Icon { name: IconName::ChevronDown, size: 16 }
                    }
                }
            } else {
                div { class: "section-title", "Grammar" }
            }
            for (g, m) in grammar.into_iter().enumerate().filter(|&(g, _)| shown.get(g).copied().unwrap_or(false)) {
                {
                    let text = m
                        .pieces
                        .iter()
                        .map(|&(s, n)| chars.iter().skip(s).take(n).collect::<String>())
                        .collect::<Vec<_>>()
                        .join("〜");
                    let open = selected == Some(g);
                    rsx! {
                        div {
                            key: "{g}",
                            id: "sentence-grammar-{g}",
                            class: if open { "sentence-grammar selected" } else { "sentence-grammar" },
                            button {
                                class: "sentence-grammar-row",
                                title: if open { "Close" } else { "Open" },
                                onclick: move |_| on_select.call(g),
                                span { class: "sentence-grammar-text", lang: "ja", "{text}" }
                                span { class: "sentence-grammar-points",
                                    for entry in m.entries.iter() {
                                        {
                                            // Often misread on new text: shown, but marked.
                                            let unsure = unsure_point(entry.id);
                                            rsx! {
                                                span {
                                                    key: "{entry.id}",
                                                    class: if unsure { "sentence-grammar-point unsure" } else { "sentence-grammar-point" },
                                                    span { class: "pattern-stack",
                                                        span { class: "pattern", lang: "ja", {entry.name()} }
                                                        if !entry.reading.is_empty() {
                                                            span { class: "pattern-reading", lang: "ja", "{entry.reading}" }
                                                        }
                                                        if !entry.covers.is_empty() {
                                                            span { class: "pattern-covers", lang: "ja", {entry.covers.join("・")} }
                                                        }
                                                    }
                                                    span { class: "freq-badge", "{entry.badge()}" }
                                                    if unsure {
                                                        span {
                                                            class: "unsure-badge",
                                                            title: "This reading is often wrong in sentences like this one: check the card.",
                                                            "maybe"
                                                        }
                                                    }
                                                    span { class: "meaning", "{entry.meaning}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                span { class: if open { "grammar-chevron open" } else { "grammar-chevron" },
                                    Icon { name: IconName::ChevronDown, size: 18 }
                                }
                            }
                            if open {
                                for entry in m.entries {
                                    GrammarEntryCard { key: "{entry.id}", entry, on_search: Some(on_search) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmdict_types::{PartOfSpeech, Sense};

    fn word(start: usize, len: usize, base: &str, pos: PartOfSpeech) -> BreakdownWord {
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
                senses: vec![Sense {
                    pos: vec![pos],
                    ..Sense::default()
                }],
            }),
        }
    }

    fn point(start: usize, len: usize) -> BreakdownGrammar {
        BreakdownGrammar {
            start,
            len,
            pieces: vec![(start, len)],
            entries: vec![],
        }
    }

    #[test]
    fn only_a_particle_or_a_block_opens_its_point_first() {
        // 早く|は, then the block よう|な
        let grammar = [point(0, 2), point(2, 1), point(3, 3)];
        let hayaku = word(0, 2, "早い", PartOfSpeech::Adjective);
        let wa = word(2, 1, "は", PartOfSpeech::Particle);
        let you = word(3, 2, "よう", PartOfSpeech::Noun);
        let opens = |w: &BreakdownWord, len| {
            let start = w.start;
            own_point(
                &grammar,
                w,
                Block {
                    word: 0,
                    start,
                    len,
                },
            )
        };
        assert_eq!(opens(&hayaku, 2), None);
        assert_eq!(opens(&wa, 1), Some(1));
        assert_eq!(opens(&you, 3), Some(2));
        // With no entry to show, the point opens.
        let unknown = BreakdownWord {
            entry: None,
            ..hayaku
        };
        assert_eq!(opens(&unknown, 2), Some(0));
    }

    #[test]
    fn a_kana_adjective_keeps_its_card_before_ni() {
        let adverb: crate::grammar::GrammarEntry = serde_json::from_value(serde_json::json!({
            "id": "ku-adverb", "seq": 239, "pattern": "く", "reading": "",
            "covers": [], "forms": [], "jlpt": "N4", "rank": 193,
            "meaning": "", "formation": [], "explanation": "", "notes": [],
            "related": [], "homographs": [], "examples": [], "hover": true,
            "check": "selfGraded",
        }))
        .unwrap();
        let chars: Vec<char> = "きれいに".chars().collect();
        let words = [
            word(0, 3, "きれい", PartOfSpeech::AdjectiveNa),
            word(3, 1, "に", PartOfSpeech::Particle),
        ];
        let spans = |grammar: &[BreakdownGrammar]| -> Vec<(usize, Option<usize>)> {
            blocks(&chars, &words, grammar)
                .map(|b| (b.len, own_point(grammar, &words[b.word], b)))
                .collect()
        };
        let ku = BreakdownGrammar {
            entries: vec![adverb],
            ..point(0, 4)
        };
        // きれい opens its card, に the point.
        assert_eq!(spans(&[ku]), [(3, None), (1, Some(0))]);
        // Another point over both is one block (たしかに).
        assert_eq!(spans(&[point(0, 4)]), [(4, Some(0))]);
    }
}
