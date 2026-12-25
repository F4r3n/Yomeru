//! Whether a sentence says what its reference says, as far as its words
//! show: the reference's main words are in it, each in the same role. A
//! word's role is the particle after it (今日は, 本を) or the copula
//! (日曜日です), so the order doesn't matter. The sentences must also both be
//! in the past or not, and negative or not. Not a parse: は doesn't tell a
//! subject from an object, and a valid rewording can change every role. What
//! differs is for the user to judge, never a miss by itself.

use std::ops::Range;

use jmdict_types::PartOfSpeech as P;

use super::blank::Slip;
use super::compare::{desire_objects, leading_topic, topic_is_optional};
use super::politeness::{has_suru, is_verb, same_family};
use super::{Example, Span, plain};
use crate::platform::SentenceWord;

/// A word whose particle isn't the reference's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleSlip {
    /// The word with its particle in the reference: 今日は.
    pub reference: String,
    /// The same in the answer: 今日です; the word alone without one.
    pub answer: String,
}

/// A sentence in the past, or negative, where its reference isn't, or the
/// other way round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormSlip {
    pub slip: Slip,
    /// The word that shows it, in the sentence that has the form: 読んだ.
    pub word: String,
}

/// What an answer lacks of its reference.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gaps {
    /// The reference's main words the answer doesn't have, as the
    /// reference writes them.
    pub missing: Vec<String>,
    pub roles: Vec<RoleSlip>,
    pub forms: Vec<FormSlip>,
    /// None of the reference's main words are there, and it has several:
    /// another sentence, or a free rewording of it (1 in 20 of the Tanaka
    /// corpus's sentences with the same English), so still not a miss.
    pub unrelated: bool,
}

impl Gaps {
    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    fn count(&self) -> usize {
        self.missing.len() + self.roles.len() + self.forms.len()
    }
}

/// The particles that give a word its role, alone or joined (には). A word
/// followed by anything else (だけ, しか, a verb) has no role to compare.
const PARTICLES: [&str; 24] = [
    "は",
    "が",
    "を",
    "に",
    "へ",
    "で",
    "と",
    "から",
    "まで",
    "より",
    "も",
    "の",
    "や",
    "か",
    "には",
    "では",
    "とは",
    "へは",
    "からは",
    "までは",
    "にも",
    "でも",
    "とも",
    "への",
];

/// Verbs and nouns so common in every sentence that lacking one says
/// nothing: いる, ある, する, なる, もの, こと.
const LIGHT: [&str; 12] = [
    "いる",
    "ある",
    "する",
    "なる",
    "くる",
    "いく",
    "くれる",
    "もの",
    "こと",
    "とき",
    "ところ",
    "よう",
];

/// Endings after the verb that tell the tense.
const EXPLAINS: [&str; 13] = [
    "ですか",
    "のですか",
    "んですか",
    "でしょうか",
    "のです",
    "のだ",
    "んです",
    "んだ",
    "のでしょう",
    "だろう",
    "でしょう",
    "かもしれない",
    "かもしれません",
];

/// What follows a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// The chars of the particle or particles.
    Particle {
        start: usize,
        end: usize,
    },
    Copula {
        end: usize,
    },
    None,
}

struct Sentence<'a> {
    chars: Vec<char>,
    words: &'a [SentenceWord],
}

impl<'a> Sentence<'a> {
    fn new(text: &str, words: &'a [SentenceWord]) -> Self {
        Self {
            chars: text.chars().collect(),
            words,
        }
    }

    fn slice(&self, start: usize, end: usize) -> String {
        self.chars
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .collect()
    }

    fn surface(&self, w: &SentenceWord) -> String {
        self.slice(w.start, w.start + w.len)
    }

    /// The role of the word at `at` in the words.
    fn role(&self, at: usize) -> Role {
        let Some(w) = self.words.get(at) else {
            return Role::None;
        };
        // After a verb or an adjective, が, から, と, か join clauses.
        if inflects(w) {
            return Role::None;
        }
        let start = w.start + w.len;
        let mut end = start;
        for next in self.words.get(at + 1..).unwrap_or_default() {
            if next.start != end {
                break;
            }
            let text = self.surface(next);
            if end == start && is_copula(&text) {
                return Role::Copula {
                    end: next.start + next.len,
                };
            }
            if !PARTICLES.contains(&text.as_str()) {
                break;
            }
            end = next.start + next.len;
        }
        if end == start {
            Role::None
        } else {
            Role::Particle { start, end }
        }
    }

    /// Whether the particle at `start..end` marks the object of a wish
    /// (水が飲みたい) or of a potential (英語が話せる), which takes を or が:
    /// the first verb after it is one, with no other が or を between.
    fn either_object(&self, start: usize, end: usize) -> bool {
        let text: String = self.chars.iter().collect();
        if desire_objects(&text).contains(&start) {
            return true;
        }
        for w in self.words.iter().filter(|w| w.start >= end) {
            if has_reason(w, "potential") || w.entry.primary_reading() == "できる" {
                return true;
            }
            if inflects(w) || ["が", "を"].contains(&self.surface(w).as_str()) {
                return false;
            }
        }
        false
    }

    /// The word and its role as written: 今日は.
    fn with_role(&self, w: &SentenceWord, role: Role) -> String {
        let end = match role {
            Role::Particle { end, .. } | Role::Copula { end } => end,
            Role::None => w.start + w.len,
        };
        self.slice(w.start, end)
    }

    /// The word that puts the sentence in the past, if any: its last verb,
    /// adjective or copula (読んだ of 読んだのです). A verb inside the sentence
    /// says nothing: 食べる前に and "before I ate" are both right.
    fn past(&self) -> Option<String> {
        for w in self.words.iter().rev() {
            let text = self.surface(w);
            if has_reason(w, "past")
                || ["だった", "であった", "でしたか"]
                    .iter()
                    .any(|p| text.starts_with(p))
            {
                return Some(text);
            }
            let particle = w
                .entry
                .senses
                .first()
                .is_some_and(|s| s.pos.contains(&P::Particle));
            if !(particle || is_copula(&text) || EXPLAINS.contains(&text.as_str())) {
                return None;
            }
        }
        None
    }

    /// Whether it asks something.
    fn question(&self) -> bool {
        let end = self
            .chars
            .iter()
            .rev()
            .find(|c| !"。？?！ 　".contains(**c));
        self.chars.iter().any(|c| matches!(c, '？' | '?')) || end == Some(&'か')
    }

    /// The word that makes the sentence negative, if it is: the last of an
    /// odd number of negatives, those of "must" (行かなければならない) being
    /// two and of なきゃ none. The な of 行くな is one.
    fn negative(&self) -> Option<String> {
        let mut found = Vec::new();
        for (i, w) in self.words.iter().enumerate() {
            let text = self.surface(w);
            let must = ["なきゃ", "なくちゃ"].iter().any(|m| text.ends_with(m));
            let last = i + 1 == self.words.len();
            let before = i.checked_sub(1).and_then(|k| self.words.get(k));
            let prohibits = last
                && text == "な"
                && before.is_some_and(|b| is_verb(&b.entry) && !has_reason(b, "past"));
            if has_reason(w, "negative") && !must
                || w.entry.primary_reading() == "ない"
                || prohibits
                || ["ではな", "じゃな"].iter().any(|n| text.starts_with(n))
                // ことがない, はずはない: one entry.
                || ["がな", "はな", "もな"]
                    .iter()
                    .any(|n| text.contains(&format!("{n}い")) || text.contains(&format!("{n}かった")))
            {
                found.push(text);
            }
        }
        if found.len() % 2 == 1 {
            found.pop()
        } else {
            None
        }
    }

    /// Whether the word is one an answer should have.
    fn is_main(&self, w: &SentenceWord) -> bool {
        let Some(sense) = w.entry.senses.first() else {
            return false;
        };
        let grammar = sense.pos.iter().any(|p| {
            matches!(
                p,
                P::Particle
                    | P::Copula
                    | P::Auxiliary
                    | P::AuxiliaryVerb
                    | P::AuxiliaryAdjective
                    | P::Expression
                    | P::Conjunction
                    | P::Interjection
                    | P::Prefix
                    | P::Suffix
                    // 二匹 and 2匹: a figure isn't a word.
                    | P::Numeric
                    | P::Counter
            )
        });
        let reading = w.entry.primary_reading();
        let kana = self.surface(w).chars().all(japanese_utils::is_hiragana);
        !(grammar || LIGHT.contains(&reading) || (kana && reading.chars().count() < 2))
    }
}

/// Whether `w` is a verb or an adjective here: 会議 and 中止 are nouns, for
/// all that they take する, unless they do (中止して).
fn inflects(w: &SentenceWord) -> bool {
    let first = w.entry.senses.first();
    let is = |p: P| first.is_some_and(|s| s.pos.contains(&p));
    has_suru(w) || is(P::Adjective) || (is_verb(&w.entry) && !is(P::Noun))
}

fn has_reason(w: &SentenceWord, name: &str) -> bool {
    w.reasons
        .as_ref()
        .is_some_and(|r| r.iter().any(|r| r == name))
}

fn is_copula(text: &str) -> bool {
    // であれ, であろう: the forms of である.
    text.starts_with("であ")
        || [
            "です",
            "でした",
            "でしょう",
            "だ",
            "だった",
            "だろう",
            "ではない",
            "ではなかった",
            "じゃなかった",
            "じゃない",
            "ではありません",
            "じゃありません",
        ]
        .contains(&text)
}

/// Whether two words are the same: one entry, words of one family (食べる,
/// 召し上がる), or entries that share a spelling as written.
fn same_word(a: &Sentence<'_>, wa: &SentenceWord, b: &Sentence<'_>, wb: &SentenceWord) -> bool {
    if wa.entry.sequence == wb.entry.sequence || same_family(wa, wb) {
        return true;
    }
    let (ea, eb) = (&wa.entry, &wb.entry);
    let kanji = |s: &Sentence<'_>, w| s.surface(w).chars().any(japanese_utils::is_kanji);
    if kanji(a, wa) && kanji(b, wb) {
        ea.kanji_forms
            .iter()
            .any(|k| eb.kanji_forms.iter().any(|l| l.text == k.text))
    } else {
        ea.primary_reading() == eb.primary_reading()
    }
}

/// Whether the particles `a` and `r` can stand for each other: は and が; the
/// は of a topic for が or を (ケーキは食べた); の for the が, は or を it
/// replaces before a noun (自動車の運転, 私の買った本); へ and に; a は after
/// another particle (には). `either_object`: the word is the object
/// of a wish or a potential in one of the sentences
/// ([`Sentence::either_object`]).
fn same_particle(a: &str, r: &str, either_object: bool) -> bool {
    let case = |p: &str| -> String {
        let bare = p.strip_suffix('は').filter(|b| !b.is_empty()).unwrap_or(p);
        bare.replace('へ', "に")
    };
    let (a, r) = (case(a), case(r));
    let either = |x: &str, y: &str| (a == x && r == y) || (a == y && r == x);
    a == r
        || either("は", "が")
        || either("は", "を")
        || ["は", "が", "を"].iter().any(|p| either("の", p))
        || (either_object && either("が", "を"))
}

/// Whether the answer writes the kanji `w` opens with, in a word read
/// otherwise: 話 for 話して, 家 in 私が家 read as わがや.
fn written_in(a: &Sentence<'_>, r: &Sentence<'_>, w: &SentenceWord) -> bool {
    let stem: Vec<char> = r
        .surface(w)
        .chars()
        .take_while(|&c| japanese_utils::is_kanji(c))
        .collect();
    !stem.is_empty() && a.chars.windows(stem.len()).any(|x| x == stem.as_slice())
}

/// What `answer` lacks of `reference`. `point` is the grammar point's place
/// in the reference, in chars: its words aren't looked for (the check did),
/// and a particle that is the point must follow the same word, itself.
/// `optional_topic`: a 私は the reference starts with may go unsaid.
fn gaps(
    answer: &str,
    answer_words: &[SentenceWord],
    reference: &str,
    reference_words: &[SentenceWord],
    point: Option<Range<usize>>,
    optional_topic: bool,
) -> Gaps {
    let a = Sentence::new(answer, answer_words);
    let r = Sentence::new(reference, reference_words);
    let point = point.unwrap_or(0..0);
    let topic = leading_topic(reference)
        .filter(|_| optional_topic)
        .unwrap_or(0..0);
    let mut out = Gaps::default();
    let mut main = 0;
    for (i, w) in r.words.iter().enumerate() {
        let end = w.start + w.len;
        if !r.is_main(w) || topic.contains(&w.start) || (w.start < point.end && point.start < end) {
            continue;
        }
        main += 1;
        let role = r.role(i);
        let found: Vec<(&SentenceWord, Role)> = a
            .words
            .iter()
            .enumerate()
            .filter(|(_, x)| same_word(&a, x, &r, w))
            .map(|(k, x)| (x, a.role(k)))
            .collect();
        let Some(&(first, first_role)) = found.first() else {
            if !written_in(&a, &r, w) {
                out.missing.push(r.surface(w));
            }
            continue;
        };
        let fits = |theirs: Role| -> bool {
            match (theirs, role) {
                // The point itself, right after this word.
                (_, Role::Particle { start, end }) if point.start < end && start < point.end => {
                    let mark = r.slice(point.start.max(start), point.end.min(end));
                    matches!(theirs, Role::Particle { start, end }
                        if a.slice(start, end).contains(&mark))
                }
                (Role::None, _) | (_, Role::None) | (Role::Copula { .. }, Role::Copula { .. }) => {
                    true
                }
                (Role::Particle { start: s, end: e }, Role::Particle { start, end }) => {
                    same_particle(
                        &a.slice(s, e),
                        &r.slice(start, end),
                        a.either_object(s, e) || r.either_object(start, end),
                    )
                }
                _ => false,
            }
        };
        if !found.iter().any(|&(_, theirs)| fits(theirs)) {
            out.roles.push(RoleSlip {
                reference: r.with_role(w, role),
                answer: a.with_role(first, first_role),
            });
        }
    }
    let forms = [
        (a.past(), r.past(), Slip::NotPast, Slip::NeedsPast),
        (
            a.negative(),
            r.negative(),
            Slip::NotNegative,
            Slip::NeedsNegative,
        ),
    ];
    // くれませんか, ではないですか: a negative question asks the same politely.
    let asks = a.question() || r.question();
    for (theirs, ours, extra, lacking) in forms {
        if asks && lacking == Slip::NeedsNegative {
            continue;
        }
        let (slip, word) = match (theirs, ours) {
            (Some(word), None) => (extra, word),
            (None, Some(word)) => (lacking, word),
            _ => continue,
        };
        out.forms.push(FormSlip { slip, word });
    }
    out.unrelated = main > 1 && out.missing.len() == main;
    out
}

/// Kana that stand alone as a word: particles, the copula, the polite
/// prefixes, the ends of forms the words are cut at.
const LONE_KANA: &str = "はがをにへでともかのやよねわぞぜさなだしおごばてたんぬ";

/// The longest text looked for twice in a row, in chars.
const MAX_DOUBLED: usize = 6;

/// Words of `a` written twice in a row (をを, のためのため) where `reference`
/// doesn't: both, as one text. Each copy is whole words: いい and にこにこ are
/// one, and the でで of でできる ends inside another.
fn doubled(a: &Sentence<'_>, reference: &str) -> Option<String> {
    let edge = |i: usize| a.words.iter().any(|w| w.start == i || w.start + w.len == i);
    (1..=MAX_DOUBLED).find_map(|n| {
        a.chars.windows(2 * n).enumerate().find_map(|(i, both)| {
            let (one, two) = both.split_at(n);
            let text: String = both.iter().collect();
            let words = one
                .iter()
                .all(|&c| japanese_utils::is_hiragana(c) || japanese_utils::is_kanji(c));
            (one == two
                && words
                && [i, i + n, i + 2 * n].into_iter().all(edge)
                && !reference.contains(&text))
            .then_some(text)
        })
    })
}

/// The first kanji or katakana of `a` that no word covers and `reference`
/// lacks. Katakana is taken as written, whole: the dictionary may know a
/// part of a misspelt メアイー.
fn unknown_text(a: &Sentence<'_>, reference: &str) -> Option<String> {
    let known = |i: usize| a.words.iter().any(|w| w.start <= i && i < w.start + w.len);
    let katakana = |c: char| matches!(c, 'ァ'..='ヺ' | 'ー');
    let mut i = 0;
    while let Some(&c) = a.chars.get(i) {
        let start = i;
        i += 1;
        let kana = katakana(c);
        if !(kana || japanese_utils::is_kanji(c) && !known(start)) {
            continue;
        }
        while a.chars.get(i).is_some_and(|&d| {
            if kana {
                katakana(d)
            } else {
                japanese_utils::is_kanji(d) && !known(i)
            }
        }) {
            i += 1;
        }
        // A ー or a small kana alone draws out what is before it.
        let unknown = (start..i).any(|k| {
            !known(k)
                && a.chars
                    .get(k)
                    .is_some_and(|c| !"ーァィゥェォッ".contains(*c))
        });
        let text = a.slice(start, i);
        if unknown && !reference.contains(&text) {
            return Some(text);
        }
    }
    None
}

/// The piece of `answer` that a typing slip seems to have left, if any: a
/// kana that is no word there (のあ, もけ), words written twice (をを), kanji or katakana no word covers
/// and the reference doesn't have (a name it has is right), or the word that
/// runs into one of the reference's (京都にもあ行きました reads あ行, the kana
/// row, then きました). The grammar check only looks for its point, so it says nothing
/// of these. A slip that makes other words (の for も) isn't seen.
pub fn stray(
    answer: &str,
    answer_words: &[SentenceWord],
    reference: &str,
    reference_words: &[SentenceWord],
) -> Option<String> {
    let a = Sentence::new(answer, answer_words);
    let r = Sentence::new(reference, reference_words);
    for w in r.words {
        let word: Vec<char> = r.surface(w).chars().collect();
        // Short kana turn up inside other words.
        if word.len() < 2 || !word.iter().any(|&c| japanese_utils::is_kanji(c)) {
            continue;
        }
        let found: Vec<usize> = (0..a.chars.len())
            .filter(|&i| a.chars.get(i..i + word.len()) == Some(word.as_slice()))
            .collect();
        let starts = |i: usize| a.words.iter().any(|x| x.start == i);
        if found.iter().any(|&i| starts(i)) {
            continue;
        }
        // One kana before it, but the polite お of お名前; はみ出る and あざ笑う
        // are other words.
        let into = found.iter().find_map(|&i| {
            let before = i.checked_sub(1)?;
            let c = *a.chars.get(before)?;
            a.words.iter().find(|x| {
                x.start == before
                    && x.len > 1
                    && japanese_utils::is_hiragana(c)
                    && !['お', 'ご'].contains(&c)
            })
        });
        if let Some(x) = into {
            return Some(a.surface(x));
        }
    }
    if let Some(twice) = doubled(&a, reference) {
        return Some(twice);
    }
    if let Some(unknown) = unknown_text(&a, reference) {
        return Some(unknown);
    }
    let lone = |s: &Sentence<'_>, i: usize| {
        !s.words
            .iter()
            .any(|w| w.len > 1 && w.start <= i && i < w.start + w.len)
    };
    a.chars.iter().enumerate().find_map(|(i, &c)| {
        // A letter the romaji left.
        if c.is_ascii_alphabetic() && !r.chars.contains(&c) {
            return Some(c.to_string());
        }
        let odd = japanese_utils::is_hiragana(c)
            && !LONE_KANA.contains(c)
            // Drawn out: 食べぇ, 来ぃ.
            && !"ぁぃぅぇぉっ".contains(c)
            && lone(&a, i)
            // 劣らぬ, 踏み込まぬ: a classical negative, cut there.
            && a.chars.get(i + 1) != Some(&'ぬ')
            && !r.chars.iter().enumerate().any(|(k, &d)| d == c && lone(&r, k));
        odd.then(|| c.to_string())
    })
}

/// What `answer` lacks of the sentence of `example` it is closest to, its
/// own or one of its `also`. `words` gives a sentence's words; a sentence
/// it has none for is left out. `None` when nothing could be compared.
pub fn sentence_gaps<'w>(
    answer: &str,
    example: &Example,
    words: impl Fn(&str) -> Option<&'w [SentenceWord]>,
) -> Option<Gaps> {
    let theirs = words(answer)?;
    let reference = plain(&example.ja);
    let mut at = 0;
    let mut point = None;
    for span in &example.ja {
        let n = span.text().chars().count();
        if matches!(span, Span::Highlight { .. }) {
            point = Some(at..at + n);
        }
        at += n;
    }
    let optional = topic_is_optional(example);
    let own = words(&reference).map(|w| gaps(answer, theirs, &reference, w, point, optional));
    let others = example.also.iter().filter_map(|s| {
        // Where the point is in these isn't marked.
        Some(gaps(answer, theirs, s, words(s)?, None, optional))
    });
    own.into_iter().chain(others).min_by_key(Gaps::count)
}
