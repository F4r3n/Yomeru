//! A sentence cut into its clauses, and the rules read on them: what a
//! point's second half can't be (駅に着くと電話してください).
//!
//! What a clause goes with is often a matter of meaning (駅に着くと友達が
//! 待っているから急いで), and a wrong guess would call a right sentence
//! wrong. So [`Clause::head`] is set only when no other reading is left,
//! by how tightly each joint binds ([`Tie`]).

use grammar_core::{Misuse, Mood, Verdict};

use crate::*;

/// How tightly a clause goes with what follows, tightest first. A clause
/// can't stand inside a tighter one: the けど of 寒いけど駅に着くと… isn't
/// part of the と clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tie {
    /// ながら, つつ: another act of the same subject.
    Within,
    /// と, たら, ば, ので, のに: a circumstance or a condition.
    Middle,
    /// から, けど, が, し: nearly a sentence of its own.
    Outer,
    /// Before a noun or a quote's と, or joined by nothing known: any
    /// clause may stand inside.
    Open,
}

/// A clause: up to its predicate and the words joining it to the next. A
/// て-form or a stem runs on in the same clause (駅に行って待つ), but for
/// てから and ても.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clause {
    /// In chars; the end is past the joint.
    pub start: usize,
    pub end: usize,
    /// The index of its verb, adjective or noun in the words, if it was
    /// found.
    pub predicate: Option<usize>,
    /// Where the joint is, in chars: the ので of 寒いので.
    pub joint: Option<(usize, usize)>,
    /// `None` for a sentence's last clause.
    pub tie: Option<Tie>,
    /// The index of the word its が marks. `None` when it has none, or
    /// more than one.
    pub subject: Option<usize>,
    /// What a sentence's last clause asks or wants; `None` for a plain
    /// statement, and for the clauses before it.
    pub mood: Option<Mood>,
    /// The index of the clause it goes with, when that's certain.
    pub head: Option<usize>,
}

/// What joins a clause to the next, after its predicate (and だ, です).
/// The longest that fits is read.
const JOINTS: [(&str, Tie); 32] = [
    ("ながら", Tie::Within),
    ("つつ", Tie::Within),
    ("と", Tie::Middle),
    ("なら", Tie::Middle),
    ("ならば", Tie::Middle),
    ("ので", Tie::Middle),
    ("のに", Tie::Middle),
    ("ものの", Tie::Middle),
    ("くせに", Tie::Middle),
    ("くせして", Tie::Middle),
    ("癖に", Tie::Middle),
    ("とたん", Tie::Middle),
    ("とたんに", Tie::Middle),
    ("途端", Tie::Middle),
    ("途端に", Tie::Middle),
    ("から", Tie::Outer),
    ("ものだから", Tie::Outer),
    ("ものですから", Tie::Outer),
    ("もんだから", Tie::Outer),
    ("もんですから", Tie::Outer),
    ("けれども", Tie::Outer),
    ("けれど", Tie::Outer),
    ("けども", Tie::Outer),
    ("けど", Tie::Outer),
    ("が", Tie::Outer),
    ("し", Tie::Outer),
    // だから, なので of a noun: 雨だから.
    ("だから", Tie::Outer),
    ("ですから", Tie::Outer),
    ("だけど", Tie::Outer),
    ("ですけど", Tie::Outer),
    ("なので", Tie::Middle),
    ("なのに", Tie::Middle),
];

/// What may stand between a predicate and its joint.
const COPULAS: [&str; 13] = [
    "んです",
    "のです",
    "んだ",
    "のだ",
    "だった",
    "でした",
    "だろう",
    "でしょう",
    "です",
    "だ",
    "な",
    "んだった",
    "んでした",
];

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
    let clauses = clauses(text);
    found.chain(inside).find_map(|end| {
        let main = clauses.get(head_after(text, &clauses, end)?)?;
        let misused = |why| Verdict::Misused {
            why,
            instead: rule.instead.clone(),
        };
        let own = clauses.iter().find(|c| c.end == end);
        if rule.same_subject && own.is_some_and(|c| two_people(text, c, main)) {
            return Some(misused(Misuse::TwoSubjects));
        }
        let mood = main.mood?;
        // 伝えてください after a と, however far: it quotes.
        let quotes = conditional && predicate(text, main).is_some_and(|w| says(&w.base));
        (rule.not.contains(&mood) && !quotes).then(|| misused(Misuse::LeadsTo(mood)))
    })
}

fn predicate<'w>(text: &Text<'w>, c: &Clause) -> Option<&'w Word> {
    text.words.get(c.predicate?)
}

/// Words for one person, as a subject.
const PEOPLE: [&str; 42] = [
    "私",
    "わたし",
    "僕",
    "ぼく",
    "俺",
    "おれ",
    "彼",
    "彼女",
    "あなた",
    "君",
    "父",
    "母",
    "兄",
    "姉",
    "弟",
    "妹",
    "お父さん",
    "お母さん",
    "お兄さん",
    "お姉さん",
    "祖父",
    "祖母",
    "夫",
    "妻",
    "息子",
    "娘",
    "友達",
    "友人",
    "先生",
    "学生",
    "生徒",
    "子供",
    "子ども",
    "赤ちゃん",
    "さん",
    "くん",
    "ちゃん",
    "先輩",
    "後輩",
    "社長",
    "部長",
    "店員",
];

/// Whether `a` and `b` each name a person, and not the same, as the one
/// acting. Narrow on purpose: が marks more than who acts (お金がありながら,
/// 彼が好きなくせに), and 彼がいながら is "although he's there".
fn two_people(text: &Text<'_>, a: &Clause, b: &Clause) -> bool {
    let actor = |c: &Clause| {
        let p = predicate(text, c)?;
        let acts = predicative(p)
            && p.class != Class::Adjective
            && ![Reason::Potential, Reason::Desiderative, Reason::TeHoshii]
                .into_iter()
                .any(|r| p.reasons.contains(r))
            && ![
                "いる",
                "居る",
                "おる",
                "ある",
                "できる",
                "出来る",
                "分かる",
                "わかる",
                "要る",
            ]
            .contains(&p.base.as_str());
        let who = text.word(text.words.get(c.subject?)?);
        (acts && PEOPLE.contains(&who)).then_some(who)
    };
    match (actor(a), actor(b)) {
        (Some(x), Some(y)) => x != y,
        _ => false,
    }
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

/// The clause that what ends at `end` goes with: a clause, or a word that
/// opens a sentence (ところが).
fn head_after(text: &Text<'_>, clauses: &[Clause], end: usize) -> Option<usize> {
    if let Some(c) = clauses.iter().find(|c| c.end == end) {
        return c.head;
    }
    // Nothing is said of a point read where no clause ends.
    let opens = clauses
        .iter()
        .find(|c| c.start < end && end < c.end)
        .is_some_and(|c| text.words_in(c.start, end).len() == 1);
    opens
        .then(|| head(text, clauses, end, Tie::Outer))
        .flatten()
}

/// The only clause after `end` one joined by `tie` can go with; `None`
/// when there are several, and before a bracket, whose text is another's.
fn head(text: &Text<'_>, clauses: &[Clause], end: usize, tie: Tie) -> Option<usize> {
    if tie == Tie::Open {
        return None;
    }
    let mut able = clauses
        .iter()
        .enumerate()
        .skip_while(|(_, c)| c.end <= end)
        // To the sentence's last clause, the only one without a tie.
        .scan(false, |past, (i, c)| {
            let within = !*past;
            *past = c.tie.is_none();
            within.then_some((i, c))
        });
    let last = able
        .by_ref()
        .find(|(_, c)| c.tie.is_none_or(|t| t >= tie))
        .filter(|(_, c)| c.tie.is_none())?;
    let said = text.slice(end, last.1.end)?;
    (!said.contains(['「', '『', '（', '('])).then_some(last.0)
}

/// The clauses of `text`, in order.
pub(crate) fn clauses(text: &Text<'_>) -> Vec<Clause> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let end = (start..text.len())
            .find(|&i| ends_sentence(&text.chars, i))
            .unwrap_or(text.len());
        if end > start {
            sentence_clauses(text, start, end, &mut out);
        }
        start = end + 1;
    }
    let heads: Vec<_> = out
        .iter()
        .map(|c| c.tie.and_then(|tie| head(text, &out, c.end, tie)))
        .collect();
    for (c, h) in out.iter_mut().zip(heads) {
        c.head = h;
    }
    out
}

/// Adds the clauses of the sentence at `start..end`.
fn sentence_clauses(text: &Text<'_>, start: usize, end: usize, out: &mut Vec<Clause>) {
    let words = text.words_in(start, end);
    let mood = text
        .slice(start, end)
        .and_then(|said| mood_of(text, start, end, said));
    // The main predicate, with what the ending was cut from.
    let main = mood.and_then(|(_, cut)| text.words_in(start, cut).last());
    let index = |w: &Word| text.words.iter().position(|x| x.start == w.start);
    let clause = |from: usize, to: usize, predicate: Option<&Word>| Clause {
        start: from,
        end: to,
        predicate: predicate.and_then(index),
        joint: None,
        tie: None,
        subject: predicate
            .and_then(|p| subject(text, from, p.start))
            .and_then(index),
        mood: None,
        head: None,
    };
    let mut from = start;
    for w in words {
        // Inside the last joint, or in the main clause.
        if w.start < from {
            continue;
        }
        if main.is_some_and(|m| w.start >= m.start) {
            break;
        }
        let Some((to, joint, tie)) = clause_end(text, w, end) else {
            continue;
        };
        out.push(Clause {
            joint,
            tie: Some(tie),
            ..clause(from, to, Some(w))
        });
        // Past the comma after it.
        from = (to..end)
            .find(|&i| !text.chars.get(i).is_some_and(|c| CLAUSE_END.contains(*c)))
            .unwrap_or(end);
    }
    if from < end {
        let predicate = main.or_else(|| {
            text.words_in(from, end)
                .iter()
                .rfind(|w| predicative(w) || w.class == Class::Noun)
        });
        out.push(Clause {
            mood: mood.map(|(m, _)| m),
            ..clause(from, end, predicate)
        });
    } else if let Some(last) = out.last_mut() {
        // 寒いけど。: nothing follows.
        last.tie = None;
    }
}

/// A verb or an adjective, or a noun with する: 記録されている.
fn predicative(w: &Word) -> bool {
    matches!(w.class, Class::Verb | Class::Adjective)
        || (w.class == Class::Noun
            && !w.reasons.is_empty()
            && !w.reasons.contains(Reason::Nominalization))
}

/// The word が marks in `start..end`, if only one is.
fn subject<'w>(text: &Text<'w>, start: usize, end: usize) -> Option<&'w Word> {
    let mut marked = text
        .words_in(start, end)
        .iter()
        .filter(|w| w.class == Class::Particle && text.word(w) == "が")
        .filter_map(|w| text.word_ending(w.start))
        .filter(|w| w.start >= start && !predicative(w));
    marked.next().filter(|_| marked.next().is_none())
}

/// Whether the predicate `w` ends a clause in the sentence ending at
/// `end`: where, with the joint after it and how it ties.
#[allow(clippy::type_complexity)]
fn clause_end(
    text: &Text<'_>,
    w: &Word,
    end: usize,
) -> Option<(usize, Option<(usize, usize)>, Tie)> {
    let has = |r| w.reasons.contains(r);
    let at = w.end();
    // JMdict lists it whole, its と inside.
    if text.word(w) == "になると" {
        return Some((at, Some((at - 1, 1)), Tie::Middle));
    }
    if has(Reason::Conditional) || has(Reason::Tara) {
        return Some((at, None, Tie::Middle));
    }
    if has(Reason::TeForm) {
        // てもいい, てもかまわない: allowed, not "even if".
        let allows = |p| {
            ["いい", "よい", "良い", "かま", "構"]
                .iter()
                .any(|s| text.starts_at(p, s))
        };
        return ["から", "も"]
            .iter()
            .filter_map(|j| text.literal_at(at, j))
            .find(|&p| p < end && !allows(p))
            .map(|p| (p, Some((at, p - at)), Tie::Middle));
    }
    let joint = |p: usize| {
        JOINTS
            .iter()
            .filter_map(|(j, tie)| Some((text.literal_at(p, j)?, *tie)))
            .filter(|(to, _)| *to <= end)
            .max_by_key(|(to, _)| *to)
            .map(|(to, tie)| (to, Some((p, to - p)), tie))
    };
    if has(Reason::MasuStem) {
        return joint(at).filter(|(_, _, tie)| *tie == Tie::Within);
    }
    let after_copula = || {
        COPULAS
            .iter()
            .filter_map(|c| text.literal_at(at, c))
            .filter_map(joint)
            .max_by_key(|(to, _, _)| *to)
    };
    if !predicative(w) {
        // A noun's clause shows by its joint alone, and と, が or から
        // after one are particles: 雨だと, 雨なら.
        let bare = ["な", "だ", "で"].iter().any(|c| text.starts_at(at, c));
        return (!matches!(w.class, Class::Particle | Class::Auxiliary) && bare)
            .then(|| joint(at).or_else(after_copula))
            .flatten();
    }
    if [Reason::Adverbial, Reason::WithoutDoing, Reason::Tari]
        .into_iter()
        .any(has)
    {
        return None;
    }
    let (to, joint, tie) = joint(at)
        .or_else(after_copula)
        .unwrap_or((at, None, Tie::Open));
    // 遅れると言った: a quote's と.
    let quotes = joint.is_some_and(|(p, n)| n == 1 && text.starts_at(p, "と"))
        && text.word_starting(to).is_some_and(|v| says(&v.base));
    // What only ends the sentence is no joint.
    let rest = text.slice(to, end).unwrap_or_default();
    let last = tie == Tie::Open && (rest.is_empty() || ENDINGS.contains(&rest));
    (!last).then_some((to, joint, if quotes { Tie::Open } else { tie }))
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
    } else if has(Reason::Volitional) && predicative(w) && w.base != "である" {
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
