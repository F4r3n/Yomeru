//! Words that two sentences have alike but for politeness: 行きます and 行く,
//! でしょう and だろう. The English seldom says which to use, so the card's
//! back doesn't mark them ([`Diff::allow_either_tone`]).

use super::Diff;
use super::compare::ignored;
use jmdict_types::Class;
use std::ops::Range;
use yomeru_api::SentenceWord;

/// The polite and plain forms no verb entry links, a longer one before
/// those it starts with. Looked for in the text: a sentence's words can hold
/// them with what follows (だから, でしょうか) or cut them (で, した), and the
/// polite and plain forms of an expression are two entries (のです, のだ).
const PAIRS: &[(&str, &str)] = &[
    ("かもしれません", "かもしれない"),
    ("かも知れません", "かも知れない"),
    ("ではありません", "ではない"),
    ("じゃありません", "じゃない"),
    ("ありませんでした", "なかった"),
    ("ありません", "ない"),
    ("なのです", "なのだ"),
    ("なんです", "なんだ"),
    ("のです", "のだ"),
    ("んです", "んだ"),
    ("そうでした", "そうだった"),
    ("そうです", "そうだ"),
    ("ようです", "ようだ"),
    ("でしょう", "だろう"),
    ("でした", "だった"),
    ("です", "だ"),
];

/// What a clause goes on with after its predicate, polite or plain.
const AFTER_CLAUSE: &[&str] = &["よ", "ね", "が", "けど", "けれど", "から", "し"];

/// A word that has a polite and a plain form.
struct Ending<'a> {
    at: Range<usize>,
    polite: bool,
    /// Polite by a です added to a form that is right without (高いです).
    desu: bool,
    /// Whether a clause can end there.
    ends: bool,
    kind: Kind<'a>,
}

enum Kind<'a> {
    /// The index of its pair in [`PAIRS`].
    Listed(usize),
    Verb(&'a SentenceWord),
}

impl Ending<'_> {
    /// Whether `self` and `other` are one word, polite in one of them only.
    fn pairs_with(&self, other: &Self) -> bool {
        // 高いです is 高い at the end of a clause, not the one of 高い本.
        let desu_goes = (!self.desu || other.ends) && (!other.desu || self.ends);
        self.polite != other.polite
            && desu_goes
            && match (&self.kind, &other.kind) {
                (Kind::Listed(x), Kind::Listed(y)) => x == y,
                (Kind::Verb(x), Kind::Verb(y)) => {
                    x.entry.sequence == y.entry.sequence && form(x).eq(form(y))
                }
                _ => false,
            }
    }
}

/// How `w` is conjugated, politeness aside.
fn form(w: &SentenceWord) -> impl Iterator<Item = &str> {
    let reasons = w.reasons.iter().flatten().map(String::as_str);
    reasons.filter(|&r| r != "polite")
}

/// A sentence with its words.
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

    /// Its words with a polite and a plain form, each right where it is.
    fn endings(&self) -> impl Iterator<Item = Ending<'a>> {
        let mut from = 0;
        self.words.iter().filter_map(move |w| {
            if w.start < from {
                return None;
            }
            let (end, polite, kind) = self.listed(w.start).unwrap_or_else(|| {
                let polite = w.reasons.iter().flatten().any(|r| r == "polite");
                (w.start + w.len, polite, Kind::Verb(w))
            });
            let with_desu = end + "です".chars().count();
            let desu = !polite
                && self.takes_desu(w, end, &kind)
                && self.goes_on(end, "です")
                && self.polite_fits(with_desu);
            let end = if desu { with_desu } else { end };
            from = end;
            let ends = self.polite_fits(end);
            (!polite || ends).then_some(Ending {
                at: w.start..end,
                polite: polite || desu,
                desu,
                ends,
                kind,
            })
        })
    }

    /// Whether the plain form from `w` to `end` is made polite by です alone:
    /// an adjective, a たい or a ない, in the present or the past.
    fn takes_desu(&self, w: &SentenceWord, end: usize, kind: &Kind<'_>) -> bool {
        let text = self.chars.get(w.start..end).unwrap_or_default();
        let closes = |s: &str| text.ends_with(&s.chars().collect::<Vec<_>>());
        (closes("い") || closes("かった"))
            && match kind {
                Kind::Listed(_) => true,
                Kind::Verb(w) => {
                    w.entry.first_classes().contains(Class::Adjective)
                        || form(w).any(|r| r == "negative" || r == "desiderative")
                }
            }
    }

    /// The form of [`PAIRS`] at `start`: its end, whether it's the polite one,
    /// and its pair.
    fn listed(&self, start: usize) -> Option<(usize, bool, Kind<'a>)> {
        PAIRS.iter().enumerate().find_map(|(k, &(polite, plain))| {
            [(polite, true), (plain, false)]
                .into_iter()
                .find_map(|(text, polite)| {
                    let end = start + text.chars().count();
                    let here =
                        self.goes_on(start, text) && (polite || self.plain_fits(text, start, end));
                    here.then_some((end, polite, Kind::Listed(k)))
                })
        })
    }

    /// Whether the text goes on with `s` at `at`.
    fn goes_on(&self, at: usize, s: &str) -> bool {
        let mut rest = self.chars.iter().skip(at);
        s.chars().all(|c| rest.next() == Some(&c))
    }

    /// Whether a clause can end at `end`, or go on with one of `more`.
    fn clause_ends(&self, end: usize, more: &[&str]) -> bool {
        let spaces = self.chars.iter().skip(end);
        let at = end + spaces.take_while(|c| c.is_whitespace()).count();
        self.chars.get(at).is_none_or(|&c| ignored(c))
            || AFTER_CLAUSE.iter().chain(more).any(|s| self.goes_on(at, s))
                && !["かも", "よう", "より", "しか"]
                    .iter()
                    .any(|s| self.goes_on(at, s))
    }

    /// Whether a polite form can end at `end`. Not before a noun or what
    /// takes a plain form (行きます時, 行きますかもしれない): a mistake to mark.
    fn polite_fits(&self, end: usize) -> bool {
        self.clause_ends(end, &["か", "ので"])
    }

    /// Whether the plain form `text` can be at `start..end`. Only the copula
    /// can be wrong there: after a verb or an adjective (高いだ), or a だ
    /// before か or ので. This also tells it from the だ of だけ.
    fn plain_fits(&self, text: &str, start: usize, end: usize) -> bool {
        if text.ends_with('だ') && !self.clause_ends(end, &[]) {
            return false;
        }
        let after_predicate = || {
            let before = self.words.iter().find(|w| w.start + w.len == start);
            before.is_some_and(|w| {
                let classes = w.entry.first_classes();
                // 勉強 is a verb too, with する, but a noun here.
                classes.contains(Class::Adjective)
                    || classes.contains(Class::Verb) && !classes.contains(Class::Noun)
            })
        };
        !matches!(text, "だ" | "だった") || !after_predicate()
    }
}

impl Diff {
    /// Takes off the marks of the words that differ only in politeness, of
    /// the sentences `a` and `b` this is the diff of, and says so in
    /// [`Diff::tone`]. Only the endings: a word out of place stays marked. Not
    /// for an answer without the grammar point, which can be the politeness
    /// itself (ます).
    #[must_use]
    pub fn allow_either_tone(
        mut self,
        a: &str,
        a_words: &[SentenceWord],
        b: &str,
        b_words: &[SentenceWord],
    ) -> Self {
        let (a, b) = (Sentence::new(a, a_words), Sentence::new(b, b_words));
        let endings: Vec<Ending<'_>> = b.endings().collect();
        let mut rest = endings.as_slice();
        for x in a.endings() {
            let found = rest.iter().position(|y| x.pairs_with(y));
            let Some((y, after)) = found.and_then(|k| rest.get(k..)?.split_first()) else {
                continue;
            };
            rest = after;
            let (p, q) = (a.chars.get(x.at.clone()), b.chars.get(y.at.clone()));
            let both = p.into_iter().flatten().zip(q.into_iter().flatten());
            let shared = both.take_while(|(c, d)| c == d).count();
            unmark(&mut self.a, x.at.start + shared..x.at.end);
            unmark(&mut self.b, y.at.start + shared..y.at.end);
            self.tone = true;
        }
        self
    }
}

fn unmark(flags: &mut [bool], range: Range<usize>) {
    if let Some(flags) = flags.get_mut(range) {
        flags.fill(false);
    }
}
