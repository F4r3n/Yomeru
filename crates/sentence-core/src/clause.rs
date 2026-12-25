//! What a sentence asks or wants after a point that joins two clauses: the
//! request of 駅に着くと電話してください. Japanese ends a sentence on its
//! main predicate, so the end is read, and nothing is said when another
//! predicate stands between (雨が降ると危ないから行かないで: the と goes with
//! 危ない).

use grammar_core::{Mood, Verdict};

use crate::*;

/// What may follow the main predicate without changing what it asks.
const ENDINGS: [&str; 12] = [
    "んです",
    "のです",
    "です",
    "んだ",
    "のだ",
    "よ",
    "ね",
    "わ",
    "ぞ",
    "さ",
    "か",
    "な",
];

/// The endings of a request, after a て-form or お + stem.
const REQUESTS: [&str; 16] = [
    "ください",
    "下さい",
    "くださいませんか",
    "くださいますか",
    "くれ",
    "くれませんか",
    "くれないか",
    "くれますか",
    "もらえませんか",
    "もらえますか",
    "もらえないか",
    "いただけませんか",
    "いただけますか",
    "いただけないでしょうか",
    "ちょうだい",
    "頂戴",
];

const INTENTIONS: [&str; 4] = ["つもりだ", "つもりです", "つもり", "つもりでいる"];

/// Words that end a clause of their own without a verb before them.
const JOINTS: [&str; 9] = [
    "だから",
    "ので",
    "なので",
    "けど",
    "けれど",
    "けれども",
    "のに",
    "なら",
    "だったら",
];

/// The verdict on an answer that uses `e` where its [`second_half`] rule
/// forbids it, if it does.
///
/// [`second_half`]: GrammarEntry::second_half
pub(crate) fn misused(
    e: &GrammarEntry,
    text: &Text<'_>,
    grammar: &[GrammarMatch],
) -> Option<Verdict> {
    let rule = e.second_half.as_ref()?;
    let conditional = e.id == PointId::ToConditional;
    let found = grammar
        .iter()
        .filter(|m| m.has(e.id) || (conditional && m.has(PointId::ToQuote)))
        .filter(|m| reads_as(e.id, text, m))
        .map(GrammarMatch::end);
    // JMdict lists になると whole, its と inside.
    let inside = text
        .words
        .iter()
        .filter(|w| conditional && text.word(w) == "になると")
        .map(Word::end);
    found.chain(inside).find_map(|end| {
        let (mood, main) = mood_after(text, end)?;
        // 伝えてください after a と, however far: it quotes.
        let quotes = conditional && says(&main.base);
        (rule.not.contains(&mood) && !quotes).then(|| Verdict::Misused {
            mood,
            instead: rule.instead.clone(),
        })
    })
}

/// Whether a match of `id` is surely that point, for those spelled as
/// another: と quotes and joins nouns, のに is also "for doing" (運ぶのに).
fn reads_as(id: PointId, text: &Text<'_>, m: &GrammarMatch) -> bool {
    let before = text.word_ending(m.start);
    let tells = |r| before.is_some_and(|w| w.reasons.contains(r));
    let class = before.map(|w| w.class);
    match id {
        // 着くと, 寒いと: not よろしくと, 行ったと, 行こうと.
        PointId::ToConditional => {
            matches!(class, Some(Class::Verb | Class::Adjective))
                && ![
                    Reason::Past,
                    Reason::Volitional,
                    Reason::Imperative,
                    Reason::Adverbial,
                    Reason::TeForm,
                ]
                .into_iter()
                .any(tells)
        }
        PointId::Noni => {
            text.slice(m.start, m.end())
                .is_some_and(|t| t.starts_with('な'))
                || text.chars.get(m.start.wrapping_sub(1)) == Some(&'な')
                || class == Some(Class::Adjective)
                || (class == Some(Class::Verb)
                    && [Reason::Past, Reason::Negative, Reason::Progressive]
                        .into_iter()
                        .any(tells))
        }
        // 成立したような|ものだから: "it's as if", and だから.
        PointId::MonoDakara => !text
            .slice(0, m.start)
            .is_some_and(|before| before.ends_with("ような")),
        _ => true,
    }
}

/// The verbs a quote's と may stand far from, beyond those right
/// after it.
fn says(base: &str) -> bool {
    rules::quote::VERBS.contains(&base)
        || ["お伝え", "伝え", "頼む", "願う", "お願い"].contains(&base)
}

/// What the main clause of the sentence holding `after` asks or wants, and
/// its predicate, when that clause starts right there; `None` for a plain
/// statement, and whenever another clause may come between.
fn mood_after<'w>(text: &Text<'w>, after: usize) -> Option<(Mood, &'w Word)> {
    let end = (after..text.chars.len())
        .find(|&i| ends_sentence(&text.chars, i))
        .unwrap_or(text.chars.len());
    let said = text.slice(after, end)?;
    if said.contains(['「', '『', '（', '(']) {
        return None;
    }
    let (mood, cut) = mood_of(text, after, end, said)?;
    // The main predicate, with what the ending was cut from.
    let main = text.words_in(after, cut).last()?;
    let between_clear = text
        .words_in(after, main.start)
        .iter()
        .all(|w| !ends_clause(text, w));
    between_clear.then_some((mood, main))
}

/// The mood of a clause ending at `end`, and where its predicate ends.
fn mood_of(text: &Text<'_>, after: usize, end: usize, said: &str) -> Option<(Mood, usize)> {
    let len = |s: &str| s.chars().count();
    let strip = |all: &[&str], s: &str| {
        all.iter()
            .filter(|e| s.ends_with(**e))
            .map(|e| len(e))
            .max()
    };
    // てくださいね, てくれよ: the particles off first, not a question's か.
    let bare = said.trim_end_matches(['よ', 'ね', 'な']);
    let at = after + len(bare);
    if let Some(n) = strip(&REQUESTS, bare)
        && at - n > after
    {
        return Some((Mood::Request, at - n));
    }
    let mut cut = end;
    let mut rest = said;
    while let Some(n) = strip(&ENDINGS, rest) {
        // The な of 行くな, the か of a question: as the rest reads.
        cut -= n;
        rest = text.slice(after, cut)?;
        if text
            .word_ending(cut)
            .is_some_and(|w| w.class == Class::Verb)
        {
            break;
        }
    }
    if let Some(n) = strip(&INTENTIONS, bare) {
        return Some((Mood::Intention, at - n));
    }
    // 行こうと思う, 行きたいと思います.
    let thinks = ["と思う", "と思います", "と思っている", "と思っています"];
    if let Some(n) = strip(&thinks, rest) {
        let w = text.word_ending(cut - n)?;
        return if w.reasons.contains(Reason::Volitional) {
            Some((Mood::Intention, cut - n))
        } else if wishes(w) {
            Some((Mood::Wish, cut - n))
        } else {
            None
        };
    }
    let w = text.word_ending(cut)?;
    let has = |r| w.reasons.contains(r);
    let mood = if has(Reason::Imperative) || has(Reason::Nasai) {
        Mood::Command
    } else if has(Reason::Volitional) && w.class == Class::Verb && w.base != "である" {
        // Not 強力であろう.
        Mood::Invitation
    } else if wishes(w) || ["ほしい", "欲しい"].iter().any(|h| rest.ends_with(h)) {
        Mood::Wish
    } else {
        // Not a bare て: 電話して asks, よく分からなくて trails off.
        return None;
    };
    Some((mood, cut))
}

/// 行きたい, 来てほしい, now: 行きたかった tells of a past wish.
fn wishes(w: &Word) -> bool {
    (w.reasons.contains(Reason::Desiderative) || w.reasons.contains(Reason::TeHoshii))
        && ![
            Reason::Past,
            Reason::Adverbial,
            Reason::TeForm,
            Reason::Conditional,
        ]
        .into_iter()
        .any(|r| w.reasons.contains(r))
}

/// Whether `w` ends a clause, or a noun's: a predicate that doesn't run on
/// to the next (電話して, 食べ, 早く do), or a word that joins.
fn ends_clause(text: &Text<'_>, w: &Word) -> bool {
    let predicate = matches!(w.class, Class::Verb | Class::Adjective);
    let runs_on = [
        Reason::TeForm,
        Reason::MasuStem,
        Reason::Adverbial,
        Reason::WithoutDoing,
        Reason::Tari,
    ]
    .into_iter()
    .any(|r| w.reasons.contains(r));
    (predicate && !runs_on)
        || text
            .slice(w.start, w.end())
            .is_some_and(|s| JOINTS.contains(&s))
}
