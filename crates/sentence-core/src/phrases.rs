//! The words a learner sees: a phrase or expression the lattice keeps whole,
//! split into its own.

use crate::*;

/// The most chars after a phrase read along when splitting it.
const MAX_PHRASE_CONTEXT: usize = 12;

/// "Way", whose がない is "it can't be helped", not "there is no".
pub(crate) const WAY: [&str; 4] = ["仕方", "しかた", "しよう", "しょう"];

/// `words` with each phrase ([`Word::phrase`]) replaced by its words, and
/// the phrases split. `hand` is the sentence as the hand costs read it
/// ([`segment::segment_with`]): a word [`segment`] keeps whole that is
/// itself several words (のせいで, やってみる) shows the hand words in it.
/// With `expressions`, an expression both read whole shows its words too
/// where grammar crosses them ([`Analyzer::expression_words`]).
pub(crate) fn split_phrases(
    expressions: Option<&Analyzer<'_>>,
    chars: &[char],
    words: Vec<Word>,
    hand: &[Word],
) -> (Vec<Word>, Vec<Word>) {
    let mut out = Vec::with_capacity(words.len());
    let mut phrases = Vec::new();
    for w in words {
        let surface = surface(chars, &w);
        // What follows, to the end of the clause.
        let after: String = chars
            .iter()
            .skip(w.end())
            .take(MAX_PHRASE_CONTEXT)
            .take_while(|&&c| !matches!(c, '、' | '。' | '，' | '．' | '！' | '？'))
            .collect();
        let placed = |parts: Vec<Word>| -> Vec<Word> {
            parts
                .into_iter()
                .map(|p| Word {
                    start: w.start + p.start,
                    ..p
                })
                .collect()
        };
        let split = if w.phrase {
            segment::split_phrase(&surface, &after, w.reasons).map(placed)
        } else if w.class == Class::Expression {
            hand_words(&w, hand).or_else(|| {
                segment::split_demonstrative(&surface)
                    .or_else(|| expressions.and_then(|a| a.expression_words(&w, &surface)))
                    .map(placed)
            })
        } else {
            hand_words(&w, hand).or_else(|| {
                // A noun of two words and の (目の不自由): its の shows.
                matches!(w.class, Class::Noun | Class::NaAdjective)
                    .then(|| segment::split_no_compound(&surface))
                    .flatten()
                    .or_else(|| segment::split_demonstrative(&surface))
                    .map(placed)
            })
        };
        // A conjugated phrase keeps its conjugation on its last word: 気が
        // して isn't 気|が|して with the particle して.
        let split = split.filter(|parts: &Vec<Word>| {
            w.reasons.is_empty()
                || parts
                    .last()
                    .is_some_and(|p| p.reasons.contains_all(w.reasons))
        });
        match split {
            Some(parts) => {
                out.extend(parts);
                phrases.push(w);
            }
            None => out.push(w),
        }
    }
    // One the lattice read as its words (気|が|散る) is an expression too.
    if expressions.is_some() {
        for p in segment::phrases_over(chars, &out) {
            if !phrases
                .iter()
                .any(|q| q.start <= p.start && p.end() <= q.end())
            {
                phrases.push(p);
            }
        }
        phrases.sort_by_key(|p| (p.start, std::cmp::Reverse(p.len)));
    }
    join_no_way(chars, &mut out, &mut phrases);
    split_adverbs_to(&mut out);
    split_to_shi(chars, &mut out);
    split_onaji(chars, &mut out);
    (out, phrases)
}

/// The とする "suppose" and となる read after an adverb that takes と are
/// its と and する or なる: 堂々|と|した, がっくり|と|なった.
fn split_adverbs_to(words: &mut Vec<Word>) {
    let mut i = 1;
    while let (Some(prev), Some(w)) = (words.get(i - 1), words.get(i)) {
        let verb = match w.base.as_str() {
            "とする" => Some(("する", SURU)),
            "となる" => Some(("なる", 1_375_610)),
            _ => None,
        };
        let adverb = prev.end() == w.start
            && prev.reasons.is_empty()
            && prev.entry.is_some_and(segment::to_adverb);
        if let Some((base, entry)) = verb
            && adverb
        {
            let pair = to_and_verb(w, base, entry);
            words.splice(i..=i, pair);
        }
        i += 1;
    }
}

/// 仕方|が|ない as one word, as しょうがない is: its words' meanings hide
/// its own. With the polite 仕方がありません, which JMdict doesn't list.
/// Not after の: 説明の仕方がない has no way of explaining.
fn join_no_way(chars: &[char], words: &mut Vec<Word>, phrases: &mut Vec<Word>) {
    let mut from = 0;
    while let Some(start) = words.get(from).map(|w| w.start) {
        let rest = chars.get(start..).unwrap_or_default();
        let way = WAY.iter().find(|w| {
            let n = w.chars().count();
            rest.iter().take(n).copied().eq(w.chars()) && rest.get(n) == Some(&'が')
        });
        let way_of = from
            .checked_sub(1)
            .and_then(|i| words.get(i))
            .is_some_and(|w| w.end() == start && surface(chars, w) == "の");
        if way_of && way.is_some() {
            phrases.retain(|p| p.start != start);
        }
        let joined = way.filter(|_| !way_of).and_then(|way| {
            let n = way.chars().count() + 1;
            let to = words.iter().position(|w| w.start == start + n)?;
            let last = words.get(to)?;
            let polite = ["ある", "有る"].contains(&last.base.as_str());
            if !(["ない", "無い"].contains(&last.base.as_str())
                || polite && last.reasons.contains(Reason::Negative))
            {
                return None;
            }
            let base = format!("{way}がない");
            let entry = entries_spelled(&base).next()?;
            // The ない is the word's own: only ありません's politeness shows.
            let reasons = if polite {
                last.reasons.without(Reason::Negative)
            } else {
                last.reasons
            };
            let word = Word {
                start,
                len: n + last.len,
                entry: Some(entry),
                base,
                reasons,
                class: Class::Expression,
                stem: n + last.stem,
                attach: n + last.attach,
                phrase: false,
            };
            Some((to, word))
        });
        if let Some((to, word)) = joined {
            phrases.retain(|p| p.end() <= word.start || word.end() <= p.start);
            words.splice(from..=to, [word]);
        }
        from += 1;
    }
}

/// The hand words tiling `w` when they are two or more dictionary words
/// and `w`'s dictionary form is several words too (a JMdict expression, or
/// split by the hand costs): の|せい|で in のせいで,
/// やって|みろ in やってみろ, but not 話して|いる in 話している (話す is
/// one word), or a name no entry covers (加野).
fn hand_words(w: &Word, hand: &[Word]) -> Option<Vec<Word>> {
    let end = w.end();
    let first = hand.iter().position(|h| h.start == w.start)?;
    let mut parts = Vec::new();
    for h in hand.get(first..)? {
        if h.start >= end {
            break;
        }
        parts.push(h.clone());
    }
    let tiles = parts.last().is_some_and(|h| h.start + h.len == end);
    // A noun holds no conjugated word but a ます-stem (もめ|ごと):
    // みずぼうそう isn't みず (見る) and ぼうそう.
    let stem = Reasons::of(&[Reason::MasuStem]);
    let noun = w.class == Class::Noun && w.reasons.is_empty();
    // Nor is a katakana one made of scraps: ガイジン isn't ガイ and ジン.
    let scraps =
        w.base.chars().all(japanese_utils::is_katakana) && parts.iter().any(|h| h.len <= 2);
    (tiles
        && !(noun && scraps)
        && !(noun && parts.iter().any(|h| !stem.contains_all(h.reasons)))
        && w.class != Class::Unknown
        && parts.len() >= 2
        && parts.iter().all(|h| h.entry.is_some())
        && (w
            .entry
            .is_some_and(|e| segment::classes(e).contains(Class::Expression))
            || segment::segment_with(&w.base, &segment::Costs::default()).len() >= 2))
        .then_some(parts)
}

impl Analyzer<'_> {
    /// The words of expression `w`, written `surface`, that both readings
    /// keep whole (早ければ早いほどいい), so the grammar in it is found
    /// (ば〜ほど): when it isn't a point itself, as written or conjugated
    /// (によると, ですか, こういった), and a point read on it alone crosses
    /// its words (not こう of こう|いった). Positions within `surface`.
    fn expression_words(&self, w: &Word, surface: &str) -> Option<Vec<Word>> {
        // Cheapest first: most expressions are points spelled as written.
        let point = !self.dict.lookup(surface).is_empty() || !self.dict.lookup(&w.base).is_empty();
        // Though a point made polite and negative (なければなりません)
        // shows its ません.
        if point {
            if !surface.ends_with("ません") && !surface.ends_with("ませんでした") {
                return None;
            }
            return segment::split_expression(surface, "").filter(|parts| {
                parts
                    .last()
                    .is_some_and(|p| p.reasons.contains(Reason::Polite))
            });
        }
        let parts = segment::split_expression(surface, "")?;
        if self
            .dict
            .matches_at(surface, MAX_PATTERN_CHARS)
            .iter()
            .any(|&(_, n)| n == w.len)
        {
            return None;
        }
        let alone = self.read(surface, parts.clone(), &parts, false);
        let crossed = parts.iter().skip(1).any(|p| {
            alone
                .grammar
                .iter()
                .any(|m| m.start < p.start && p.start < m.end())
        });
        crossed.then_some(parts)
    }
}

/// JMdict's する.
const SURU: u32 = 1_157_170;

/// とし before ながら is と and する's stem (問題はない|と|し|ながら), not 年
/// or 都市.
fn split_to_shi(chars: &[char], words: &mut Vec<Word>) {
    let mut i = 0;
    while let (Some(w), Some(next)) = (words.get(i), words.get(i + 1)) {
        if w.len == 2
            && w.end() == next.start
            && surface(chars, w) == "とし"
            && surface(chars, next).starts_with("ながら")
        {
            let [to, shi] = to_and_verb(w, "する", SURU);
            let shi = Word {
                reasons: Reasons::of(&[Reason::MasuStem]),
                ..shi
            };
            words.splice(i..=i, [to, shi]);
        }
        i += 1;
    }
}

/// 同じよう before に or な is 同じ|ように or 同じ|よう|な, not the rare 同じる
/// "agree" in its volitional.
fn split_onaji(chars: &[char], words: &mut Vec<Word>) {
    /// The よう "like" (様).
    const YOU: u32 = 1_605_840;
    let word = |start, len, base: &str, entry, class| Word {
        start,
        len,
        entry,
        base: base.to_owned(),
        reasons: Reasons::EMPTY,
        class,
        stem: len,
        attach: len,
        phrase: false,
    };
    let mut i = 0;
    while let (Some(w), Some(next)) = (words.get(i), words.get(i + 1)) {
        if w.end() == next.start && surface(chars, w) == "同じよう" {
            let (at, same) = (w.start + 2, entries_spelled("同じ").next());
            let same = word(w.start, 2, "同じ", same, Class::NaAdjective);
            match surface(chars, next).as_str() {
                "に" => {
                    let entry = entries_spelled("ように").next();
                    let you = word(at, 3, "ように", entry, Class::Expression);
                    words.splice(i..=i + 1, [same, you]);
                }
                "な" => {
                    let entry = jmdict_core::lookup_by_sequence(YOU);
                    let you = word(at, 2, "よう", entry, Class::Noun);
                    words.splice(i..=i, [same, you]);
                }
                _ => {}
            }
        }
        i += 1;
    }
}

/// `w` as the particle と and the verb `base`, whose JMdict entry is
/// `entry`.
fn to_and_verb(w: &Word, base: &str, entry: u32) -> [Word; 2] {
    /// The particle と.
    const TO: u32 = 1_008_490;
    let to = Word {
        start: w.start,
        len: 1,
        entry: jmdict_core::lookup_by_sequence(TO),
        base: "と".to_owned(),
        reasons: Reasons::EMPTY,
        class: Class::Particle,
        stem: 1,
        attach: 1,
        phrase: false,
    };
    let verb = Word {
        start: w.start + 1,
        len: w.len - 1,
        entry: jmdict_core::lookup_by_sequence(entry),
        base: base.to_owned(),
        reasons: w.reasons,
        class: Class::Verb,
        // した keeps one char, as する's own forms do.
        stem: w.stem.saturating_sub(1).max(1),
        attach: w.attach.saturating_sub(1).max(1),
        phrase: false,
    };
    [to, verb]
}
