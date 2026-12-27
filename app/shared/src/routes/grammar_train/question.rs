//! One question of a training session: the lesson before a new point, the
//! blank or the sentence to fill, and what the answer was worth.

use dioxus::prelude::*;

use crate::dict::{judge, judge_whole, sentence_words};
use crate::grammar::blank::{Blank, BlankVerdict, BlankWord, Slip, WordSlip};
use crate::grammar::{AnswerCheck, Example, Gaps, GrammarEntry, WordHint, hint_words, plain};
use crate::romaji::{answer_to_kana, has_japanese};
use crate::routes::lookup_grammar::{ExampleList, GrammarExplanation, Struck};
use crate::routes::review_grammar::{ProductionBack, WordHints, misused_note};

/// Where the question on screen stands. Reset for each.
#[derive(Clone, Default, PartialEq)]
struct Turn {
    /// The answer; in a blank, its romaji read as kana.
    answer: String,
    /// The answer as the blank takes it, once checked.
    fitted: String,
    verdict: Option<BlankVerdict>,
    checking: bool,
    /// A whole sentence was given in romaji, which isn't converted there.
    romaji: bool,
    formation: bool,
    /// The words hint of a whole sentence: `Some` once loaded.
    words: Option<Vec<WordHint>>,
    words_loading: bool,
    /// The answer shows.
    revealed: bool,
    /// Whether the point was known; `None` until the check or the user says.
    right: Option<bool>,
}

/// What differs, in a few words: the reference's 今日は → the answer's 今日です.
fn gaps_note(g: &Gaps) -> String {
    if g.unrelated {
        return "none of the main words".to_owned();
    }
    let mut out = Vec::new();
    if !g.missing.is_empty() {
        out.push(format!("no {}", g.missing.join("、")));
    }
    for s in &g.roles {
        out.push(format!("{} → {}", s.reference, s.answer));
    }
    for f in &g.forms {
        let what = match f.slip {
            Slip::NeedsPast => "should be past",
            Slip::NotPast => "past",
            Slip::NeedsNegative => "should be negative",
            Slip::NotNegative => "negative",
        };
        out.push(format!("{what}: {}", f.word));
    }
    out.join(" · ")
}

/// A new point: what a glance needs, the rest a tap away.
#[component]
pub(super) fn Lesson(point: GrammarEntry, example: Example, on_next: EventHandler<()>) -> Element {
    let mut full = use_signal(|| false);
    // The other examples are the questions to come.
    let taught = GrammarEntry {
        examples: vec![example.clone()],
        ..point.clone()
    };
    rsx! {
        div { class: "face",
            div { class: "word", lang: "ja", "{point.pattern}" }
            if !point.reading.is_empty() {
                div { class: "reading", lang: "ja", "{point.reading}" }
            }
            if !point.covers.is_empty() {
                div { class: "pattern-covers", lang: "ja", {point.covers.join("・")} }
            }
            div { class: "grammar-prompt-meaning", "{point.meaning}" }
        }
        div { class: "grammar-back",
            if *full.read() {
                GrammarExplanation { entry: taught }
            } else {
                Formation { lines: point.formation.clone() }
                ExampleList { examples: vec![example] }
            }
            button { class: "link",
                onclick: move |_| full.toggle(),
                if *full.read() { "Hide full explanation ▴" } else { "Full explanation ▾" }
            }
        }
        div { class: "row train-actions",
            button { class: "primary",
                onmounted: focus,
                onclick: move |_| on_next.call(()),
                "Try it"
            }
        }
    }
}

#[component]
fn Formation(lines: Vec<String>) -> Element {
    rsx! {
        ul { class: "grammar-patterns", lang: "ja",
            for (k, line) in lines.into_iter().enumerate() {
                li { key: "{k}", Struck { text: line } }
            }
        }
    }
}

/// Focuses the element, so Enter goes on without the mouse.
async fn focus(e: MountedEvent) {
    if let Err(err) = e.set_focus(true).await {
        warn!("grammar training: focus failed: {err:?}");
    }
}

/// An example with its point blanked, or its English alone (`whole`), then
/// the answer.
#[component]
pub(super) fn Question(
    point: GrammarEntry,
    example: Example,
    /// Right after the lesson: the formation shows from the start.
    easy: bool,
    /// The whole sentence is asked, from its English.
    whole: bool,
    /// (right, another example of this point next)
    on_answer: EventHandler<(bool, bool)>,
    /// Asks on another example instead, nothing counted.
    on_swap: EventHandler<()>,
) -> Element {
    let mut turn = use_signal(|| Turn {
        formation: easy,
        ..Turn::default()
    });
    let word = BlankWord::of(&example);
    let blank = word
        .as_ref()
        .map(|w| w.blank.clone())
        .or_else(|| Blank::of(&example))
        .unwrap_or_default();
    let base = {
        let (point, example, blank) = (point.clone(), example.clone(), blank.clone());
        use_resource(move || {
            let (point, example, blank) = (point.clone(), example.clone(), blank.clone());
            async move {
                // Only a point that is a word's form needs it.
                if whole
                    || !example.word.is_empty()
                    || (point.check == AnswerCheck::Forms && point.reads.is_empty())
                {
                    return None;
                }
                let words = sentence_words(&plain(&example.ja)).await.ok()?;
                blank.base_word(&point, &words)
            }
        })
    };
    let base = word
        .map(|w| w.base)
        .or_else(|| base.read().clone().flatten());

    let check = {
        let (point, example) = (point.clone(), example.clone());
        move || {
            let answer = turn.peek().answer.clone();
            if turn.peek().checking || turn.peek().revealed {
                return;
            }
            // Nothing typed: answered in the head, the user judges.
            if answer.trim().is_empty() {
                turn.with_mut(|t| t.revealed = true);
                return;
            }
            if whole && !has_japanese(&answer) {
                turn.with_mut(|t| {
                    t.romaji = true;
                    t.verdict = None;
                });
                return;
            }
            turn.with_mut(|t| t.checking = true);
            let checked = answer.clone();
            let (point, example) = (point.clone(), example.clone());
            spawn(async move {
                let (fitted, verdict) = if whole {
                    let verdict = judge_whole(&point, &example, &answer).await;
                    (answer, verdict)
                } else {
                    judge(&point, &example, &answer).await
                };
                turn.with_mut(|t| {
                    t.checking = false;
                    // Shown meanwhile: the answer was given away.
                    if t.revealed {
                        return;
                    }
                    // The same answer again: the user stands by it.
                    let again = t.verdict.as_ref() == Some(&verdict) && t.fitted == fitted;
                    let verdict = if again && verdict.can_be_kept() {
                        BlankVerdict::RightPoint
                    } else {
                        verdict
                    };
                    t.right = match verdict {
                        BlankVerdict::Right | BlankVerdict::RightPoint => Some(true),
                        BlankVerdict::Wrong(_) => Some(false),
                        _ => None,
                    };
                    t.revealed = !verdict.asks_again();
                    // What was checked, whatever was typed meanwhile.
                    if t.revealed {
                        t.answer = checked;
                    }
                    t.fitted = fitted;
                    t.verdict = Some(verdict);
                });
            });
        }
    };

    if turn.read().revealed {
        rsx! {
            Revealed { point, example, blank, whole, turn, on_answer, on_swap }
        }
    } else {
        let mut check = check;
        rsx! {
            Asking { point, example, blank, base, whole, turn, on_check: move |()| check() }
        }
    }
}

/// The question side: the sentence, the hints and the answer field.
#[component]
fn Asking(
    point: GrammarEntry,
    example: Example,
    blank: Blank,
    /// The dictionary form of the word the blank conjugates.
    base: Option<String>,
    whole: bool,
    turn: Signal<Turn>,
    on_check: EventHandler<()>,
) -> Element {
    let show_words = {
        let example = example.clone();
        move |_| {
            if turn.peek().words_loading {
                return;
            }
            turn.with_mut(|t| t.words_loading = true);
            let example = example.clone();
            spawn(async move {
                let words = match sentence_words(&plain(&example.ja)).await {
                    Ok(w) => hint_words(&w, &example),
                    Err(e) => {
                        warn!("sentence_words failed: {e}");
                        Vec::new()
                    }
                };
                turn.with_mut(|t| {
                    t.words_loading = false;
                    t.words = Some(words);
                });
            });
        }
    };

    let t = turn.read().clone();
    let shown = if t.answer.trim().is_empty() {
        "　".to_owned()
    } else {
        t.answer.clone()
    };
    let empty = t.answer.trim().is_empty();
    rsx! {
        div { class: "face grammar-prompt",
            if whole {
                div { class: "grammar-prompt-en", "{example.en}" }
            } else {
                div { class: "train-sentence", lang: "ja",
                    "{blank.before}"
                    span { class: "train-blank", "{shown}" }
                    if let Some(base) = base {
                        span { class: "train-base", "（{base}）" }
                    }
                    "{blank.after}"
                }
                div { class: "muted grammar-prompt-meaning", "{example.en}" }
            }
            div { class: "grammar-prompt-meaning", "{point.meaning}" }
        }
        if t.formation {
            Formation { lines: point.formation.clone() }
        }
        if let Some(words) = t.words.clone() {
            WordHints { words }
        }
        div { class: "grammar-answer",
            input {
                r#type: "text",
                lang: "ja",
                class: "grammar-answer-input",
                placeholder: if whole {
                    "Write the sentence"
                } else {
                    "Fill the blank"
                },
                autocomplete: "off",
                autocapitalize: "none",
                "aria-label": if whole { "Your sentence in Japanese" } else { "What goes in the blank" },
                onmounted: focus,
                // No `value`: echoing it back breaks Japanese IME
                // composition on Android (see the lookup search box).
                oninput: move |e| turn.with_mut(|t| {
                    t.romaji = false;
                    // A sentence is kept as typed: it may hold words in
                    // Latin letters.
                    t.answer = if whole {
                        e.value()
                    } else {
                        answer_to_kana(&e.value())
                    };
                }),
                onkeydown: move |e| {
                    // Enter also ends an IME composition: that one isn't
                    // a submit.
                    if e.key() == Key::Enter && !e.is_composing() {
                        e.prevent_default();
                        on_check.call(());
                    }
                },
            }
            RetryNote { turn: t.clone(), point: point.clone(), word: example.word.clone() }
            div { class: "train-links",
                if !t.formation {
                    button { class: "link",
                        onclick: move |_| turn.with_mut(|t| t.formation = true),
                        "Formation"
                    }
                }
                if whole && t.words.is_none() {
                    button { class: "link", disabled: t.words_loading,
                        onclick: show_words,
                        if t.words_loading { "Words…" } else { "Words" }
                    }
                }
                button { class: "link",
                    onclick: move |_| turn.with_mut(|t| {
                        t.revealed = true;
                        // Nothing typed: answered in the head, the user
                        // judges. Typed, it is given up.
                        t.right = (!empty).then_some(false);
                    }),
                    "Show answer"
                }
            }
            button { class: "primary",
                disabled: empty || t.checking,
                onclick: move |_| on_check.call(()),
                if t.checking { "Checking…" } else { "Check" }
                kbd { "aria-hidden": "true", "Enter" }
            }
        }
    }
}

/// Why the last answer isn't taken yet, to try again.
#[component]
fn RetryNote(
    turn: Turn,
    point: GrammarEntry,
    /// The word the blank holds besides the point; empty for most.
    word: String,
) -> Element {
    let t = turn;
    rsx! {
                if t.romaji {
                    div { class: "grammar-verdict close", role: "status",
                        "Type this one in Japanese: romaji only works in the blank."
                    }
                }
                if let Some(BlankVerdict::Close(pattern)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        "{pattern} is close, but this one practises another point. Try again."
                    }
                }
                if let Some(BlankVerdict::Misused(why, instead)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        {misused_note(&point.pattern, *why, instead.as_deref())}
                    }
                }
                if let Some(BlankVerdict::Word(slip)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        match slip {
                            WordSlip::Missing => "The blank holds ",
                            WordSlip::Other => "The sentence says it with ",
                            WordSlip::Form => "Right point, but ",
                        }
                        span { lang: "ja", "{word}" }
                        match slip {
                            WordSlip::Missing => " too: write it before the point, in the right form.",
                            WordSlip::Other => ". Use that word, or check again to keep yours.",
                            WordSlip::Form => " isn\u{2019}t in the right form before it. Fix it, or check again to keep it.",
                        }
                    }
                }
                if let Some(BlankVerdict::Stray(left)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        "The point is there, but "
                        span { lang: "ja", "{left}" }
                        " looks like a typo. Fix it, or check again to keep it."
                    }
                }
                if let Some(BlankVerdict::Slip(slip)) = &t.verdict {
                    div { class: "grammar-verdict close", role: "status",
                        "Right point, wrong form: "
                        match slip {
                            Slip::NeedsNegative => "the sentence is negative.",
                            Slip::NotNegative => "the sentence isn't negative.",
                            Slip::NeedsPast => "the sentence is in the past.",
                            Slip::NotPast => "the sentence isn't in the past.",
                        }
                        " Try again."
                    }
                }
    }
}

/// The answer side: what the answer was worth, the sentence and the point.
#[component]
fn Revealed(
    point: GrammarEntry,
    example: Example,
    blank: Blank,
    whole: bool,
    turn: Signal<Turn>,
    on_answer: EventHandler<(bool, bool)>,
    on_swap: EventHandler<()>,
) -> Element {
    let t = turn.read().clone();
    // Without its other examples: they are the questions to come.
    let bare = GrammarEntry {
        examples: Vec::new(),
        ..point.clone()
    };
    let used_note = |used: &[String], none: &str| {
        if used.is_empty() {
            none.to_owned()
        } else {
            format!("You used {}", used.join(", "))
        }
    };
    let note = match &t.verdict {
        Some(BlankVerdict::RightPoint) if !whole => {
            Some(("ok", "✓ Right, in another form".to_owned()))
        }
        Some(BlankVerdict::Right | BlankVerdict::RightPoint) => Some(("ok", "✓ Right".to_owned())),
        Some(BlankVerdict::Differs(g)) => Some(("close", format!("Still right? {}", gaps_note(g)))),
        Some(BlankVerdict::Wrong(used)) => Some((
            "miss",
            used_note(
                used,
                if whole {
                    "The point is missing"
                } else {
                    "Not this one"
                },
            ),
        )),
        Some(
            BlankVerdict::Close(_)
            | BlankVerdict::Slip(_)
            | BlankVerdict::Stray(_)
            | BlankVerdict::Misused(..)
            | BlankVerdict::Word(_)
            | BlankVerdict::Unchecked,
        )
        | None => None,
    };
    let differs = matches!(t.verdict, Some(BlankVerdict::Differs(_)));
    rsx! {
        if let Some((class, text)) = note {
            div { class: "grammar-verdict {class}", role: "status", "{text}" }
        }
        if whole {
            ProductionBack {
                point: point.clone(),
                example,
                compact: true,
                answer: t.answer.clone(),
                accepted: matches!(
                    t.verdict,
                    Some(BlankVerdict::Right | BlankVerdict::RightPoint)
                ),
            }
        } else {
            div { class: "grammar-back",
                if !t.fitted.is_empty() && t.verdict != Some(BlankVerdict::Right) {
                    div { class: "grammar-your-answer",
                        div { class: "muted", "Your answer" }
                        div { class: "jp", lang: "ja",
                            "{blank.before}"
                            span { class: "train-blank", "{t.fitted}" }
                            "{blank.after}"
                        }
                    }
                }
                ExampleList { examples: vec![example] }
            }
        }
        PointLine { point: bare }
        div { class: "row train-actions",
            div { class: "train-links",
                // The check can be wrong either way: the user has the last word.
                if let Some(right) = t.right
                    && t.verdict.is_some()
                {
                    button { class: "link",
                        onclick: move |_| turn.with_mut(|t| t.right = Some(!right)),
                        match (right, &t.verdict) {
                            (false, Some(BlankVerdict::Wrong(_))) => "I was right",
                            (false, _) => "Missed · undo",
                            (true, Some(BlankVerdict::Wrong(_))) => "Right · undo",
                            (true, _) => "Count as missed",
                        }
                    }
                }
                button { class: "link",
                    onclick: move |_| match t.right {
                        Some(right) => on_answer.call((right, true)),
                        None => on_swap.call(()),
                    },
                    "Another example"
                }
            }
            if let Some(right) = t.right {
                button { class: "primary",
                    onmounted: focus,
                    onclick: move |_| on_answer.call((right, false)),
                    "Next"
                    kbd { "aria-hidden": "true", "Enter" }
                }
            } else {
                button { class: "outline",
                    onclick: move |_| on_answer.call((false, false)),
                    "Missed it"
                }
                // Not one Enter away when the sentences differ: that is to
                // be looked at.
                if differs {
                    button { class: "primary",
                        onclick: move |_| on_answer.call((true, false)),
                        "It's right"
                    }
                } else {
                    button { class: "primary",
                        onmounted: focus,
                        onclick: move |_| on_answer.call((true, false)),
                        "Knew it"
                        kbd { "aria-hidden": "true", "Enter" }
                    }
                }
            }
        }
    }
}

/// The point in one line; a tap unfolds its explanation.
#[component]
fn PointLine(point: GrammarEntry) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        button { class: "train-point",
            "aria-expanded": *open.read(),
            onclick: move |_| open.toggle(),
            span { class: "w", lang: "ja", "{point.pattern}" }
            span { class: "g", "{point.meaning}" }
            span { "aria-hidden": "true", if *open.read() { "▴" } else { "▾" } }
        }
        if *open.read() {
            GrammarExplanation { entry: point }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_says_what_differs() {
        use crate::grammar::{FormSlip, RoleSlip};
        let g = Gaps {
            missing: vec!["日曜日".into()],
            roles: vec![RoleSlip {
                reference: "今日は".into(),
                answer: "今日が".into(),
            }],
            forms: vec![FormSlip {
                slip: Slip::NeedsPast,
                word: "でした".into(),
            }],
            unrelated: false,
        };
        assert_eq!(
            gaps_note(&g),
            "no 日曜日 · 今日は → 今日が · should be past: でした"
        );
    }
}
