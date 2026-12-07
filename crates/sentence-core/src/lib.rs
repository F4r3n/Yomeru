//! A sentence's breakdown: its words, read by jmdict-core's lattice
//! ([`jmdict_core::segment`]), and the grammar points of `grammar.toml`
//! they make up.
//!
//! Grammar is matched on the words, not on the raw text, so a pattern
//! can't start or end in the middle of a word (ら in 彼ら isn't たち's ら).
//! Three kinds of points are found:
//!
//! - **Text** patterns (てもいい, がある, なければならない), as written or
//!   conjugated. A match starts and ends where words do, or inside a
//!   word's conjugated ending: the て of 食べても.
//! - Patterns with **slots**, `〜` in `grammar.toml` (しか〜ない,
//!   たとえ〜ても): each piece on word edges, in order, with one to
//!   [`MAX_SLOT_WORDS`] words between, within a sentence.
//! - **Conjugations** (passive, causative): read from the words'
//!   deinflection, for the points whose answer check names a form.

mod check;

use deinflect::{Reason, Reasons};
use grammar_core::{AnswerCheck, GrammarDict, GrammarEntry, Inflection};
use jmdict_core::segment::{self, Class, Word};
use std::cell::Cell;

/// The longest text pattern tried, in chars.
const MAX_PATTERN_CHARS: usize = 24;

/// The most words a slot holds.
pub const MAX_SLOT_WORDS: usize = 6;

/// How a grammar point was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    Text,
    Slots,
    Conjugation,
}

/// One grammar point found in a sentence.
#[derive(Debug, Clone)]
pub struct GrammarMatch {
    /// Position and length in chars, from the first piece to the last.
    pub start: usize,
    pub len: usize,
    /// The points spelled this way (homographs share a match).
    pub entries: Vec<GrammarEntry>,
    /// The pattern's own text as `(start, len)` pieces: ければ and ほど of
    /// 早ければ早いほど. One piece, the whole match, but for slots.
    pub pieces: Vec<(usize, usize)>,
    pub kind: MatchKind,
}

/// Whether the verb `base` (働かせる) is the causative of another
/// dictionary verb (働く): then the chars the two share.
fn lexical_causative(deinflector: &mut deinflect::Deinflector, base: &str) -> Option<usize> {
    if !(base.ends_with("せる") || base.ends_with("させる")) {
        return None;
    }
    let root = deinflector
        .run_with_reasons(base)
        .filter(|(_, r)| *r == Reasons::of(&[Reason::Causative]))
        .map(|(f, _)| f.to_owned())
        .find(|f| {
            jmdict_core::lookup(f)
                .iter()
                .any(|e| segment::classes(e).contains(&Class::Verb))
        })?;
    Some(
        base.chars()
            .zip(root.chars())
            .take_while(|(a, b)| a == b)
            .count(),
    )
}

/// Whether a godan verb's potential is the transitive partner JMdict lists
/// as a verb of its own: 片づく's 片づける "tidy up", 続く's 続ける. Listed
/// potentials (行ける, 言える) stay intransitive, like any potential.
fn lexical_potential(base: &str) -> bool {
    const ROWS: [(char, char); 9] = [
        ('う', 'え'),
        ('く', 'け'),
        ('ぐ', 'げ'),
        ('す', 'せ'),
        ('つ', 'て'),
        ('ぬ', 'ね'),
        ('ぶ', 'べ'),
        ('む', 'め'),
        ('る', 'れ'),
    ];
    let Some(last) = base.chars().last() else {
        return false;
    };
    let Some(&(_, e_row)) = ROWS.iter().find(|(u, _)| *u == last) else {
        return false;
    };
    let stem: String = base.chars().take(base.chars().count() - 1).collect();
    let verb = format!("{stem}{e_row}る");
    let verbs = |t: &str| -> Vec<&'static segment::Entry> {
        jmdict_core::lookup(t)
            .into_iter()
            .filter(|e| segment::classes(e).contains(&Class::Verb))
            .collect()
    };
    !verbs(base).into_iter().any(segment::transitive)
        && verbs(&verb).into_iter().any(segment::transitive)
}

/// The points shown inside a longer point that ends with them (see
/// `text_matches`): ます, ている, ていた, ていく, てくる, たい, ば, なさい
/// and the particles の, に, は, か.
const NESTED_SHOWN: &[&str] = &[
    "masu",
    "nasai",
    "te-iru",
    "te-ita",
    "te-iku",
    "te-kuru",
    "tai",
    "ba",
    "no-particle",
    "ni-particle",
    "wa-particle",
    "ka-particle",
    "question-ka",
];

/// Whether the と ending at `end` quotes: a verb of saying, thinking or
/// naming follows it (いいと言う, ケンと呼ぶ, 言われる too: the base is
/// 言う), maybe past adverbs, a 、 and the subject (としばしば言われる,
/// と、私はふと思った). `talk` counts 話す,
/// which may be "with" (友達と話す).
fn quotes_at(chars: &[char], words: &[Word], end: usize, talk: bool) -> bool {
    // After a verb or adjective, と can't be "with": 話す quotes too
    // (悪かったと話し), and so does any する verb or 見る right after it
    // (起こったと報道されている, あると見ていた): a report's verbs are too
    // many to list.
    let after_predicate = words.iter().any(|w| {
        w.start + w.len + 1 == end
            && matches!(w.class, Class::Verb | Class::Adjective | Class::Auxiliary)
    });
    let talk = talk || after_predicate;
    const VERBS: [&str; 40] = [
        "言う",
        "いう",
        "云う",
        "思う",
        "おもう",
        "考える",
        "答える",
        "叫ぶ",
        "書く",
        "聞く",
        "信じる",
        "感じる",
        "述べる",
        "伝える",
        "申す",
        "申し上げる",
        "呼ぶ",
        "誓う",
        "約束する",
        "尋ねる",
        "説明する",
        "報告する",
        "主張する",
        "言い張る",
        // A report's verbs (と報じた, と判断した).
        "報じる",
        "判断する",
        "概算する",
        "発表する",
        "指摘する",
        "強調する",
        "批判する",
        "推定する",
        "予想する",
        "予測する",
        "推測する",
        "確定する",
        "決定する",
        "確認する",
        "否定する",
        "語る",
    ];
    let verb_at = |at: usize| {
        words.iter().any(|w| {
            // 主張している reads as the noun 主張 and its する.
            let base = if w.reasons.contains(Reason::SuruStem) && !w.base.ends_with("する") {
                format!("{}する", w.base)
            } else {
                w.base.clone()
            };
            w.start == at
                && (VERBS.contains(&base.as_str())
                    || (talk && base == "話す")
                    || (at == end
                        && w.class == Class::Verb
                        && ((after_predicate
                            && (w.reasons.contains(Reason::SuruStem) || w.base == "見る"))
                            // 乗員と見られる "taken to be": 見る's passive.
                            || (w.base == "見る" && w.reasons.contains(Reason::Passive)))))
        }) || {
            // A verb's stem ending its clause: と考え、, と思い、.
            words.iter().any(|w| {
                w.start == at
                    && (["考え", "思い", "述べ"].contains(&w.base.as_str())
                        || (talk && w.base == "話し"))
                    && chars.get(at + w.len) == Some(&'、')
            })
        }
    };
    end > 0 && chars.get(end - 1) == Some(&'と') && {
        // The verb may come past adverbs, a 、 and the subject:
        // としばしば言われる, と、私はふと思った.
        let mut at = end;
        let mut steps = 0;
        loop {
            if verb_at(at) {
                break true;
            }
            steps += 1;
            if steps > 5 {
                break false;
            }
            if chars.get(at) == Some(&'、') {
                at += 1;
                continue;
            }
            // とも報告した: "also" between the quote and its verb.
            if at == end && chars.get(at) == Some(&'も') {
                at += 1;
                continue;
            }
            let Some(w) = words.iter().find(|w| w.start == at && w.len > 0) else {
                break false;
            };
            let next = words.iter().find(|n| n.start == at + w.len);
            let subject = matches!(w.class, Class::Noun | Class::Unknown)
                && next.is_some_and(|n| {
                    n.class == Class::Particle && ["は", "が", "も"].contains(&n.base.as_str())
                });
            // Where it was said: と本記事で主張する (a noun's run, then で).
            let place = matches!(w.class, Class::Noun | Class::Unknown | Class::Prefix)
                && next.is_some_and(|n| {
                    matches!(n.class, Class::Noun | Class::Unknown)
                        || (n.class == Class::Particle && n.base == "で")
                });
            if w.class == Class::Adverb
                || (place && next.is_some_and(|n| n.class != Class::Particle))
            {
                at += w.len;
            } else if place {
                at += w.len + next.map_or(0, |n| n.len);
            } else if subject {
                at += w.len + next.map_or(0, |n| n.len);
            } else {
                break false;
            }
        }
    }
}

/// Readings of a point the words around it rule out:
/// - the particle に of an adverb a point already reads (自由|に),
/// - ように "so that" after a past verb (言ったように "as") or どの, この
///   (どのように "how"),
/// - あまり〜ない with no negative after it in the clause (喜びのあまり,
///   あんまりご無沙汰して: "too much"). Not every 〜ない point: なかなか
///   面白い, いいえ、少しも stand without one,
/// - と "and"/"with" where the と quotes (ケンと呼ぶ),
/// - かも, 何も or あれ inside a longer word (あたかも, 何もかも,
///   あれば).
fn drop_misreads(text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
    let adverbs: Vec<(usize, usize)> = grammar
        .iter()
        .filter(|m| m.entries.iter().any(|e| e.id == "ku-adverb"))
        .map(|m| (m.start, m.len))
        .collect();
    let negative_after = |from: usize| {
        let rest: String = text
            .chars
            .iter()
            .skip(from)
            .take_while(|c| !"、。，．！？!?".contains(**c))
            .collect();
        rest.contains("ない")
            || rest.contains("ません")
            || rest.contains("なかった")
            || rest.contains('ず')
            || rest.contains("ぬ")
    };
    for m in grammar.iter_mut() {
        if m.kind != MatchKind::Text {
            continue;
        }
        let head = head_before(&text.chars, words, m.start);
        let end = m.start + m.len;
        let matched: String = text.chars.iter().skip(m.start).take(m.len).collect();
        // Where a と quotes, it isn't "and" or "with" too.
        if m.entries.iter().any(|e| e.quote) {
            m.entries.retain(|e| e.quote);
        }
        m.entries.retain(|e| match e.id.as_str() {
            "ni-particle" => !adverbs.iter().any(|&(s, l)| s <= m.start && end <= s + l),
            "you-ni-purpose" => !match &head {
                Head::Word(w, _, _, _) => {
                    w.reasons.contains(Reason::Past)
                        || (w.class == Class::Prenominal && w.base.ends_with('の'))
                }
                _ => false,
            },
            "amari-nai" => matched.contains("ない") || negative_after(end),
            "kamoshirenai" | "ka-mo-question-words" => !words.iter().any(|w| {
                let w_end = w.start + w.len;
                (w.start < m.start && m.start < w_end) || (w.start < end && end < w_end)
            }),
            // あれ of あれば, a verb's form; not その of そのよう.
            "ko-so-a-do" => !words
                .iter()
                .any(|w| !w.reasons.is_empty() && w.start <= m.start && end <= w.start + w.len),
            _ => true,
        });
    }
    grammar.retain(|m| !m.entries.is_empty());
}

/// The most chars after a phrase read along when splitting it.
const MAX_PHRASE_CONTEXT: usize = 12;

/// `words` with each phrase ([`Word::phrase`]) replaced by its words, and
/// the phrases split. `hand` is the sentence as the hand costs read it
/// ([`segment::segment_with`]): a word [`segment`] keeps whole that is
/// itself several words (のせいで, やってみる) shows the hand words in it.
fn split_phrases(chars: &[char], words: Vec<Word>, hand: &[Word]) -> (Vec<Word>, Vec<Word>) {
    let mut out = Vec::with_capacity(words.len());
    let mut phrases = Vec::new();
    for w in words {
        let surface: String = chars.iter().skip(w.start).take(w.len).collect();
        // What follows, to the end of the clause.
        let after: String = chars
            .iter()
            .skip(w.start + w.len)
            .take(MAX_PHRASE_CONTEXT)
            .take_while(|&&c| !matches!(c, '、' | '。' | '，' | '．' | '！' | '？'))
            .collect();
        // A conjugated phrase keeps its conjugation on its last word: 気が
        // して isn't 気|が|して with the particle して.
        let split = if w.phrase {
            segment::split_phrase(&surface, &after).map(|parts| {
                parts
                    .into_iter()
                    .map(|p| Word {
                        start: w.start + p.start,
                        ..p
                    })
                    .collect()
            })
        } else {
            hand_words(&w, hand)
        };
        let split = split.filter(|parts: &Vec<Word>| {
            w.reasons.is_empty() || parts.last().is_some_and(|p| p.reasons == w.reasons)
        });
        match split {
            Some(parts) => {
                out.extend(parts);
                phrases.push(w);
            }
            None => out.push(w),
        }
    }
    (out, phrases)
}

/// The hand words tiling `w` when they are two or more dictionary words
/// and `w`'s dictionary form is several words too (a JMdict expression, or
/// split by the hand costs): の|せい|で in のせいで,
/// やって|みろ in やってみろ, but not 話して|いる in 話している (話す is
/// one word).
fn hand_words(w: &Word, hand: &[Word]) -> Option<Vec<Word>> {
    let end = w.start + w.len;
    let first = hand.iter().position(|h| h.start == w.start)?;
    let mut parts = Vec::new();
    for h in hand.get(first..)? {
        if h.start >= end {
            break;
        }
        parts.push(h.clone());
    }
    let tiles = parts.last().is_some_and(|h| h.start + h.len == end);
    (tiles
        && parts.len() >= 2
        && parts.iter().all(|h| h.entry.is_some())
        && (w
            .entry
            .is_some_and(|e| segment::classes(e).contains(&Class::Expression))
            || segment::segment_with(&w.base, &segment::Costs::default()).len() >= 2))
        .then_some(parts)
}

/// The names ([`Reason::name`]) of `reasons`, in the order of
/// [`Reason::ALL`]: what a client shows of how a word is conjugated.
pub fn reason_names(reasons: Reasons) -> Vec<&'static str> {
    reasons.iter().map(Reason::name).collect()
}

/// A sentence read into words and grammar.
pub struct Breakdown {
    /// A phrase JMdict lists whole (と言った, 雨が降る) shows as its
    /// words: と|言った.
    pub words: Vec<Word>,
    /// Ordered by start, longer first.
    pub grammar: Vec<GrammarMatch>,
    /// The phrases split in `words`, as the expressions read: their
    /// entries, a learner's to open.
    pub phrases: Vec<Word>,
}

/// The grammar dictionary with what the matching needs indexed: its slot
/// patterns and its conjugation points. Build once, analyze many.
pub struct Analyzer<'a> {
    dict: &'a GrammarDict,
    /// The pieces of each key with a `〜`, and the entries it spells.
    slots: Vec<(Vec<String>, Vec<GrammarEntry>)>,
    inflections: Vec<(Inflection, GrammarEntry)>,
    /// The points read off a word's form (`reads`): the く adverb, the さ
    /// noun.
    reads: Vec<(Reasons, GrammarEntry)>,
}

impl<'a> Analyzer<'a> {
    pub fn new(dict: &'a GrammarDict) -> Self {
        let mut slots: Vec<(String, Vec<String>, Vec<GrammarEntry>)> = Vec::new();
        let mut inflections = Vec::new();
        let mut reads = Vec::new();
        for e in dict.entries() {
            let r = e.read_reasons();
            if !r.is_empty() {
                reads.push((r, e.clone()));
            }
            if let AnswerCheck::Inflection { forms } = &e.check {
                inflections.extend(forms.iter().map(|&f| (f, e.clone())));
            }
            for key in e.keys() {
                // お〜 / ご〜 take a verb stem or a noun, which the
                // dictionary's own honorific match checks.
                if !key.contains('〜') || key.starts_with("お〜") || key.starts_with("ご〜") {
                    continue;
                }
                match slots.iter_mut().find(|(k, _, _)| k == key) {
                    Some((_, _, entries)) => {
                        if !entries.iter().any(|x| x.id == e.id) {
                            entries.push(e.clone());
                        }
                    }
                    None => {
                        let pieces = key
                            .split('〜')
                            .filter(|p| !p.is_empty())
                            .map(str::to_owned)
                            .collect();
                        slots.push((key.to_owned(), pieces, vec![e.clone()]));
                    }
                }
            }
        }
        Self {
            dict,
            slots: slots.into_iter().map(|(_, p, e)| (p, e)).collect(),
            inflections,
            reads,
        }
    }

    /// The words of `sentence` and the grammar they make up.
    pub fn analyze(&self, sentence: &str) -> Breakdown {
        let chars: Vec<char> = sentence.chars().collect();
        // The grammar is read on the words a learner sees: a phrase JMdict
        // lists whole (家を出る) split, so its particle is a point too.
        let hand = segment::segment_with(sentence, &segment::Costs::default());
        let (words, phrases) = split_phrases(&chars, segment::segment(sentence), &hand);
        let text = Text::new(sentence, &words);
        let mut grammar = self.text_matches(&text, &words);
        // A verb form inside a conjugated word is what the word's
        // conjugation says, not what its text spells: 開催された is
        // passive, though れた also spells potential's ending.
        for m in &mut grammar {
            let in_conjugated = words.iter().any(|w| {
                w.entry.is_some()
                    && !w.reasons.is_empty()
                    && w.start <= m.start
                    && m.start + m.len <= w.start + w.len
            });
            if in_conjugated {
                m.entries
                    .retain(|e| !matches!(e.check, AnswerCheck::Inflection { .. }));
            }
        }
        grammar.retain(|m| !m.entries.is_empty());
        // A conjugation the text matching already found (させられた as
        // causative-passive's pattern) isn't shown twice.
        let mut conjugations = self.conjugation_matches(&text.chars, &words);
        conjugations.retain(|c| {
            !grammar.iter().any(|m| {
                c.start < m.start + m.len
                    && m.start < c.start + c.len
                    && c.entries
                        .iter()
                        .any(|e| m.entries.iter().any(|x| x.id == e.id))
            })
        });
        // A point spelled as written holds its command, volitional or
        // potential form: the しろ of 雨にしろ, the ろう of てやろう, the
        // いけない of てはいけない aren't points of their own. But てくれ
        // is てくれる as a command: its くれ shows (話してくれ).
        conjugations.retain(|c| {
            let fixed = c.entries.iter().all(|e| {
                matches!(&e.check, AnswerCheck::Inflection { forms }
                    if forms.iter().all(|f| matches!(f, Inflection::Imperative | Inflection::Volitional | Inflection::Potential)))
            });
            !fixed || !grammar.iter().any(|m| {
                m.start <= c.start
                    && c.start + c.len <= m.start + m.len
                    && (m.start, m.len) != (c.start, c.len)
                    && {
                        let t: String = text.chars.iter().skip(m.start).take(m.len).collect();
                        !t.ends_with("くれ") && self.dict
                            .lookup(&t)
                            .iter()
                            .any(|e| m.entries.iter().any(|x| x.id == e.id))
                    }
            })
        });
        grammar.extend(conjugations);
        // A point read off a word's form is found that way only: its
        // pattern (く) also matches as a verb's ending (負けた as 負く).
        for m in &mut grammar {
            m.entries.retain(|e| e.reads.is_empty());
        }
        grammar.retain(|m| !m.entries.is_empty());
        // A word that is a point of its own (まったく) isn't also read
        // off its form, nor a て a longer point holds (てあげる, くて).
        let reads: Vec<GrammarMatch> = self
            .read_matches(&text.chars, &words)
            .into_iter()
            .filter(|r| {
                !grammar.iter().any(|m| {
                    (m.start, m.len) == (r.start, r.len)
                        || (r.len == 1 && m.start <= r.start && r.start < m.start + m.len)
                })
            })
            .collect();
        grammar.extend(reads);
        drop_misreads(&text, &words, &mut grammar);
        self.unask_invitations(&text, &words, &mut grammar);
        self.ask_not(&text.chars, &mut grammar);
        self.try_to(&text, &words, &mut grammar);
        self.copula(&text, &words, &mut grammar);
        self.time_words(&text, &words, &mut grammar);
        self.drop_strays(&text, &words, &mut grammar);
        let mut slots = self.slot_matches(&text);
        for m in &mut slots {
            // No slot on the は of には or では (私には, 交渉では).
            if m.pieces.iter().any(|&(s, _)| {
                s > 0
                    && text
                        .chars
                        .get(s - 1)
                        .is_some_and(|c| ['に', 'で'].contains(c))
                    && !text.word_start(s)
            }) {
                m.entries.clear();
            }
            let head = head_before(&text.chars, &words, m.start);
            m.entries
                .retain(|e| e.after.is_empty() || e.after.iter().any(|k| head.is(k)));
            // A verb (or a する noun with its する) right after を takes it
            // as its object: モックを推奨するロンドン学派とし isn't を〜とする.
            if let Some(&(s, n)) = m.pieces.first()
                && text.chars.get(s + n - 1) == Some(&'を')
                && words
                    .iter()
                    .find(|w| w.start == s + n)
                    .is_some_and(|w| w.class == Class::Verb || w.reasons.contains(Reason::SuruStem))
            {
                m.entries.clear();
            }
            // After a bare topic は, a が right after a verb or adjective
            // joins two clauses, "but": 妻はいないとしてきたが、… isn't は〜が
            // (ことは〜が's が is that "but", 行くことは行くが).
            if m.pieces
                .first()
                .is_some_and(|&(s, n)| n == 1 && text.chars.get(s) == Some(&'は'))
                && m.pieces.iter().any(|&(s, n)| {
                    n == 1
                        && text.chars.get(s) == Some(&'が')
                        // Or a copula's ending (そうだが, のですが).
                        && (head_before(&text.chars, &words, s).is("predicate")
                            || s > 0
                                && ['だ', 'す'].contains(text.chars.get(s - 1).unwrap_or(&' '))
                                && words.iter().any(|w| w.start + w.len == s && w.len >= 2))
                })
            {
                m.entries.clear();
            }
        }
        // として〜ない "not even one" counts one of something first (一人
        // として, 誰一人として): not として "as" (証拠が無いとして).
        for m in &mut slots {
            if m.entries.iter().all(|e| e.id == "to-shite-nai")
                && !words
                    .iter()
                    .rfind(|w| w.start + w.len <= m.start)
                    .is_some_and(|w| {
                        text.slice(w.start, w.start + w.len)
                            .is_some_and(|t| t.contains('一'))
                    })
                && !text
                    .slice(m.start, m.start + m.len)
                    .is_some_and(|t| t.starts_with('一') || t.contains("一つ"))
            {
                m.entries.clear();
            }
        }
        slots.retain(|m| !m.entries.is_empty());
        // まだ inside まだ〜ていない is that point's; with another negative
        // later in its clause it is "not yet" too (まだ…したことがない).
        let not_yet = self.dict.by_id("mada-te-inai");
        grammar.retain_mut(|m| {
            if !m.entries.iter().all(|e| e.id == "mada") {
                return true;
            }
            if slots
                .iter()
                .any(|s| s.start == m.start && s.entries.iter().any(|e| e.id == "mada-te-inai"))
            {
                return false;
            }
            let clause: String = text
                .chars
                .iter()
                .skip(m.start + m.len)
                .take_while(|c| !"、。，．！？!?".contains(**c))
                .collect();
            if (clause.contains("ない") || clause.contains("ません"))
                && let Some(e) = &not_yet
            {
                m.entries = vec![e.clone()];
            }
            true
        });
        grammar.extend(slots);
        grammar.sort_by_key(|m| (m.start, std::cmp::Reverse(m.len)));
        Breakdown {
            words,
            grammar,
            phrases,
        }
    }

    /// ませんか invites only to do something one chooses to: on a verb of
    /// receiving or a potential (いただけませんか, もらえませんか: a
    /// request) or one nobody chooses (ありませんか, わかりませんか: a
    /// question), it is ます's negative and a question か; so it is after
    /// ている (知っていませんか: "don't you know?").
    fn unask_invitations(&self, text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
        const NOT_CHOSEN: [&str; 14] = [
            "いただける",
            "頂ける",
            "もらえる",
            "貰える",
            "くれる",
            "くださる",
            "下さる",
            "ある",
            "いる",
            "できる",
            "わかる",
            "分かる",
            "見える",
            "聞こえる",
        ];
        let mut added = Vec::new();
        for m in grammar.iter_mut() {
            if !m.entries.iter().any(|e| e.id == "masen-ka") || m.len != 4 {
                continue;
            }
            let verb = words
                .iter()
                .find(|w| w.start < m.start && m.start + 3 == w.start + w.len);
            // ていませんか asks whether something is so (知っていませんか).
            let state =
                m.start >= 2 && matches!(text.slice(m.start - 2, m.start), Some("てい" | "でい"));
            if !state
                && !verb.is_some_and(|w| {
                    w.reasons.contains(Reason::Potential) || NOT_CHOSEN.contains(&w.base.as_str())
                })
            {
                continue;
            }
            m.entries.retain(|e| e.id != "masen-ka");
            let entries = |ids: &[&str]| -> Vec<GrammarEntry> {
                ids.iter().filter_map(|id| self.dict.by_id(id)).collect()
            };
            for (start, len, ids) in [
                (m.start, 3, &["masu"][..]),
                (m.start + 3, 1, &["ka-particle", "question-ka"][..]),
            ] {
                added.push(GrammarMatch {
                    start,
                    len,
                    entries: entries(ids),
                    pieces: vec![(start, len)],
                    kind: MatchKind::Text,
                });
            }
        }
        grammar.retain(|m| !m.entries.is_empty());
        grammar.extend(added.into_iter().filter(|m| !m.entries.is_empty()));
    }

    /// とする after a volitional is ようとする "try to" (放そうとしなかった),
    /// or ようとしない "won't" when negative (聞こうとしない), which takes
    /// in the volitional's う; and と思う after one is ようと思う "intend
    /// to" (入ろうと思います). Neither とする "suppose" nor
    /// うと "whether or not" is there. And とする inside a word is that
    /// word's (ちょっとした, 必要とする).
    fn try_to(&self, text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
        let (try_to, wont, mean_to) = (
            self.dict.by_id("you-to-suru"),
            self.dict.by_id("you-to-shinai"),
            self.dict.by_id("you-to-omou"),
        );
        let mut taken = Vec::new();
        for m in grammar.iter_mut() {
            let think = m.entries.iter().any(|e| e.id == "to-omou");
            if !think && !m.entries.iter().any(|e| e.id == "to-suru") {
                continue;
            }
            let volitional = words.iter().any(|w| {
                w.start + w.len == m.start
                    && w.reasons.contains(Reason::Volitional)
                    && text.chars.get(m.start - 1) == Some(&'う')
            });
            let negative = text
                .slice(m.start, m.start + m.len)
                .unwrap_or_default()
                .starts_with("としな");
            let read = if think {
                &mean_to
            } else if negative {
                &wont
            } else {
                &try_to
            };
            if volitional && let Some(e) = read {
                m.entries = vec![e.clone()];
                m.start -= 1;
                m.len += 1;
                m.pieces = vec![(m.start, m.len)];
                taken.push((m.start, m.len));
            } else if !think && !text.word_start(m.start) {
                m.entries.retain(|e| e.id != "to-suru");
            }
        }
        grammar.retain(|m| {
            !m.entries.is_empty()
                && !(m.entries.iter().all(|e| e.id == "you-ga")
                    && taken
                        .iter()
                        .any(|&(s, l)| s <= m.start && m.start + m.len <= s + l))
        });
    }

    /// Readings of the copula the matcher can't tell by spelling:
    /// - そうです opening a sentence is そう + です "that's right", not
    ///   hearsay, which follows what was heard (雨だそうです);
    /// - で after a な adjective, before a comma, is its て form "is …,
    ///   and" (内気で、…), not the particle; after a noun too, when the
    ///   clause's topic (は, のは) is what it names (船体は約60mで、,
    ///   死亡したのは男性で、): no other particle on the way;
    /// - じゃない ending a sentence after an adjective or verb, or before
    ///   ？, is じゃないか "isn't it?" (格好いいじゃない), not "is not".
    fn copula(&self, text: &Text<'_>, words: &[Word], grammar: &mut [GrammarMatch]) {
        let (desu, join, isnt) = (
            self.dict.by_id("desu"),
            self.dict.by_id("te-form-sequence"),
            self.dict.by_id("ja-nai-ka"),
        );
        let ends_sentence = |at: usize| {
            text.chars
                .get(at)
                .is_none_or(|c| "。！？!?」…".contains(*c))
        };
        for m in grammar.iter_mut() {
            let only = |id: &str| m.entries.iter().all(|e| e.id == id);
            if only("sou-da-hearsay")
                && matches!(head_before(&text.chars, words, m.start), Head::Nothing)
                && text.slice(m.start, m.start + m.len) == Some("そうです")
                && let Some(e) = &desu
            {
                m.entries = vec![e.clone()];
                m.start += 2;
                m.len = 2;
                m.pieces = vec![(m.start, m.len)];
            } else if only("desu")
                && text.slice(m.start, m.start + m.len) == Some("じゃない")
                && ends_sentence(m.start + m.len)
                && (text
                    .chars
                    .get(m.start + m.len)
                    .is_some_and(|c| "？?".contains(*c))
                    || words.iter().any(|w| {
                        w.start + w.len == m.start
                            && matches!(w.class, Class::Adjective | Class::Verb)
                    }))
                && let Some(e) = &isnt
            {
                m.entries = vec![e.clone()];
            } else if only("de-particle")
                && m.len == 1
                && text.chars.get(m.start + 1) == Some(&'、')
                && (words.iter().any(|w| {
                    w.start + w.len == m.start
                        && w.reasons.is_empty()
                        && w.entry
                            .is_some_and(|e| segment::classes(e).contains(&Class::NaAdjective))
                }) || topic_names(&text.chars, words, m.start))
                && let Some(e) = &join
            {
                m.entries = vec![e.clone()];
                m.kind = MatchKind::Conjugation;
            }
        }
    }

    /// The time words written alike, told apart by what they follow:
    /// - 頃 after a time or an amount is ごろ "around" (三時頃), else ころ
    ///   "the time when" (若い頃, その頃);
    /// - 間 after an amount is the counter かん (数ヶ月間), not "for";
    /// - 後 after an amount or an event noun is 〜後 "after" (三日後に,
    ///   到着後, 数日後), not あと "X more", which goes before a number.
    fn time_words(&self, text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
        const TIMES: [&str; 18] = [
            "春", "夏", "秋", "冬", "朝", "昼", "夜", "夕方", "今", "何時", "来週", "先週", "来月",
            "先月", "来年", "去年", "今年", "週末",
        ];
        let numeral = |c: char| c.is_numeric() || "一二三四五六七八九十百千万数何".contains(c);
        // The word before `at`, and whether it is an amount (三日, 数ヶ月) or
        // a time (三時, 来週).
        let before = |at: usize| words.iter().find(|w| w.start + w.len == at && w.len > 0);
        let text_of =
            |w: &Word| -> String { text.chars.iter().skip(w.start).take(w.len).collect() };
        let amount = |at: usize| {
            before(at).is_some_and(|w| text_of(w).chars().next().is_some_and(numeral))
                || (at > 0 && text.chars.get(at - 1).is_some_and(|c| c.is_numeric()))
        };
        let time = |at: usize| {
            amount(at)
                || before(at).is_some_and(|w| {
                    let t = text_of(w);
                    TIMES.contains(&t.as_str()) || t.ends_with(['時', '日', '月', '年', '週', '分'])
                })
        };
        let go_after = self.dict.by_id("go-after");
        for m in grammar.iter_mut() {
            let ids: Vec<&str> = m.entries.iter().map(|e| e.id.as_str()).collect();
            let spelled = text.slice(m.start, m.start + m.len).unwrap_or_default();
            if ids.contains(&"goro") && ids.contains(&"koro") {
                let keep = if time(m.start) { "goro" } else { "koro" };
                m.entries.retain(|e| e.id == keep);
            } else if ids == ["aida"] && amount(m.start) {
                m.entries.clear();
            } else if ids.contains(&"go-after") && ids.contains(&"ato-quantity") {
                m.entries.retain(|e| e.id == "go-after");
            } else if ids == ["ta-ato-de"]
                && spelled.starts_with('後')
                // After an amount or right after a noun (卒業後に), not
                // after の (授業の後で) or a particle (さもないと後で).
                && (amount(m.start)
                    || (m.start > 0
                        && text.chars.get(m.start - 1).is_some_and(|&c| {
                            japanese_utils::is_kanji(c) || japanese_utils::is_katakana(c)
                        })))
                && let Some(e) = &go_after
            {
                m.entries = vec![e.clone()];
                m.len = 1;
                m.pieces = vec![(m.start, 1)];
            } else if ids == ["ato-quantity"]
                && amount(m.start)
                && let Some(e) = &go_after
            {
                // 数日後: only あと's spelling fit, but after an amount.
                m.entries = vec![e.clone()];
            }
        }
        grammar.retain(|m| !m.entries.is_empty());
        // 頃 ending a word the dictionary has whole (子供の頃).
        if let Some(koro) = self.dict.by_id("koro") {
            for w in words.iter().filter(|w| w.len > 1) {
                let at = w.start + w.len - 1;
                if text.chars.get(at) == Some(&'頃')
                    && !time(at)
                    && !grammar
                        .iter()
                        .any(|m| m.start <= at && at < m.start + m.len)
                {
                    grammar.push(GrammarMatch {
                        start: at,
                        len: 1,
                        entries: vec![koro.clone()],
                        pieces: vec![(at, 1)],
                        kind: MatchKind::Text,
                    });
                }
            }
        }
    }

    /// Matches the words around them rule out, each seen in real text:
    /// - a point starting inside a dictionary word that isn't conjugated:
    ///   ないと of さもないと, に行く of いくらか, さ of 難しさ, と of ええと;
    /// - よ that ends nothing (よ of よくない), つい before て/た (ついてる),
    ///   でも after a question word (何でも "anything"), ように after その,
    ///   この, あの, どの ("in that way"), を元に before 戻す ("back"),
    ///   第一 before a kanji (第一四半期), あれ、 opening a sentence ("hey"),
    ///   ことに after の (僕のことに), the く adverb after an amount (５年
    ///   近く "nearly");
    /// - ほど〜ない over ば〜ほど's ほど (急げば急ぐほど);
    /// - か after a question word is "some-" (何枚か, どちらか);
    /// - にして that isn't "only at", "in an instant" or "both" (before 、)
    ///   is にする's (席にしてください);
    /// - てよ of a request (聞いてよ) is the て-form and よ, not a command
    ///   of ている;
    /// - に〜て points (に応じて, に対して) as a finished verb ending the
    ///   sentence are the verb (招待に応じた "accepted"); a point ending
    ///   inside an unconjugated word (によろ of によろしく); 間 of XとYの間
    ///   ("between"); あげる inside another verb (持ち上げる); 真 on a word
    ///   not read ま… (真実); がする after no sense noun (彼がしたこと);
    ///   ようにする after この, その… ("in this way");
    /// - と right after a closing quote mark quotes (「…」と彼は言う).
    fn drop_strays(&self, text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
        let chars = &text.chars;
        let ends = |at: usize| {
            chars
                .get(at)
                .is_none_or(|c| "。、！？!?」』…ねなー〜っ".contains(*c))
        };
        let text_of = |w: &Word| -> String { chars.iter().skip(w.start).take(w.len).collect() };
        let before = |at: usize| words.iter().find(|w| w.start + w.len == at && w.len > 0);
        let inside_word = |at: usize| {
            words.iter().any(|w| {
                w.reasons.is_empty() && w.entry.is_some() && w.start < at && at < w.start + w.len
            })
        };
        let question = |t: &str| {
            [
                "何",
                "誰",
                "どこ",
                "何処",
                "いつ",
                "どれ",
                "どちら",
                "どっち",
                "なに",
            ]
            .contains(&t)
        };
        let ba_hodo: Vec<(usize, usize)> = grammar
            .iter()
            .filter(|m| m.entries.iter().any(|e| e.id == "ba-hodo"))
            .map(|m| (m.start, m.len))
            .collect();
        let entry = |id: &str| self.dict.by_id(id);
        let amount = |at: usize| {
            before(at).is_some_and(|w| {
                text_of(w)
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_numeric() || "一二三四五六七八九十百千万数何".contains(c))
            })
        };
        let word_at = |at: usize| words.iter().find(|w| w.start <= at && at < w.start + w.len);
        // XとYの間: the 間 of "between".
        let between = |at: usize| {
            at > 0
                && chars.get(at - 1) == Some(&'の')
                && before(at - 1)
                    .is_some_and(|w| w.start > 0 && chars.get(w.start - 1) == Some(&'と'))
        };
        const SENSES: [&str; 20] = [
            "音",
            "おと",
            "におい",
            "匂い",
            "臭い",
            "香り",
            "味",
            "気",
            "感じ",
            "声",
            "予感",
            "寒気",
            "吐き気",
            "めまい",
            "頭痛",
            "痛み",
            "揺れ",
            "響き",
            "心地",
            "感触",
        ];
        // A point that stops inside an adverb (もし of こと|も|しばしば) or
        // is half of a doubled adverb (すら of すらすら); short points only.
        // Other words often hold grammar whole (予想以上, 取りたて), so a
        // point may cross their edges.
        let across = |m: &GrammarMatch| {
            let end = m.start + m.len;
            m.kind == MatchKind::Text
                && m.len <= 3
                && !m
                    .entries
                    .iter()
                    .any(|e| e.suffix || e.prefix || !e.inside_glosses.is_empty())
                && words.iter().any(|w| {
                    let w_end = w.start + w.len;
                    w.entry.is_some()
                        && w.reasons.is_empty()
                        && w.class == Class::Adverb
                        && ((m.start < w.start && w.start < end && end < w_end)
                            || (w.start == m.start
                                && w.len % 2 == 0
                                && end == w.start + w.len / 2
                                && text.slice(w.start, end) == text.slice(end, w_end)))
                })
        };
        grammar.retain(|m| !across(m));
        // Nouns of a time or event that don't take する.
        const EVENTS: [&str; 22] = [
            "授業",
            "試合",
            "会議",
            "休み",
            "食",
            "ご飯",
            "ごはん",
            "式",
            "パーティー",
            "正月",
            "週末",
            "年末",
            "夏",
            "冬",
            "春",
            "秋",
            "朝",
            "夜",
            "時",
            "日",
            "祭り",
            "戦",
        ];
        let mut added = Vec::new();
        // The particle a dropped point opened (が of がした), to show alone.
        let mut particle: Vec<(usize, &str)> = Vec::new();
        // と right after a closing quote mark, with no point there yet.
        for (i, c) in chars.iter().enumerate() {
            if ['」', '』'].contains(c)
                && chars.get(i + 1) == Some(&'と')
                && !grammar.iter().any(|m| m.start == i + 1)
                && let Some(e) = entry("to-quote")
            {
                added.push(GrammarMatch {
                    start: i + 1,
                    len: 1,
                    entries: vec![e],
                    pieces: vec![(i + 1, 1)],
                    kind: MatchKind::Text,
                });
            }
        }
        for m in grammar.iter_mut() {
            let end = m.start + m.len;
            if m.len == 1
                && m.start > 0
                && chars
                    .get(m.start - 1)
                    .is_some_and(|c| ['」', '』'].contains(c))
                && let Some(e) = m.entries.iter().find(|e| e.id == "to-quote").cloned()
            {
                m.entries = vec![e];
                continue;
            }
            let spelled = text.slice(m.start, end).unwrap_or_default().to_owned();
            let prev = before(m.start).map(text_of).unwrap_or_default();
            let ids: Vec<String> = m.entries.iter().map(|e| e.id.clone()).collect();
            let has = |id: &str| ids.iter().any(|x| x == id);
            if has("ka-particle") && spelled == "か" && m.start > 0 {
                let counter = prev.starts_with('何') && prev.chars().count() > 1;
                let id = if counter {
                    Some("nan-counter-ka")
                } else if question(&prev) {
                    Some("ka-mo-question-words")
                } else {
                    None
                };
                if let Some(e) = id.and_then(entry) {
                    m.entries = vec![e];
                    continue;
                }
            }
            // 茶魔のです: a noun's の and です (んです needs な after a noun).
            if has("n-desu")
                && spelled.starts_with('の')
                && before(m.start).is_some_and(|w| {
                    w.reasons.is_empty()
                        && !matches!(
                            w.class,
                            Class::Verb | Class::Adjective | Class::NaAdjective | Class::Auxiliary
                        )
                })
                && let (Some(no), Some(desu)) = (entry("no-particle"), entry("desu"))
            {
                added.push(GrammarMatch {
                    start: m.start + 1,
                    len: m.len - 1,
                    entries: vec![desu],
                    pieces: vec![(m.start + 1, m.len - 1)],
                    kind: MatchKind::Text,
                });
                m.len = 1;
                m.pieces = vec![(m.start, 1)];
                m.entries = vec![no];
                continue;
            }
            // 得ようと努力した: trying to, not "even if" (that ようと is
            // followed by 、, も or まい).
            if has("you-ga")
                && spelled.ends_with('と')
                && !chars.get(end).is_some_and(|c| "、もま".contains(*c))
                && !matches!(text.slice(end, end + 3), Some("しまい" | "すまい"))
                && let Some(e) = entry("you-to-suru")
            {
                m.entries = vec![e];
                continue;
            }
            if has("ni-shite")
                && spelled == "にして"
                && chars.get(end) != Some(&'、')
                && !amount(m.start)
                && !["一瞬", "瞬時", "一夜", "一日"].contains(&prev.as_str())
                && let Some(e) = entry("ni-suru")
            {
                m.entries = vec![e];
                continue;
            }
            if (has("command-form") || has("te-iru"))
                && (spelled.ends_with("てよ") || spelled.ends_with("でよ"))
                && ends(end)
            {
                if let Some(e) = entry("te-kudasai") {
                    added.push(GrammarMatch {
                        start: end - 2,
                        len: 1,
                        entries: vec![e],
                        pieces: vec![(end - 2, 1)],
                        kind: MatchKind::Text,
                    });
                }
                m.entries.clear();
                continue;
            }
            // に応じた ending the sentence: the verb, after the particle に.
            if spelled.starts_with('に')
                && spelled.ends_with('た')
                && chars.get(end).is_none_or(|c| "。！？!?".contains(*c))
                && m.entries
                    .iter()
                    .all(|e| e.id.starts_with("ni-") && e.pattern.ends_with('て'))
            {
                if let Some(e) = entry("ni-particle") {
                    added.push(GrammarMatch {
                        start: m.start,
                        len: 1,
                        entries: vec![e],
                        pieces: vec![(m.start, 1)],
                        kind: MatchKind::Text,
                    });
                }
                m.entries.clear();
                continue;
            }
            m.entries.retain(|e| match e.id.as_str() {
                "nai-to" | "ni-iku" | "sa-particle" | "to-conditional" => !inside_word(m.start),
                "yo" => ends(end),
                "tsui" => !chars.get(end).is_some_and(|c| ['て', 'た'].contains(c)),
                "demo" => !question(&prev),
                "you-ni-purpose" | "you-ni-suru" => {
                    !(m.start >= 2
                        && ["その", "この", "あの", "どの"]
                            .contains(&text.slice(m.start - 2, m.start).unwrap_or_default()))
                }
                "wo-moto-ni" => chars.get(end) != Some(&'戻'),
                "daiichi" => {
                    spelled != "第一"
                        || !chars.get(end).is_some_and(|&c| japanese_utils::is_kanji(c))
                }
                // への, からの… end in の (not 以前からある).
                "particle-plus-no" => spelled.ends_with('の'),
                // それどころか: one word.
                "ko-so-a-do" => {
                    !(spelled == "あれ" && m.start == 0 && chars.get(end) == Some(&'、'))
                        && !word_at(m.start).is_some_and(|w| {
                            w.start == m.start
                                && w.len > m.len
                                && w.entry.is_some()
                                && w.reasons.is_empty()
                                && w.class == Class::Conjunction
                        })
                }
                "koto-ni-emotion" => !(m.start > 0 && chars.get(m.start - 1) == Some(&'の')),
                // そんなこと, このこと: the noun "thing", nothing nominalized.
                "koto-nominalizer" | "koto-wa-ga" => ![
                    "そんな",
                    "こんな",
                    "あんな",
                    "どんな",
                    "この",
                    "その",
                    "あの",
                    "どの",
                ]
                .contains(&prev.as_str()),
                // 人間だけに "only to people": だけ and に; "precisely
                // because" follows a clause or comes before 、 (静かなだけに, 店だけに、).
                "dake-ni" => {
                    chars.get(end) == Some(&'、')
                        || !before(m.start).is_some_and(|w| {
                            w.reasons.is_empty() && matches!(w.class, Class::Noun | Class::Unknown)
                        })
                }
                // それには, それにも: それ and に, not "besides".
                "soreni" => !chars.get(end).is_some_and(|c| ['は', 'も'].contains(c)),
                // 今週末に: the end of a time word; 末に "after (much)"
                // follows の or a past verb (努力の末に, 考えた末に).
                "sue-ni" => {
                    spelled.starts_with(['の', 'た'])
                        || m.start == 0
                        || matches!(chars.get(m.start - 1), Some('の' | 'た' | 'だ'))
                }
                // 腹を立てた: 立てる, not 〜たて "freshly".
                "tate" => {
                    !(spelled == "立て"
                        && chars.get(end).is_some_and(|c| "たてるまらず".contains(*c)))
                }
                // 準備をはじめた: the verb "begin".
                "wo-hajime" => {
                    let keep = !chars.get(end).is_some_and(|c| "たてまるよ".contains(*c));
                    if !keep {
                        particle.push((m.start, "wo-particle"));
                    }
                    keep
                }
                // 何でもありません: "it's nothing".
                "de-aru" => {
                    !(spelled.starts_with("でも")
                        && m.start > 0
                        && chars.get(m.start - 1) == Some(&'何'))
                }
                // 君だって "even you": the question only ends a clause.
                "datte-question" => ends(end) || chars.get(end) == Some(&'？'),
                // 堂々とした: a "-ly" word's と, not とする "assume".
                "to-suru" => !before(m.start).is_some_and(|w| w.class == Class::Adverb),
                "ku-adverb" => !amount(m.start),
                "hodo-nai" => !ba_hodo.iter().any(|&(s, l)| s < end && m.start < s + l),
                "aida" | "aida-ni" => {
                    let at = if spelled.starts_with('の') {
                        m.start + 1
                    } else {
                        m.start
                    };
                    // 一時間: the 間 of a length of time.
                    let amount_word = word_at(m.start).is_some_and(|w| {
                        w.start < m.start
                            && chars.get(w.start).is_some_and(|c| {
                                c.is_numeric() || "一二三四五六七八九十何数".contains(*c)
                            })
                    });
                    let keep = !between(at) && !amount_word;
                    if between(at) && spelled.starts_with('の') {
                        particle.push((m.start, "no-particle"));
                    }
                    keep
                }
                "ageru" => !word_at(m.start).is_some_and(|w| {
                    w.start < m.start && !["あげる", "上げる"].contains(&w.base.as_str())
                }),
                // Xの前に is "before" for an event (食事の前に, 授業の前に) and
                // "in front of" for a place or thing (映画館の前に).
                "mae-ni" => {
                    !(m.start >= 1 && chars.get(m.start - 1) == Some(&'の'))
                        || before(m.start - 1).is_some_and(|w| {
                            let t = text_of(w);
                            (w.reasons.is_empty() && w.entry.is_some_and(segment::takes_suru))
                                || EVENTS.iter().any(|e| t.ends_with(e))
                        })
                }
                // 召し上がる: one verb.
                "agaru" => {
                    !word_at(m.start).is_some_and(|w| w.start < m.start && w.base.starts_with('召'))
                }
                // といけない, てはいけない: "must not", not "can go".
                "potential-form" => {
                    !(m.start >= 2
                        && text.slice(m.start - 1, m.start + 3) == Some("いけない")
                        && matches!(chars.get(m.start - 2), Some('と' | 'は' | 'ゃ')))
                }
                "ma-prefix" => !word_at(m.start).is_some_and(|w| {
                    w.start == m.start
                        && w.entry.is_some_and(|x| {
                            x.reading_forms
                                .first()
                                .is_some_and(|r| !r.text.starts_with('ま'))
                        })
                }),
                "ga-suru" => {
                    let keep = SENSES.iter().any(|n| {
                        let k = n.chars().count();
                        m.start >= k && text.slice(m.start - k, m.start) == Some(n)
                    });
                    if !keep {
                        particle.push((m.start, "ga-particle"));
                    }
                    keep
                }
                // Running into the middle of another word (によろ of によろしく).
                "ni-yotte" => !words.iter().any(|w| {
                    w.entry.is_some() && m.start < w.start && w.start < end && end < w.start + w.len
                }),
                _ => true,
            });
        }
        grammar.retain(|m| !m.entries.is_empty());
        // The ending of a conjugated word no match shows: ます of
        // 散歩しませんか, ている of 読んでる, たい of すみたい. The dictionary
        // returns only the longest point at a place (ませんか), and a
        // longer point (にかかっている) holds these forms whole.
        const ENDINGS: [(Reason, &str, &[&str]); 5] = [
            (
                Reason::Polite,
                "masu",
                &["ませんでした", "ません", "ました", "ます"],
            ),
            (
                Reason::Progressive,
                "te-iru",
                &[
                    "ていた",
                    "でいた",
                    "ている",
                    "でいる",
                    "ていま",
                    "でいま",
                    "ていな",
                    "でいな",
                    "てた",
                    "でた",
                    "てる",
                    "でる",
                    "てい",
                    "でい",
                ],
            ),
            (
                Reason::Desiderative,
                "tai",
                &["たかった", "たくない", "たくて", "たい", "たく"],
            ),
            (
                Reason::TeIku,
                "te-iku",
                &[
                    "ていっ",
                    "て行っ",
                    "ていき",
                    "て行き",
                    "ていく",
                    "て行く",
                    "ていか",
                    "ていけ",
                    "でいっ",
                    "で行っ",
                    "でいき",
                    "で行き",
                    "でいく",
                    "で行く",
                    "でいか",
                    "でいけ",
                ],
            ),
            (
                Reason::TeKuru,
                "te-kuru",
                &[
                    "てきた",
                    "て来た",
                    "てくる",
                    "て来る",
                    "てきて",
                    "て来て",
                    "てきま",
                    "て来ま",
                    "てこな",
                    "て来な",
                    "できた",
                    "で来た",
                    "でくる",
                    "で来る",
                    "できて",
                    "で来て",
                    "できま",
                    "で来ま",
                    "でこな",
                    "で来な",
                ],
            ),
        ];
        for w in words {
            let spelled = text.slice(w.start, w.start + w.len).unwrap_or_default();
            // する's passive written apart from its noun (創設|され,
            // 立件は|されなかった): される is the passive.
            if w.base == "される"
                && text.slice(w.start, w.start + 2) == Some("され")
                && !grammar.iter().chain(added.iter()).any(|m| {
                    m.start <= w.start
                        && w.start < m.start + m.len
                        && m.entries.iter().any(|e| e.id == "passive")
                })
                && let Some(e) = entry("passive")
            {
                added.push(GrammarMatch {
                    start: w.start,
                    len: 2,
                    entries: vec![e],
                    pieces: vec![(w.start, 2)],
                    kind: MatchKind::Text,
                });
            }
            for &(reason, id, endings) in &ENDINGS {
                // ていった is ていく's: no ている in it.
                if !w.reasons.contains(reason)
                    || (reason == Reason::Progressive && w.reasons.contains(Reason::TeIku))
                {
                    continue;
                }
                let Some((byte, ending)) = endings
                    .iter()
                    .find_map(|e| spelled.rfind(e).map(|b| (b, *e)))
                else {
                    continue;
                };
                let start = w.start + spelled[..byte].chars().count();
                let len = ending.chars().count();
                // てい of たどっていった is ていく's.
                if reason == Reason::Progressive
                    && len == 2
                    && text
                        .chars
                        .get(start + len)
                        .is_some_and(|c| "っくきけこ".contains(*c))
                {
                    continue;
                }
                // ていた is ていた's own point.
                let id =
                    if id == "te-iru" && w.reasons.contains(Reason::Past) && ending.contains('た')
                    {
                        "te-ita"
                    } else {
                        id
                    };
                let kin: &[&str] = match id {
                    "masu" => &["masu", "mashou"],
                    "te-iru" | "te-ita" => &["te-iru", "te-ita"],
                    _ => &[id],
                };
                let shown = grammar.iter().chain(added.iter()).any(|m| {
                    m.start <= start
                        && start < m.start + m.len
                        && m.entries.iter().any(|e| kin.contains(&e.id.as_str()))
                });
                if !shown && let Some(e) = entry(id) {
                    added.push(GrammarMatch {
                        start,
                        len,
                        entries: vec![e],
                        pieces: vec![(start, len)],
                        kind: MatchKind::Text,
                    });
                }
            }
        }
        for (start, id) in particle {
            if !grammar.iter().any(|m| m.start == start && m.len == 1)
                && let Some(e) = entry(id)
            {
                added.push(GrammarMatch {
                    start,
                    len: 1,
                    entries: vec![e],
                    pieces: vec![(start, 1)],
                    kind: MatchKind::Text,
                });
            }
        }
        grammar.extend(added);
    }

    /// ないで ending a sentence, or before ね, よ, くれ, is a request
    /// with ください left out (忘れないでね, 干渉しないでくれ), not
    /// "without doing".
    fn ask_not(&self, chars: &[char], grammar: &mut [GrammarMatch]) {
        let Some(ask) = self.dict.by_id("naide-kudasai") else {
            return;
        };
        let ends = |at: usize| chars.get(at).is_none_or(|c| "。！？!?」』…".contains(*c));
        for m in grammar.iter_mut() {
            if !m.entries.iter().any(|e| e.id == "naide") || m.len != 3 {
                continue;
            }
            let after = m.start + m.len;
            let tail: String = chars.iter().skip(after).take(2).collect();
            if ends(after)
                || (["ね", "よ"].iter().any(|t| tail.starts_with(t)) && ends(after + 1))
                || (tail == "くれ" && ends(after + 2))
            {
                m.entries = vec![ask.clone()];
            }
        }
    }

    /// The longest text pattern at each point that ends where it may,
    /// less those inside a longer one.
    fn text_matches(&self, text: &Text<'_>, words: &[Word]) -> Vec<GrammarMatch> {
        let mut found: Vec<GrammarMatch> = Vec::new();
        for start in 0..text.len() {
            let soft_start = !text.can_start(start);
            let head = head_before(&text.chars, words, start);
            // Inside a word, but not at a compound's edge: only a suffix
            // point ending the word (新|型, 痛|み).
            let inside = soft_start && !text.soft_start(start);
            // The last kana of a plain verb (食べ|る), where a point holding
            // it starts (るところだ, ることがある): the end of the verb.
            let tail_end = words
                .iter()
                .find(|w| {
                    w.start < start
                        && start + 1 == w.start + w.len
                        && w.class == Class::Verb
                        && w.reasons.is_empty()
                })
                .map(|w| w.start + w.len)
                .filter(|_| {
                    text.chars
                        .get(start)
                        .is_some_and(|&c| "うくぐすつぬぶむる".contains(c))
                });
            // A conjugated verb's sound change (持っ|て, 選ん|だ, 泳い|だ): its
            // っ, ん or い opens no point (not って "they say", not んだ), and its て, で,
            // た or だ alone is the form's ending (not the copula だ), read
            // only as the て-form point.
            let onbin = |p: usize| {
                text.chars
                    .get(p)
                    .is_some_and(|c| ['っ', 'ん', 'い'].contains(c))
                    && text
                        .chars
                        .get(p + 1)
                        .is_some_and(|c| ['て', 'で', 'た', 'だ'].contains(c))
                    && words.iter().any(|w| {
                        w.start < p
                            && p + 1 < w.start + w.len
                            && ((matches!(w.class, Class::Verb | Class::Auxiliary)
                                    && !w.reasons.is_empty())
                                    // An expression in its own past (だった).
                                    || (w.class == Class::Expression
                                        && text.chars.get(w.start + w.len - 1).is_some_and(
                                            |c| ['て', 'で', 'た', 'だ'].contains(c),
                                        )))
                    })
            };
            if onbin(start) {
                continue;
            }
            let own_ending = start > 0 && onbin(start - 1);
            // In an adjective, an edge between a kanji and its kana (温|かい)
            // is where the word's kana start: only a point after an
            // adjective's stem or a suffix goes there (寒|がる), not かい.
            let okurigana = soft_start
                && words.iter().any(|w| {
                    w.start < start && start < w.start + w.len && w.class == Class::Adjective
                })
                && text.soft_start(start)
                && start > 0
                && text
                    .chars
                    .get(start - 1)
                    .is_some_and(|&c| japanese_utils::is_kanji(c))
                && text
                    .chars
                    .get(start)
                    .is_some_and(|&c| japanese_utils::is_kana(c));
            // The word starting here, for a prefix point ending inside it.
            let word_here = words.iter().find(|w| w.start == start && w.len >= 2);
            let Some(rest) = text.from(start) else {
                continue;
            };
            // Inside a compound (泳ぎ|方, 乗り|込んだ) a pattern may start
            // or end, but not both: it is the compound's head or its tail.
            // Where a match ends decides between readings: a point that
            // ends a sentence (の of 行くの？, not of 行くのは), and one
            // that never does (にしろ of 雨にしろ、; at the end it is
            // にする's command), and one whose に or と isn't にする's,
            // になる's or とする's (以上にしろ is 以上 + にする; いないとして
            // quotes, it isn't ないと).
            // One char inside a word is a kana of its ending or of a
            // compound (な of 買わなかった), not a particle, unless it ends
            // the word (ば of 急げば).
            let ends_well = |len: usize| {
                (len >= 2 || text.word_start(start) || text.word_end(start + len))
                    && (text.can_end(start, start + len)
                        || (!soft_start && text.soft_end(start, start + len)))
            };
            // A prefix point ending inside the word that starts here (各|国,
            // 真っ|暗): the rest is a word, or an adjective's stem.
            let prefix_end = |len: usize| {
                word_here.is_some_and(|w| {
                    len < w.len && {
                        let rest = text.slice(start + len, w.start + w.len).unwrap_or_default();
                        !jmdict_core::lookup(rest).is_empty()
                            || jmdict_core::lookup(&format!("{rest}い"))
                                .iter()
                                .any(|e| segment::classes(e).contains(&Class::Adjective))
                    }
                })
            };
            // The entries [`keep`] lets through at each length have been
            // checked for the affix cases.
            // From a verb's last kana: three chars or more, past the verb
            // (not うと of 言うと, るな).
            let from_tail = |len: usize| {
                tail_end.is_some_and(|end| len >= 3 && start + len > end)
                    && text.can_end(start, start + len)
            };
            let fits_text = |len: usize| {
                if inside {
                    text.word_end(start + len) || from_tail(len)
                } else {
                    ends_well(len) || prefix_end(len)
                }
            };
            // The longest length whose point was turned down only for what
            // it comes after: a shorter match there would be a piece of it
            // (の of よいのか once のか is out).
            let refused = Cell::new(0);
            // A one-kanji point that goes after a word (中, 前, 的) isn't
            // the first kanji of a longer word (中心部), unless the word is
            // an expression holding it (姿を消す).
            let kanji_inside_word = |e: &GrammarEntry, matched: &str| {
                let mut chars = matched.chars();
                let (Some(c), None) = (chars.next(), chars.next()) else {
                    return false;
                };
                let prefix = e.prefix
                    || e.formation
                        .iter()
                        .any(|f| e.keys().any(|k| f.starts_with(k)));
                japanese_utils::is_kanji(c)
                    && !prefix
                    && text.word_start(start)
                    && !text.word_end(start + 1)
                    && words.iter().find(|w| w.start == start).is_some_and(|w| {
                        w.entry
                            .is_none_or(|e| !segment::classes(e).contains(&Class::Expression))
                    })
            };
            // Spellings that belong to another word: が + できる isn't がする
            // (準備ができたら), くれ is くれる's command, never くる's
            // (話してくれ), and よかったら, できたら after が are "if it is
            // good", "when it's done" (点数がよかったら), not "if you
            // like", "if possible".
            let misspelled = |e: &GrammarEntry, matched: &str| match e.id.as_str() {
                "ga-suru" => words.iter().any(|w| {
                    w.start == start + 1 && ["できる", "出来る"].contains(&w.base.as_str())
                }),
                "te-kuru" => {
                    matched.ends_with("くれ")
                        // でき of できた is できる's, not a で-form's.
                        || (matched.starts_with("でき")
                            && words.iter().any(|w| {
                                w.start == start && ["できる", "出来る"].contains(&w.base.as_str())
                            }))
                }
                // てき of 帰ってきます is てくる's, not the casual てく's
                // stem.
                "te-iku" if matched.starts_with("てき") || matched.starts_with("でき") => true,
                // で opens ていく only after a verb's sound change (読んで
                // いく), not after a noun (飛行機で行った).
                "te-iku"
                    if matched.starts_with('で')
                        && (start == 0
                            || !text
                                .chars
                                .get(start - 1)
                                .is_some_and(|c| ['ん', 'い'].contains(c))) =>
                {
                    true
                }
                // とは before 思う, 言う… is a quote's と and は
                // (年老いてるとは思われなかった).
                "to-wa-surprise" => words.iter().any(|w| {
                    w.start == start + 2
                        && ["思う", "言う", "考える", "信じる"].contains(&w.base.as_str())
                }),
                // 上に "besides" and 〜上 "in terms of" don't follow の: 丘の
                // 上に is "on the hill" (but その上に is "besides").
                "ue-ni" | "jou" => {
                    start > 0
                        && text.chars.get(start - 1) == Some(&'の')
                        && !(start >= 2 && text.slice(start - 2, start) == Some("その"))
                }
                // 致 of 一致して: the word's own kanji, not 致す "do".
                // 結果 "as a result" closes its clause (調査の結果、, た結果,
                // 結果として), unlike the noun (結果次第, 最終結果発表).
                "kekka" => {
                    !(matched.starts_with('た')
                        || matched.ends_with("として")
                        || text
                            .chars
                            .get(start + matched.chars().count())
                            .is_some_and(|&c| "、。".contains(c)))
                }
                // ところで "by the way" opens its clause: 上がるところで
                // is ところ + で.
                "tokorode" => {
                    start > 0
                        && !text
                            .chars
                            .get(start - 1)
                            .is_some_and(|&c| "、。「".contains(c))
                }
                // あまり after an amount is "over" (1,200人あまりの).
                "amari-ni" => head.is("amount"),
                // A verb's form inside a verb that is plain (免れる): the
                // word's own spelling, unless it reads as another verb's
                // form too (取れる, 取る's potential).
                "passive" | "potential-form" | "causative" => words.iter().any(|w| {
                    w.class == Class::Verb
                        && w.start < start
                        && start + matched.chars().count() <= w.start + w.len
                        && w.reasons.is_empty()
                        && !deinflect::deinflect_with_reasons(&w.base).iter().any(|d| {
                            d.text != w.base
                                && d.reasons.iter().any(|r| {
                                    matches!(
                                        r,
                                        Reason::Passive | Reason::Potential | Reason::Causative
                                    )
                                })
                                && jmdict_core::lookup(&d.text)
                                    .iter()
                                    .any(|e| segment::classes(e).contains(&Class::Verb))
                        })
                }),
                // と before なる is the result (「…条約」となった), not a quote.
                "to-quote" => words
                    .iter()
                    .any(|w| w.start == start + matched.chars().count() && w.base == "なる"),
                // ことにより, ことによる: "by", not "how (surprising)".
                "koto-ni-emotion" => text
                    .chars
                    .get(start + matched.chars().count())
                    .is_some_and(|&c| c == 'よ'),
                // 中 after a particle stands alone: なか "inside" (業務の中で),
                // not じゅう or ちゅう.
                "chuu-juu" => words
                    .iter()
                    .any(|w| w.start + w.len == start && w.class == Class::Particle),
                "itasu" => words
                    .iter()
                    .any(|w| w.start < start && start < w.start + w.len),
                // み of a word with no kanji (きみ "you") isn't an adjective's.
                "mi-suffix" => words.iter().any(|w| {
                    w.start < start
                        && start < w.start + w.len
                        && !text
                            .chars
                            .iter()
                            .skip(w.start)
                            .take(w.len)
                            .any(|&c| japanese_utils::is_kanji(c))
                }),
                // てく before れ is てくれ (しないでくれ).
                "te-iku" => {
                    matched.ends_with('く')
                        && text.chars.get(start + matched.chars().count()) == Some(&'れ')
                }
                // The で of ないで isn't a て-form's: しないでくれ is ないで
                // and くれ.
                "te-kureru" => {
                    matched.starts_with('で')
                        && start >= 2
                        && text.slice(start - 2, start) == Some("ない")
                }
                "de-yokereba" | "dekireba" => {
                    (e.id == "dekireba" || !matched.starts_with('で'))
                        && start > 0
                        && text.chars.get(start - 1) == Some(&'が')
                }
                // ったら "speaking of" follows a noun (母ったら), not the
                // middle of a word (よかったら).
                "ttara" => !text.word_start(start),
                _ => false,
            };
            let keep = |e: &GrammarEntry, len: usize| {
                let end = start + len;
                let before_suru = e.no_suru
                    && end > 0
                    && text
                        .chars
                        .get(end - 1)
                        .is_some_and(|c| ['に', 'と'].contains(c))
                    && words.iter().any(|w| {
                        (w.start == end
                            && ["する", "為る", "なる", "成る"].contains(&w.base.as_str()))
                            // Or the particle read with it: として (とする).
                            || (w.start + 1 == end
                                && ["にする", "になる", "とする", "となる"]
                                    .contains(&w.base.as_str()))
                    });
                // A と before a verb of saying or thinking quotes.
                let before_quote = e.no_quote && quotes_at(&text.chars, words, end, true);
                // The と of a quote is found only there (not 話す: 友達と話す
                // is "with").
                let not_quoting = e.quote && !quotes_at(&text.chars, words, end, false);
                // A clause-ending point before a particle is the noun it
                // spells: 試験の結果が出た.
                let before_particle = e.no_particle
                    && words.iter().any(|w| {
                        w.start == end
                            && w.class == Class::Particle
                            && ["が", "を", "は", "も", "に", "の", "と", "で", "へ", "まで"]
                                .contains(&w.base.as_str())
                    });
                // One kanji right after a number is its counter (時 of
                // ８時, not toki), unless the point goes after an amount
                // (its `after`, or a formation "Number + 代").
                let after_number = len == 1
                    && start > 0
                    && text
                        .chars
                        .get(start)
                        .is_some_and(|&c| japanese_utils::is_kanji(c))
                    && text.chars.get(start - 1).is_some_and(|&c| is_numeral(c))
                    && !e.after.iter().any(|k| k == "amount")
                    && !e.formation.iter().any(|f| f.starts_with("Number"));
                if after_number {
                    return false;
                }
                // Inside a word the dictionary lists whole, a point with
                // `inside_glosses` only where the word's first sense says
                // it (食べかける "to start eating", not 出かける "to go
                // out", whose later "to be about to leave" is rare).
                let holder = words
                    .iter()
                    .find(|w| w.start < start && start < w.start + w.len && w.entry.is_some());
                if holder
                    .and_then(|w| w.entry)
                    .is_some_and(|entry| !said_inside(e, entry))
                {
                    return false;
                }
                // An adjective's own suffix (熱っぽい, 未練がましい) goes there too.
                if okurigana && !e.suffix && !e.after.iter().any(|k| k == "adjective-stem") {
                    return false;
                }
                // A point read conjugated isn't a run of particles: なよ,
                // split な|よ, isn't なる's.
                let matched_text = text.slice(start, end).unwrap_or_default();
                let over: Vec<&Word> = words
                    .iter()
                    .filter(|w| w.start < end && start < w.start + w.len)
                    .collect();
                let conjugated = !e.keys().any(|k| k == matched_text);
                // Nor are a word's forms that don't conjugate: つく isn't the
                // adverb つい's.
                let fixed_word = |k: &str| {
                    let entries = jmdict_core::lookup(k);
                    let spelled: Vec<_> = entries
                        .iter()
                        .filter(|x| {
                            x.kanji_forms.iter().any(|f| f.text.as_str() == k)
                                || x.reading_forms.iter().any(|f| f.text.as_str() == k)
                        })
                        .collect();
                    !spelled.is_empty()
                        && spelled.iter().all(|x| {
                            !segment::classes(x).iter().any(|c| {
                                matches!(
                                    c,
                                    Class::Verb
                                        | Class::Adjective
                                        | Class::Auxiliary
                                        | Class::Expression
                                )
                            })
                        })
                };
                if conjugated && e.keys().all(fixed_word) {
                    return false;
                }
                if conjugated
                    && !over.is_empty()
                    && over
                        .iter()
                        .all(|w| w.class == Class::Particle && w.reasons.is_empty())
                {
                    return false;
                }
                // Nor is the start of a conjugated word, stopping inside it
                // (かな of かなわなかった), but for a prefix point.
                // The rest a word of its own reads as that word's split
                // (時間さえ|ない, a 冴えない misread).
                if !e.prefix
                    && words.iter().any(|w| {
                        w.start == start && end < w.start + w.len && !w.reasons.is_empty() && {
                            let rest = text.slice(end, w.start + w.len).unwrap_or_default();
                            let n = rest.chars().count();
                            !segment::candidates_at(rest, 0, &segment::Costs::default())
                                .iter()
                                // A likely one: not わなかった as 悪い's.
                                .any(|&(len, class, cost, _)| {
                                    len == n && class != Class::Unknown && cost <= 2000
                                })
                        }
                    })
                {
                    return false;
                }
                // A verb's stem before its own ます is no point (あり of
                // あります).
                if text.chars.get(end) == Some(&'ま')
                    && words.iter().any(|w| {
                        w.start < end && end < w.start + w.len && w.reasons.contains(Reason::Polite)
                    })
                {
                    return false;
                }
                if own_ending && len == 1 && e.pattern != "て" {
                    return false;
                }
                let matched = text.slice(start, end).unwrap_or_default();
                let affix = if inside {
                    (e.suffix && !e.after.is_empty() && text.word_end(end)) || from_tail(len)
                } else {
                    ends_well(len) || (e.prefix && prefix_end(len))
                };
                if !affix {
                    return false;
                }
                // 、 closes a clause the の ends, but 雨にしろ、 goes on. A
                // sentence's last word is written as is: といって、 isn't
                // the hearsay という.
                let fits = (!e.ends
                    || (ends_here(&text.chars, words, end, true)
                        && e.keys().any(|k| k == matched)))
                    && !(e.continues && ends_here(&text.chars, words, end, false))
                    && !before_suru
                    && !before_quote
                    && !not_quoting
                    && !before_particle
                    && !kanji_inside_word(e, matched)
                    && !misspelled(e, matched);
                // A point that names what it comes after isn't found
                // elsewhere: then the text's other forms of that length are
                // tried (いないとして is とする's, not として "as").
                if fits && !fits_after(e, &head, matched) {
                    if fits_text(len) {
                        refused.set(refused.get().max(len));
                    }
                    return false;
                }
                fits
            };
            let best = self
                .dict
                .matches_at_where(rest, MAX_PATTERN_CHARS, keep)
                .into_iter()
                .find(|&(_, len)| fits_text(len))
                // But a whole word: に of 日本に行きます once に行く is out.
                // (a point that names no `after` of its own).
                .filter(|(entries, len)| {
                    *len >= refused.get()
                        || (entries.iter().all(|e| e.after.is_empty())
                            && words.iter().any(|w| {
                                (w.start == start
                                    && (w.len == *len
                                        // Or up to a point's edge inside it:
                                        // the に of には.
                                        || (*len < w.len && text.edge(start + len))))
                                    // Or from one to its end: the か of ですか.
                                    || (w.start < start
                                        && start + len == w.start + w.len
                                        && text.can_start(start))
                            }))
                });
            if let Some((mut entries, len)) = best {
                // A homograph comes along in its partner's group: だから
                // is kara-reason's spelling, not kara-from's.
                if let Some(matched) = text.slice(start, start + len)
                    && entries.iter().any(|e| e.keys().any(|k| k == matched))
                {
                    entries.retain(|e| e.keys().any(|k| k == matched));
                }
                found.push(GrammarMatch {
                    start,
                    len,
                    entries,
                    pieces: vec![(start, len)],
                    kind: MatchKind::Text,
                });
            }
        }
        // てもいい holds the particle も; only the pattern is worth showing.
        // But ます, ている, たい and the particles の, に, は, か ending a
        // point its own pattern doesn't spell are shown too: the ます of
        // ています (a form of ている), the たい of てみたい, the てる of
        // くなってる, the か of ですか; not the に of による.
        // A は, に or の a listed form spells (の割には, ことは) stays in
        // it; か shows unless the pattern itself spells it: ですか is a
        // form of です, but its か is a question. ます always shows: the
        // polite ending of ませんか, くれませんか is worth seeing.
        // Only a point that is itself shown hides a longer one: みたい
        // inside てみたい doesn't hide the たい. Any point hides a particle
        // (ずに, itself inside a point, still holds its に).
        let within = |m: &GrammarMatch, o: &GrammarMatch| {
            (o.start, o.len) != (m.start, m.len)
                && o.start <= m.start
                && m.start + m.len <= o.start + o.len
        };
        let outer: Vec<(usize, usize, Vec<GrammarEntry>, bool)> = found
            .iter()
            .map(|m| {
                let top = !found.iter().any(|o| within(m, o));
                (m.start, m.len, m.entries.clone(), top)
            })
            .collect();
        // Nor a point inside the same point (れば inside ければ).
        let same: Vec<(usize, usize, Vec<String>)> = found
            .iter()
            .map(|m| {
                (
                    m.start,
                    m.len,
                    m.entries.iter().map(|e| e.id.clone()).collect(),
                )
            })
            .collect();
        found.retain(|m| {
            !same.iter().any(|(s, l, ids)| {
                (*s, *l) != (m.start, m.len)
                    && *s <= m.start
                    && m.start + m.len <= s + l
                    && m.entries.iter().any(|e| ids.contains(&e.id))
            })
        });
        found.retain(|m| {
            let shown = m
                .entries
                .iter()
                .any(|e| NESTED_SHOWN.contains(&e.id.as_str()));
            let pattern_only = m
                .entries
                .iter()
                .any(|e| ["masu", "ka-particle", "question-ka"].contains(&e.id.as_str()));
            let inner = text.slice(m.start, m.start + m.len).unwrap_or_default();
            let end = m.start + m.len;
            !outer.iter().any(|(s, l, entries, top)| {
                // ます of a polite word, not of ますます.
                let masu = m.entries.iter().any(|e| e.id == "masu")
                    && words.iter().any(|w| {
                        w.start <= m.start
                            && end <= w.start + w.len
                            && w.reasons.contains(Reason::Polite)
                    });
                let spelled = !masu
                    && entries.iter().any(|e| {
                        e.pattern.contains(inner)
                            || (!pattern_only && e.keys().any(|k| k.contains(inner)))
                    });
                // Ending it, or but for a question か (いただけますか).
                let ends = end == s + l || (end + 1 == s + l && text.chars.get(end) == Some(&'か'));
                (*s, *l) != (m.start, m.len)
                    && (*top || m.len == 1)
                    && *s <= m.start
                    && end <= s + l
                    && !(shown && ends && !spelled)
            })
        });
        found
    }

    fn slot_matches(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        /// The longest gap, in chars, between `pieces` found in order in
        /// an example's mark (何人か: 1); `None` if they aren't all there.
        fn slot_gap(mark: &str, pieces: &[String]) -> Option<usize> {
            let (first, rest) = pieces.split_first()?;
            let mut at = mark.find(first.as_str())? + first.len();
            let mut longest = 0;
            for piece in rest {
                let i = mark.get(at..)?.find(piece.as_str())?;
                longest = longest.max(mark[at..at + i].chars().count());
                at += i + piece.len();
            }
            Some(longest)
        }
        let mut out = Vec::new();
        for (pieces, entries) in &self.slots {
            // A slot crosses 、 only for a point whose examples do: paired
            // points (もあれば、…も, 書いては消し、書いては), not は〜が.
            let commas = entries.iter().any(|e| {
                e.examples.iter().any(|x| {
                    x.ja.iter().any(|s| {
                        matches!(s, grammar_core::Span::Highlight { text } if text.contains('、'))
                    })
                })
            });
            // Nor longer than about twice the longest the examples show:
            // 何〜か takes a counter (何人か), not a clause.
            let longest = entries
                .iter()
                .flat_map(|e| e.examples.iter())
                .flat_map(|x| x.ja.iter())
                .filter_map(|s| match s {
                    grammar_core::Span::Highlight { text } => slot_gap(text, pieces),
                    _ => None,
                })
                .max();
            let max_chars = longest.map_or(usize::MAX, |n| 2 * n + 2);
            for start in 0..text.len() {
                if !text.can_start(start) {
                    continue;
                }
                if let Some(spans) = text.slots_at(start, pieces, commas)
                    && spans.windows(2).all(|w| match w {
                        [a, b] => b.0.saturating_sub(a.0 + a.1) <= max_chars,
                        _ => true,
                    })
                    && let (Some(&first), Some(&last)) = (spans.first(), spans.last())
                {
                    out.push(GrammarMatch {
                        start: first.0,
                        len: last.0 + last.1 - first.0,
                        entries: entries.clone(),
                        pieces: spans,
                        kind: MatchKind::Slots,
                    });
                }
            }
        }
        out
    }

    /// The conjugation points of each conjugated word, on its ending. A
    /// causative-passive word shows that point, not causative and passive
    /// besides.
    fn conjugation_matches(&self, chars: &[char], words: &[Word]) -> Vec<GrammarMatch> {
        let mut out = Vec::new();
        let mut deinflector = deinflect::Deinflector::default();
        for w in words {
            if w.entry.is_none() {
                continue;
            }
            // A causative JMdict lists as a verb of its own (働かせる,
            // 待たせる) is still one: its own verb's, from the char after
            // what the two share (働か|せた).
            let lexical = (!w.reasons.contains(Reason::Causative))
                .then(|| lexical_causative(&mut deinflector, &w.base))
                .flatten();
            let mut reasons = match lexical {
                Some(_) => w.reasons.union(Reasons::of(&[Reason::Causative])),
                None => w.reasons,
            };
            // 片づける read as 片づく's potential is the verb 片づける, when
            // it has an object (状態を片づける; 落ち着けない is "can't").
            let object = words.iter().any(|o| {
                o.start < w.start
                    && o.base == "を"
                    && !chars
                        .iter()
                        .skip(o.start)
                        .take(w.start - o.start)
                        .any(|c| "、。".contains(*c))
            });
            if object && reasons.contains(Reason::Potential) && lexical_potential(&w.base) {
                reasons = reasons.iter().filter(|r| *r != Reason::Potential).collect();
            }
            // A command ends its sentence, or is quoted (自作せよと, 来い
            // よ): 含め、 and 刺され、 mid-sentence are stems.
            let end = w.start + w.len;
            let commands = chars.get(end).is_none_or(|c| "。！？!?」…』".contains(*c))
                || ["と", "って", "よ", "や", "ね"]
                    .iter()
                    .any(|k| chars.iter().skip(end).collect::<String>().starts_with(k));
            if reasons.contains(Reason::Imperative) && !commands {
                reasons = reasons
                    .iter()
                    .filter(|r| *r != Reason::Imperative)
                    .collect();
            }
            if reasons.is_empty() {
                continue;
            }
            let fits = |f: Inflection| reasons.contains_all(f.reasons());
            let mut entries: Vec<GrammarEntry> = Vec::new();
            for (f, e) in &self.inflections {
                let covered = Inflection::ALL
                    .iter()
                    .any(|&g| g != *f && fits(g) && g.reasons().contains_all(f.reasons()));
                if fits(*f) && !covered && !entries.iter().any(|x| x.id == e.id) {
                    entries.push(e.clone());
                }
            }
            if entries.is_empty() {
                continue;
            }
            // The ending, with the verb's last kana when the form changes it
            // (泳|げます, 飲|もう), without it when it is the a-row kana
            // the verb keeps for other endings too (盗ま|れた, 書か|せた).
            let a_row = chars
                .get(w.start + w.stem)
                .is_some_and(|&c| "あかがさざただなばぱまらわ".contains(c));
            // する and 来る change whole (しろ, 来い, させる).
            let whole = ["する", "為る", "くる", "来る"].contains(&w.base.as_str());
            let start = w.start
                + if whole {
                    0
                } else if a_row {
                    w.attach
                } else {
                    w.stem
                }
                .min(w.len.saturating_sub(1));
            let start = match lexical {
                Some(shared) => {
                    let after = w.start + shared;
                    let a_row = chars
                        .get(after)
                        .is_some_and(|&c| "あかがさざただなばぱまらわ".contains(c));
                    (after + usize::from(a_row)).min(w.start + w.len.saturating_sub(1))
                }
                None => start,
            };
            let len = w.start + w.len - start;
            out.push(GrammarMatch {
                start,
                len,
                entries,
                pieces: vec![(start, len)],
                kind: MatchKind::Conjugation,
            });
        }
        out
    }

    /// The points read off a word's form ([`reads_form`]), on the whole
    /// word.
    fn read_matches(&self, chars: &[char], words: &[Word]) -> Vec<GrammarMatch> {
        let mut out: Vec<GrammarMatch> = Vec::new();
        for (i, w) in words.iter().enumerate() {
            for (r, e) in &self.reads {
                let Some(len) = reads_form(chars, words, i, *r) else {
                    continue;
                };
                // The て join shows on the て or で alone (読ん|で).
                let (start, len) = if *r == Reasons::of(&[Reason::TeForm]) {
                    (w.start + len - 1, 1)
                } else {
                    (w.start, len)
                };
                match out
                    .iter_mut()
                    .find(|m| (m.start, m.len) == (start, len) && m.kind == MatchKind::Conjugation)
                {
                    Some(m) if !m.entries.iter().any(|x| x.id == e.id) => m.entries.push(e.clone()),
                    Some(_) => {}
                    None => out.push(GrammarMatch {
                        start,
                        len,
                        entries: vec![e.clone()],
                        pieces: vec![(start, len)],
                        kind: MatchKind::Conjugation,
                    }),
                }
            }
        }
        out
    }
}

/// Whether word `i` shows the form `reasons` stand for, and if so how many
/// chars the form covers from the word's start: the whole word (速く,
/// 高さ), or the word and the に after it (静か|に, the な adjective's
/// adverb). Besides the reasons the lattice gave the word, a word the
/// dictionary has whole (速く, 高さ, 便利さ) counts by its head: an い
/// adjective less its い, or for さ a な adjective.
fn reads_form(chars: &[char], words: &[Word], i: usize, reasons: Reasons) -> Option<usize> {
    let w = words.get(i)?;
    w.entry?;
    let only = |r: Reason| reasons == Reasons::of(&[r]);
    // Before なる or する the adverb form goes with it: 高くなる,
    // 得なくなる, 容易になる are "become …", not "…ly".
    // なり of 得なくなり is a word of its own, but なる's stem too.
    let becomes = |j: usize, at: usize| {
        // 見える too: 元気に見える "looks well" is に見える.
        let verb = |base: &str| ["なる", "成る", "為る", "する", "見える"].contains(&base);
        words.get(j).is_some_and(|v| {
            v.start == at
                && (verb(&v.base)
                    || segment::masu_stem_verbs(&v.base).iter().any(|e| {
                        e.kanji_forms.iter().any(|k| verb(k.text.as_str()))
                            || e.reading_forms.iter().any(|r| verb(r.text.as_str()))
                    }))
        })
    };
    if only(Reason::Adverbial) && becomes(i + 1, w.start + w.len) {
        return None;
    }
    // The adverb describes the verb or adjective after it: not before の
    // or から (多くの人, 古くからの), nor before a comma or the end, where
    // く joins clauses (顔は青白く、…).
    if only(Reason::Adverbial)
        && words.get(i + 1).is_none_or(|n| {
            n.start != w.start + w.len || ["の", "から", "まで"].contains(&n.base.as_str())
        })
    {
        return None;
    }
    // The て join, of a verb or a する noun (結婚して): the verb goes on to
    // more of the sentence (past a comma: 終わって、春が), not a request ending it (待って。, 聞いてよ).
    if only(Reason::TeForm) {
        let end = w.start + w.len;
        // Past a comma or digits the lattice leaves out (歩いて１時間).
        let next = end
            + chars
                .iter()
                .skip(end)
                .take_while(|c| **c == '、' || c.is_numeric())
                .count();
        let te = Reasons::of(&[Reason::TeForm, Reason::SuruStem]);
        return ((w.reasons == reasons || w.reasons == te)
            && words.get(i + 1).is_some_and(|n| {
                n.start == next && !["よ", "ね", "な"].contains(&n.base.as_str())
            }))
        .then_some(w.len);
    }
    if w.reasons.contains_all(reasons) {
        return Some(w.len);
    }
    let head_is = |head: &str, ending: &str| -> bool {
        !head.is_empty()
            && (jmdict_core::lookup(&format!("{head}い"))
                .iter()
                .any(|e| segment::classes(e).contains(&Class::Adjective))
                || (ending == "さ"
                    && jmdict_core::lookup(head)
                        .iter()
                        .any(|e| segment::classes(e).contains(&Class::NaAdjective))))
    };
    if only(Reason::Adverbial) {
        // An adverb of its own (まったく, 全く) isn't an adjective's form,
        // though its head spells one (全い); one that is a noun too (多く,
        // 遠く) is.
        let adverb_only = w.entry.is_some_and(|e| {
            let c = segment::classes(e);
            c.contains(&Class::Adverb) && !c.contains(&Class::Noun)
        });
        if w.reasons.is_empty()
            && !adverb_only
            && let Some(head) = w.base.strip_suffix('く')
            && head_is(head, "く")
        {
            return Some(w.len);
        }
        let next = words.get(i + 1)?;
        // そのように, どのように: ように's, not an adverb.
        let na = w.reasons.is_empty()
            && !w.base.ends_with("よう")
            && w.entry
                .is_some_and(|e| segment::classes(e).contains(&Class::NaAdjective))
            && next.start == w.start + w.len
            && next.class == Class::Particle
            && next.base == "に";
        // Not the に of になる, にする: 容易になった is "became easy".
        return (na && !becomes(i + 2, next.start + next.len)).then_some(w.len + next.len);
    }
    if only(Reason::Nominalization) && w.reasons.is_empty() {
        let head = w.base.strip_suffix('さ')?;
        return head_is(head, "さ").then_some(w.len);
    }
    None
}

/// The shortest word part [`soft_edges`] splits off, in chars.
const MIN_COMPOUND_CHARS: usize = 3;

/// [`Text::soft`]: where a word of [`MIN_COMPOUND_CHARS`] or more splits
/// into a dictionary word, as written or conjugated (乗り → 乗る), and text
/// a dictionary word starts. Only within the word's stem, before its
/// conjugated ending.
fn soft_edges(chars: &[char], words: &[Word], n: usize) -> Vec<bool> {
    let mut soft = vec![false; n + 1];
    for w in words
        .iter()
        .filter(|w| w.entry.is_some() && w.len >= MIN_COMPOUND_CHARS)
    {
        // A verb or adjective splits after a verb's ます-stem or an
        // adjective's stem (立ち|上がる, 怖|がる, 古|びた), or a head of two
        // chars (大人|びる), not after any word (異なる isn't 異 + なる).
        let one_piece = matches!(w.class, Class::Verb | Class::Adjective)
            && !w
                .entry
                .is_some_and(|e| segment::classes(e).contains(&Class::Expression));
        let Some(text) = chars.get(w.start..w.start + w.len) else {
            continue;
        };
        for cut in 1..w.stem.min(w.len) {
            let (Some(head), Some(tail)) = (text.get(..cut), text.get(cut..)) else {
                continue;
            };
            // A kana word cut anywhere reads as words too (あ|なた,
            // いく|ら): the head has a kanji, or two chars, or is する's
            // stem (す|べき), and the tail two chars or a kanji (一年|中).
            // す only before べき: すてる isn't す|てる.
            let head_ok = head.iter().any(|&c| japanese_utils::is_kanji(c))
                || head.len() >= 2
                || matches!(head, ['し' | 'せ'])
                || (head == ['す'] && tail.first() == Some(&'べ'));
            let tail_ok = tail.len() >= 2 || tail.iter().any(|&c| japanese_utils::is_kanji(c));
            if !head_ok || !tail_ok {
                continue;
            }
            let head: String = head.iter().collect();
            let tail: String = tail.iter().collect();
            // A suffix or auxiliary takes any head (女|らしい, 春|めく), if no
            // word of its own is spelled the same (なる, 成る).
            let suffix = || {
                jmdict_core::lookup_longest_match(&tail, MAX_PATTERN_CHARS).is_some_and(
                    |(es, _)| {
                        let affix = |e: &&_| {
                            let c = segment::classes(e);
                            c.contains(&Class::Suffix) || c.contains(&Class::Auxiliary)
                        };
                        es.iter().any(affix)
                            && !es.iter().any(|e| {
                                let c = segment::classes(e);
                                !affix(e)
                                    && (c.contains(&Class::Verb) || c.contains(&Class::Adjective))
                            })
                    },
                )
            };
            if one_piece
                && cut < 2
                && !suffix()
                && segment::masu_stem_verbs(&head).is_empty()
                && !jmdict_core::lookup(&format!("{head}い"))
                    .iter()
                    .any(|e| segment::classes(e).contains(&Class::Adjective))
            {
                continue;
            }
            let whole_head = jmdict_core::lookup_longest_match(&head, MAX_PATTERN_CHARS)
                .is_some_and(|(_, len)| len == cut)
                || masu_stem_of(&head)
                    .iter()
                    .any(|v| !jmdict_core::lookup(v).is_empty());
            if whole_head
                && jmdict_core::lookup_longest_match(&tail, MAX_PATTERN_CHARS).is_some()
                && let Some(slot) = soft.get_mut(w.start + cut)
            {
                *slot = true;
            }
        }
    }
    soft
}

/// What comes before a match: the word before it, with its text, or, for a
/// match starting inside a word (釣り|に行く of 釣りに行く), the text of
/// that word before it.
enum Head<'w> {
    /// The word, its text, whether a numeral comes right before it (the
    /// counter of 二|リットル, ５００００|円), and whether it follows a verb
    /// or adjective (る of 走って|る).
    Word(&'w Word, String, bool, bool),
    Text(String),
    /// Digits, which the lattice leaves between words (１００は).
    Digits,
    /// A word in Latin letters (Claude Codeでは, AIによって): a noun.
    Latin,
    Nothing,
}

fn head_before<'w>(chars: &[char], words: &'w [Word], at: usize) -> Head<'w> {
    let gap_digits = |from: usize| {
        let gap = chars.get(from..at).unwrap_or_default();
        !gap.is_empty() && gap.iter().all(|&c| is_numeral(c))
    };
    let latin = |from: usize| {
        chars
            .get(from..at)
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|c| !c.is_whitespace())
            .is_some_and(|c| c.is_ascii_alphanumeric() || ('Ａ'..='ｚ').contains(c))
    };
    let Some(w) = words.iter().rfind(|w| w.start < at) else {
        return if gap_digits(0) {
            Head::Digits
        } else if latin(0) {
            Head::Latin
        } else {
            Head::Nothing
        };
    };
    let text = |end: usize| chars.get(w.start..end).unwrap_or_default().iter().collect();
    match (w.start + w.len).cmp(&at) {
        std::cmp::Ordering::Equal => {
            let numeral_before = w
                .start
                .checked_sub(1)
                .and_then(|i| chars.get(i))
                .is_some_and(|&c| is_numeral(c));
            let after_verb = words
                .iter()
                .rfind(|p| p.start + p.len == w.start)
                .is_some_and(|p| {
                    matches!(p.class, Class::Verb | Class::Adjective | Class::Auxiliary)
                });
            Head::Word(w, text(at), numeral_before, after_verb)
        }
        // A gap between it and the match: digits, or punctuation.
        std::cmp::Ordering::Less if gap_digits(w.start + w.len) => Head::Digits,
        std::cmp::Ordering::Less if latin(w.start + w.len) => Head::Latin,
        std::cmp::Ordering::Less => Head::Nothing,
        std::cmp::Ordering::Greater => Head::Text(text(at)),
    }
}

/// Whether the noun phrase ending at `at` names its clause's topic: back
/// to the clause's start (or a 、), a は after a noun or の (船体は,
/// 死亡したのは) with only nouns, numbers, の and verbs or adjectives that
/// modify a noun between it and `at` (貧困層の住民が暮らす地域): no
/// particle that would take a verb of its own (を, に, で, へ, と, から).
fn topic_names(chars: &[char], words: &[Word], at: usize) -> bool {
    let Some(last) = words.iter().rfind(|w| w.start + w.len == at) else {
        return false;
    };
    if !matches!(last.class, Class::Noun | Class::Suffix | Class::Unknown) {
        return false;
    }
    let mut topic = false;
    for w in words.iter().rev().filter(|w| w.start + w.len <= at) {
        if chars
            .get(w.start..w.start + w.len + 1)
            .is_some_and(|s| s.last() == Some(&'、'))
            && w.start + w.len < at
        {
            break;
        }
        if w.class == Class::Particle {
            match w.base.as_str() {
                "は" => {
                    topic = true;
                    break;
                }
                "の" | "が" => {}
                _ => return false,
            }
        }
    }
    topic
}

/// Whether a sentence may end at `at`: the end, punctuation, a line
/// break, or a sentence-ending particle (よ, ね, さ, な, かな…) closing it.
/// 、 counts only with `comma`.
fn ends_here(chars: &[char], words: &[Word], at: usize, comma: bool) -> bool {
    let Some(&next) = chars.get(at) else {
        return true;
    };
    if next == '、' {
        return comma;
    }
    if !japanese_utils::is_japanese(next) || "。！？!?」』）…・〜".contains(next) {
        return true;
    }
    words.iter().find(|w| w.start == at).is_some_and(|w| {
        let t: String = chars.iter().skip(w.start).take(w.len).collect();
        ["よ", "ね", "さ", "な", "かな", "かしら", "よね"].contains(&t.as_str())
            && ends_here(chars, words, w.start + w.len, comma)
    })
}

/// The leads a matched form of `e` may hold its own verb stem in: あり,
/// ありえ… of ありえない (the uru point written whole). Not the start of
/// the point's own text: 得 of 得よう, に of に行く.
fn own_heads<'m>(matched: &'m str, e: &'m GrammarEntry) -> impl Iterator<Item = String> + 'm {
    let first = e.pattern.chars().next();
    matched
        .char_indices()
        .skip(1)
        .map(|(i, _)| matched[..i].to_owned())
        .filter(move |lead| {
            !e.keys()
                .filter(|k| k.chars().next() == first)
                .any(|k| k.starts_with(lead.as_str()))
        })
}

/// Whether a point may be read inside the word `entry` (`inside_glosses`):
/// with none, anywhere; else only where the word's first sense holds one.
pub(crate) fn said_inside(e: &GrammarEntry, entry: &segment::Entry) -> bool {
    e.inside_glosses.is_empty()
        || entry.senses.iter().take(1).any(|sense| {
            sense.glosses.iter().any(|g| {
                e.inside_glosses
                    .iter()
                    .any(|want| gloss_has(g.text.as_str(), want))
            })
        })
}

/// Whether `gloss` holds `want`, where a `*` in `want` stands for one
/// word: `start *ing` holds in "to start eating", not in "to start".
fn gloss_has(gloss: &str, want: &str) -> bool {
    let Some((head, tail)) = want.split_once('*') else {
        return gloss.contains(want);
    };
    gloss.match_indices(head).any(|(i, _)| {
        let rest = &gloss[i + head.len()..];
        let word_end = rest
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(rest.len());
        !rest.is_empty()
            && word_end > 0
            && rest[..word_end].ends_with(tail)
            && word_end > tail.len()
    })
}

/// A digit or a kanji numeral: 3, ３, 三, 十, 万.
fn is_numeral(c: char) -> bool {
    c.is_ascii_digit()
        || ('０'..='９').contains(&c)
        || "〇一二三四五六七八九十百千万億兆".contains(c)
}

impl Head<'_> {
    /// Whether this is a word of `kind` ([`grammar_core::AFTER_KINDS`]).
    fn is(&self, kind: &str) -> bool {
        let spelled = |e: &jmdict_core::segment::Entry, t: &str| {
            e.kanji_forms.iter().any(|k| k.text.as_str() == t)
                || e.reading_forms.iter().any(|r| r.text.as_str() == t)
        };
        match (self, kind) {
            // Nothing before it in its clause: the sentence's start, or
            // punctuation (では、始めましょう).
            (Head::Nothing, "clause-start") => true,
            (Head::Latin, k) => matches!(k, "noun-or-demonstrative" | "noun-or-particle" | "noun"),
            // An amount: a word that starts with a numeral (三十分, 一度,
            // 五つ), a word right after one (二|リットル), or digits.
            (Head::Word(_, t, numeral_before, _), "amount") => {
                *numeral_before || t.chars().next().is_some_and(is_numeral)
            }
            (Head::Text(t), "amount") => t.chars().next().is_some_and(is_numeral),
            (Head::Digits, "amount") => true,
            // A noun (東京のような, 雪のように), a name in katakana, or
            // この, その, あの, どの (このような).
            (Head::Word(w, _, _, _), "noun-or-demonstrative") => {
                // こんな, そんな too (こんな風に).
                matches!(w.class, Class::Noun | Class::Suffix | Class::Unknown)
                    || (w.class == Class::Prenominal && w.base.ends_with(['の', 'な']))
            }
            (Head::Digits, "noun-or-demonstrative" | "noun-or-particle") => true,
            // A noun (私の), a suffix (由利さんの), a name in katakana, or
            // a particle (東京からの): not a verb or adjective, whose の
            // explains or asks (得たのか).
            (Head::Word(w, _, _, after_verb), "noun-or-particle") => {
                // Unconjugated (失敗した is a verb), and a suffix on a noun
                // (さん of 由利さん, not る of 走って|る).
                w.reasons.is_empty()
                    && match w.class {
                        Class::Noun | Class::Unknown | Class::Particle => true,
                        Class::Suffix => !after_verb,
                        // A noun read as an adverb (夜 of 夜型, 今日).
                        Class::Adverb => w
                            .entry
                            .is_some_and(|e| segment::classes(e).contains(&Class::Noun)),
                        _ => false,
                    }
            }
            (Head::Text(t), "noun-or-particle") => jmdict_core::lookup(t)
                .iter()
                .any(|e| spelled(e, t) && segment::classes(e).contains(&Class::Noun)),
            (Head::Text(t), "noun-or-demonstrative") => {
                ["こ", "そ", "あ", "ど"].contains(&t.as_str())
                    || jmdict_core::lookup(t)
                        .iter()
                        .any(|e| spelled(e, t) && segment::classes(e).contains(&Class::Noun))
            }
            // A verb, adjective or ending, conjugated or not (行くの,
            // 行ったのか, 高いの, 走って|る|の).
            (Head::Word(w, _, _, after_verb), "predicate") => match w.class {
                Class::Verb | Class::Adjective | Class::Auxiliary => true,
                Class::Suffix => *after_verb,
                _ => !w.reasons.is_empty(),
            },
            (Head::Text(t), "predicate") => jmdict_core::lookup(t).iter().any(|e| {
                spelled(e, t)
                    && segment::classes(e)
                        .iter()
                        .any(|c| matches!(c, Class::Verb | Class::Adjective | Class::Auxiliary))
            }),
            // An adjective's stem (寒|がる, 欲し|がる), a な adjective
            // (嫌|がる), or a verb's stem + た (行きた|がる).
            (Head::Word(_, t, _, _) | Head::Text(t), "adjective-stem") => {
                let is =
                    |e: &jmdict_core::segment::Entry, c: Class| segment::classes(e).contains(&c);
                jmdict_core::lookup(&format!("{t}い"))
                    .iter()
                    .any(|e| is(e, Class::Adjective))
                    || jmdict_core::lookup(t)
                        .iter()
                        .any(|e| spelled(e, t) && is(e, Class::NaAdjective))
                    || t.strip_suffix('た')
                        .is_some_and(|stem| !segment::masu_stem_verbs(stem).is_empty())
            }
            // Not a kind of its own: a noun or な-adjective before the な of
            // a predicate (休みなの, 好きなのか).
            (Head::Word(w, _, _, _), "noun") => {
                w.reasons.is_empty()
                    && matches!(w.class, Class::Noun | Class::NaAdjective | Class::Unknown)
            }
            (Head::Word(w, _, _, _), "verb-plain") => {
                (w.class == Class::Verb && w.reasons.is_empty())
                    || w.reasons == Reasons::of(&[Reason::SuruStem])
            }
            // Or text read otherwise that is a verb's stem too: 取れ, 取る's
            // command, is 取れる's stem (取れかける).
            // 来, 来る's stem, which is irregular (来そうだ).
            (Head::Word(_, t, _, _) | Head::Text(t), "masu-stem") if t == "来" => true,
            // The み of てみたい, split off as a word of its own.
            (Head::Word(_, t, _, _) | Head::Text(t), "masu-stem") if t == "み" => true,
            (Head::Word(w, t, _, _), "masu-stem") => {
                w.reasons == Reasons::of(&[Reason::MasuStem])
                    // Not a particle spelling one (で, 出る's).
                    || ((w.reasons.is_empty() || w.reasons == Reasons::of(&[Reason::Imperative]))
                        && w.class != Class::Particle
                        && !segment::masu_stem_verbs(t).is_empty())
            }
            (Head::Word(w, _, _, _), "te-form") => w.reasons.contains(Reason::TeForm),
            (Head::Word(w, _, _, _), "suru-noun") => {
                w.reasons.is_empty() && w.entry.is_some_and(segment::takes_suru)
            }
            (Head::Text(t), "verb-plain") => jmdict_core::lookup(t)
                .iter()
                .any(|e| segment::classes(e).contains(&Class::Verb) && spelled(e, t)),
            // A する noun's し too (休憩し|たい), or する's own.
            (Head::Text(t), "masu-stem") => {
                !segment::masu_stem_verbs(t).is_empty()
                    || t == "し"
                    || t.strip_suffix('し').is_some_and(|n| {
                        jmdict_core::lookup(n)
                            .iter()
                            .any(|e| spelled(e, n) && segment::takes_suru(e))
                    })
            }
            (Head::Text(t), "suru-noun") => jmdict_core::lookup(t)
                .iter()
                .any(|e| segment::takes_suru(e) && spelled(e, t)),
            _ => false,
        }
    }
}

/// Whether `e` may come after `head`, where the text it matched is
/// `matched`.
fn fits_after(e: &GrammarEntry, head: &Head<'_>, matched: &str) -> bool {
    e.after.is_empty()
        || e.after.iter().any(|k| head.is(k))
        // The copula a noun takes before a predicate's ending (休みなの,
        // 雨だから, 学生ですから), or opening a sentence (だから、…).
        || (e.after.iter().any(|k| k == "predicate")
            && matched.starts_with(['な', 'だ', 'で'])
            && (head.is("noun") || matches!(head, Head::Nothing)))
        // A form holding its verb: あり of ありえない, 泣く of 泣くに泣けない.
        // A key holds that verb and goes on as the text does (ありえない for
        // ありえなかった): not any stem the text opens with (抜け of
        // 抜けません for 抜く).
        || e.after.iter().any(|k| {
            ["masu-stem", "verb-plain"].contains(&k.as_str())
                && own_heads(matched, e).any(|lead| {
                    let next = matched[lead.len()..].chars().next();
                    Head::Text(lead.clone()).is(k)
                        && e.keys().any(|key| {
                            key.strip_prefix(lead.as_str())
                                .is_some_and(|rest| rest.chars().next() == next)
                        })
                })
        })
}

/// The verbs `stem` is the ます-stem of, which the deinflection rules
/// don't read: 信じ (信じる), 歌い (歌う), 乗り (乗る).
fn masu_stem_of(stem: &str) -> Vec<String> {
    let mut out = vec![format!("{stem}る")];
    if let Some((i, last)) = stem.char_indices().next_back() {
        let u = match last {
            'い' => 'う',
            'き' => 'く',
            'ぎ' => 'ぐ',
            'し' => 'す',
            'ち' => 'つ',
            'に' => 'ぬ',
            'び' => 'ぶ',
            'み' => 'む',
            'り' => 'る',
            _ => return out,
        };
        out.push(format!("{}{u}", &stem[..i]));
    }
    out
}

/// A sentence with where its words let grammar start and end.
struct Text<'s> {
    sentence: &'s str,
    chars: Vec<char>,
    /// Byte offset of each char, and of the end.
    bytes: Vec<usize>,
    /// `edge[p]`: a pattern may end at char `p`. True between words,
    /// false inside one, but true again inside a conjugated word's ending
    /// (食べ|て|も…).
    edge: Vec<bool>,
    /// `starts[p]`: a pattern may start at char `p`: between words, and
    /// within a conjugated word's ending (行か|なければ, 来れ|ば).
    starts: Vec<bool>,
    /// `word_start[p]`: a word starts at char `p`.
    word_start: Vec<bool>,
    /// `word_end[p]`: a word ends at char `p`.
    word_end: Vec<bool>,
    /// `in_word[p]`: char `p` belongs to a word.
    in_word: Vec<bool>,
    /// `soft[p]`: char `p` is inside a word that is a compound there,
    /// both sides dictionary words (泳ぎ|方, 科学|的, 乗り|込んだ): a
    /// pattern for a compound's part (方, 的, 込む) may start or end
    /// there.
    soft: Vec<bool>,
    /// Where each word starts, in order.
    word_starts: Vec<usize>,
}

impl<'s> Text<'s> {
    fn new(sentence: &'s str, words: &[Word]) -> Self {
        let chars: Vec<char> = sentence.chars().collect();
        let n = chars.len();
        let bytes: Vec<usize> = sentence
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(sentence.len()))
            .collect();
        let mut edge = vec![true; n + 1];
        let mut starts = vec![true; n + 1];
        let mut in_word = vec![false; n];
        for w in words {
            let end = w.start + w.len;
            for p in w.start..end {
                if let Some(slot) = in_word.get_mut(p) {
                    *slot = true;
                }
                if p > w.start {
                    for v in [&mut edge, &mut starts] {
                        if let Some(slot) = v.get_mut(p) {
                            *slot = false;
                        }
                    }
                }
            }
            let ending = w.start + w.attach;
            for p in ending..end {
                if let Some(slot) = edge.get_mut(p) {
                    *slot = true;
                }
            }
            // A volitional's ending holds its row kana: 習|おう, so
            // おうと思う starts there. Only お, which the points spell
            // (not こう of 聞こう, which reads as こう "this way").
            let start_from = if w.reasons.contains(Reason::Volitional)
                && chars.get(w.start + w.stem) == Some(&'お')
            {
                w.start + w.stem
            } else {
                ending
            };
            for p in start_from..end {
                if let Some(slot) = starts.get_mut(p) {
                    *slot = true;
                }
            }
        }
        // ですか, ますよ… are words of their own, but a point ends on their
        // です or ます (お待ちですか), and their か is a point too.
        // には, では and にも are one word, but their に, で, は and も are
        // particles each (では "well then" opens a clause: 交渉では is で|は).
        for w in words {
            let text: String = chars.iter().skip(w.start).take(w.len).collect();
            let inner = if w.len == 3
                && (text.starts_with("です") || text.starts_with("ます"))
                && text.ends_with(['か', 'よ', 'ね'])
            {
                Some((w.start + 2, text.ends_with('か')))
            } else if ["には", "では"].contains(&text.as_str())
                // Not the にも of a な adjective: あさはかにも "foolishly".
                || (text == "にも"
                    && !words.iter().any(|v| {
                        v.start + v.len == w.start
                            && v.entry.is_some_and(|e| {
                                let c = segment::classes(e);
                                c.contains(&Class::NaAdjective) && !c.contains(&Class::Noun)
                            })
                    }))
            {
                Some((w.start + 1, true))
            } else {
                None
            };
            if let Some((p, opens)) = inner {
                if let Some(slot) = edge.get_mut(p) {
                    *slot = true;
                }
                if opens && let Some(slot) = starts.get_mut(p) {
                    *slot = true;
                }
            }
        }
        let soft = soft_edges(&chars, words, n);
        Self {
            soft,
            sentence,
            chars,
            bytes,
            edge,
            starts,
            word_end: {
                let mut v = vec![false; n + 1];
                for w in words {
                    if let Some(slot) = v.get_mut(w.start + w.len) {
                        *slot = true;
                    }
                }
                v
            },
            word_start: {
                let mut v = vec![false; n + 1];
                for w in words {
                    if let Some(slot) = v.get_mut(w.start) {
                        *slot = true;
                    }
                }
                v
            },
            in_word,
            word_starts: words.iter().map(|w| w.start).collect(),
        }
    }

    fn len(&self) -> usize {
        self.chars.len()
    }

    fn edge(&self, p: usize) -> bool {
        self.edge.get(p).copied().unwrap_or(false)
    }

    fn in_word(&self, p: usize) -> bool {
        self.in_word.get(p).copied().unwrap_or(false)
    }

    fn soft(&self, p: usize) -> bool {
        self.soft.get(p).copied().unwrap_or(false)
    }

    fn soft_start(&self, p: usize) -> bool {
        self.soft(p) && self.in_word(p)
    }

    /// [`Self::can_end`], at a compound's inside.
    fn soft_end(&self, start: usize, end: usize) -> bool {
        end > start && self.soft(end) && (start..end).all(|p| self.in_word(p))
    }

    /// Whether a word ends at `p`.
    fn word_end(&self, p: usize) -> bool {
        self.word_end.get(p).copied().unwrap_or(false)
    }

    /// Whether a word starts at `p` (not a conjugated ending inside one).
    fn word_start(&self, p: usize) -> bool {
        self.word_start.get(p).copied().unwrap_or(false)
    }

    fn can_start(&self, p: usize) -> bool {
        self.starts.get(p).copied().unwrap_or(false) && self.in_word(p)
    }

    /// Whether a pattern from `start` may end at `end`: on an edge, and
    /// all of it within words (no punctuation inside).
    fn can_end(&self, start: usize, end: usize) -> bool {
        end > start && end <= self.len() && self.edge(end) && (start..end).all(|p| self.in_word(p))
    }

    fn from(&self, p: usize) -> Option<&'s str> {
        self.sentence.get(*self.bytes.get(p)?..)
    }

    fn slice(&self, start: usize, end: usize) -> Option<&'s str> {
        self.sentence
            .get(*self.bytes.get(start)?..*self.bytes.get(end)?)
    }

    /// Ends a sentence or a bracketed part, or a clause (、) unless
    /// `commas`: a slot doesn't reach past it (は実行され、テストが,
    /// は(実装対象によりますが).
    fn stop(&self, p: usize, commas: bool) -> bool {
        match self.chars.get(p) {
            Some('、' | '，') => !commas,
            Some(c) => "。！？!?\n()（）「」『』".contains(*c),
            None => false,
        }
    }

    /// Words starting in `start..end`.
    fn words_in(&self, start: usize, end: usize) -> usize {
        self.word_starts
            .iter()
            .filter(|&&s| start <= s && s < end)
            .count()
    }

    /// Whether `piece` is written at `p`, ending on an edge; the end.
    fn literal_at(&self, p: usize, piece: &str) -> Option<usize> {
        let end = p + piece.chars().count();
        (self.slice(p, end)? == piece && self.can_end(p, end)).then_some(end)
    }

    /// Whether `piece` is at `p` as written or conjugated (しか〜ない with
    /// なかった), ending on an edge; the end.
    fn conjugated_at(&self, p: usize, piece: &str) -> Option<usize> {
        if let Some(end) = self.literal_at(p, piece) {
            return Some(end);
        }
        // A conjugation rewrites the ending only: the text starts like the
        // piece less its last char.
        let head: String = {
            let mut c: Vec<char> = piece.chars().collect();
            c.pop();
            c.into_iter().collect()
        };
        let rest = self.from(p)?;
        if !rest.starts_with(&head) {
            return None;
        }
        let mut deinflector = deinflect::Deinflector::default();
        let longest = (self.len() - p).min(MAX_PATTERN_CHARS);
        (1..=longest).rev().find_map(|n| {
            let end = p + n;
            if !self.can_end(p, end) {
                return None;
            }
            let surface = self.slice(p, end)?;
            deinflector.run(surface).any(|f| f == piece).then_some(end)
        })
    }

    /// The pieces of a slot pattern found from `start`, each as
    /// `(start, len)`: the first at `start`, each next one the nearest
    /// after a slot of one to [`MAX_SLOT_WORDS`] words. The last piece may
    /// be conjugated.
    fn slots_at(
        &self,
        start: usize,
        pieces: &[String],
        commas: bool,
    ) -> Option<Vec<(usize, usize)>> {
        let (first, rest) = pieces.split_first()?;
        let first_end = if rest.is_empty() {
            self.conjugated_at(start, first)?
        } else {
            self.literal_at(start, first)?
        };
        let mut spans = vec![(start, first_end - start)];
        let mut at = first_end;
        for (i, piece) in rest.iter().enumerate() {
            let last = i + 1 == rest.len();
            let mut found = None;
            for p in at + 1..self.len() {
                if self.stop(p - 1, commas) || self.words_in(at, p) > MAX_SLOT_WORDS {
                    break;
                }
                if !self.can_start(p) {
                    continue;
                }
                let end = if last {
                    self.conjugated_at(p, piece)
                } else {
                    self.literal_at(p, piece)
                };
                if let Some(end) = end {
                    found = Some((p, end));
                    break;
                }
            }
            let (p, end) = found?;
            spans.push((p, end - p));
            at = end;
        }
        Some(spans)
    }
}

#[cfg(test)]
mod tests;
