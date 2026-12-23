//! Points that are a word's form (the く adverb, the さ noun).

use crate::*;

impl Analyzer<'_> {
    /// Adds the points read off the words' forms to `grammar`, the points
    /// found in the text and the conjugations.
    pub(crate) fn merge_reads(&self, text: &Text<'_>, grammar: &mut Vec<GrammarMatch>) {
        // A point read off a word's form is found that way only: its
        // pattern (く) also matches as a verb's ending (負けた as 負く).
        for m in grammar.iter_mut() {
            m.entries.retain(|e| e.reads.is_empty());
        }
        grammar.retain(|m| !m.entries.is_empty());
        // A word that is a point of its own (まったく) isn't also read
        // off its form, nor a て a longer point holds (てあげる, くて).
        let reads: Vec<GrammarMatch> = self
            .read_matches(text)
            .into_iter()
            .filter(|r| {
                !grammar.iter().any(|m| {
                    (m.start, m.len) == (r.start, r.len)
                        || (r.len == 1 && m.start <= r.start && r.start < m.end())
                })
            })
            .collect();
        grammar.extend(reads);
        self.merge_naru_stems(text, grammar);
    }

    /// Adds なる where its stem ends a clause or leads on (医者になりそうだ,
    /// 弱くなり、): the deinflection rules don't read a bare stem. On になり
    /// or くなり, as its other forms, in place of the に alone.
    fn merge_naru_stems(&self, text: &Text<'_>, grammar: &mut Vec<GrammarMatch>) {
        let Some(naru) = self.dict.by_id(PointId::Naru) else {
            return;
        };
        for w in text.words.iter().filter(|w| text.word(w) == "なり") {
            let becomes = text
                .word_ending(w.start)
                .is_some_and(|p| text.word(p) == "に" || p.reasons.contains(Reason::Adverbial));
            let start = w.start.saturating_sub(1);
            if !becomes
                || grammar
                    .iter()
                    .any(|m| m.start < w.end() && w.start < m.end())
            {
                continue;
            }
            grammar.retain(|m| (m.start, m.len) != (start, 1));
            grammar.push(GrammarMatch::new(
                start,
                w.end() - start,
                vec![naru.clone()],
                MatchKind::Text,
            ));
        }
    }

    /// The points read off a word's form ([`reads_form`]).
    fn read_matches(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        let mut out: Vec<GrammarMatch> = Vec::new();
        for w in text.words {
            for (r, e) in &self.reads {
                let Some((start, len)) = reads_form(text, w, *r) else {
                    continue;
                };
                match out
                    .iter_mut()
                    .find(|m| (m.start, m.len) == (start, len) && m.kind == MatchKind::Conjugation)
                {
                    Some(m) if !m.has(e.id) => m.entries.push(e.clone()),
                    Some(_) => {}
                    None => out.push(GrammarMatch::new(
                        start,
                        len,
                        vec![e.clone()],
                        MatchKind::Conjugation,
                    )),
                }
            }
        }
        out
    }
}

/// Whether `w` shows the form `reasons` stand for, and if so the
/// `(start, len)` in chars it shows on. Besides the reasons the lattice
/// gave the word, a word the dictionary has whole (速く, 高さ, 便利さ)
/// counts by its head.
fn reads_form(text: &Text<'_>, w: &Word, reasons: Reasons) -> Option<(usize, usize)> {
    w.entry?;
    match reasons {
        r if r == Reasons::of(&[Reason::TeForm]) => te_join(text, w),
        // Not the negative of なくては, なくちゃ (行かなく|ちゃ).
        r if r == Reasons::of(&[Reason::Adverbial]) => adverb(text, w).filter(|_| {
            !(w.class == Class::Verb
                && w.reasons.contains(Reason::Negative)
                && text
                    .word_starting(w.end())
                    .is_some_and(|n| ["ちゃ", "ては"].contains(&n.base.as_str())))
        }),
        r if r == Reasons::of(&[Reason::Nominalization]) => sa_noun(w),
        r if r == Reasons::of(&[Reason::Presumptive]) => karou(w),
        _ => w.reasons.contains_all(reasons).then_some((w.start, w.len)),
    }
}

/// An adjective's presumptive on its かろう alone, so a point spelling
/// the word (わけがなかろう) keeps it.
fn karou(w: &Word) -> Option<(usize, usize)> {
    const LEN: usize = 3; // かろう
    (w.reasons.contains(Reason::Presumptive) && w.len >= LEN).then(|| (w.end() - LEN, LEN))
}

/// The て join, of a verb or a する noun (結婚して), on the て or で alone
/// (読ん|で): the verb goes on to more of the sentence (past a comma:
/// 終わって、春が), not a request ending it (待って。, 聞いてよ).
fn te_join(text: &Text<'_>, w: &Word) -> Option<(usize, usize)> {
    let chars = &text.chars;
    let end = w.end();
    // Not a stem whose て ちゃう or とく holds (言っ|ちゃった).
    if !chars
        .get(end.checked_sub(1)?)
        .is_some_and(|c| matches!(c, 'て' | 'で'))
    {
        return None;
    }
    // A て form the dictionary lists as an adverb or a conjunction of
    // its own (極めて重要, 加えて、, 喜んで貸す) is that word, not a join,
    // unless the verb takes an object (頂点を極めて, 塩を加えて) or ends
    // a clause it doesn't open (合格を喜んで、, 彼は喜んで、). する's
    // own して stays a join.
    let clause = chars
        .get(..w.start)
        .and_then(|b| b.iter().rposition(|c| "、。！？「」".contains(*c)))
        .map_or(0, |p| p + 1);
    // Its own object is right before it: in トラックを過って横転させ,
    // the を is 横転させる's.
    let verb_use = text
        .word_ending(w.start)
        .is_some_and(|v| v.class == Class::Particle && v.base == "を")
        || (chars.get(end) == Some(&'、') && !text.words_in(clause, w.start).is_empty());
    if w.base != "する" && !verb_use && listed_as_adverb(text.word(w)) {
        return None;
    }
    // Past a comma or digits the lattice leaves out (歩いて１００分);
    // a number may be in the next word too (歩いて|１時間).
    let next = end
        + chars
            .iter()
            .skip(end)
            .take_while(|c| **c == '、' || japanese_utils::is_digit(**c))
            .count();
    let te = Reasons::of(&[Reason::TeForm]);
    let suru_te = Reasons::of(&[Reason::TeForm, Reason::SuruStem]);
    ((w.reasons == te || w.reasons == suru_te)
        && text.words_in(end, next + 1).first().is_some_and(|n| {
            !["よ", "ね", "な"].contains(&n.base.as_str())
                && !(n.start == end && te_helper(&n.base))
        }))
    .then_some((end - 1, 1))
}

/// The verbs and adjectives a て form leans on (持って|おり, 助けて|くださる,
/// 泣いて|よい): with them it is one predicate, not a sequence.
/// Not いく, くる: 歩いて行く is a sequence ("on foot").
const TE_HELPERS: [&str; 17] = [
    "いる",
    "おる",
    "ある",
    "しまう",
    "おく",
    "みる",
    "みせる",
    "くれる",
    "くださる",
    "もらう",
    "あげる",
    "やる",
    "いただく",
    "ほしい",
    "よい",
    "いい",
    "いながら",
];

/// Whether `base` (or the verb it is the stem of: おり, みせ) is one of
/// [`TE_HELPERS`].
fn te_helper(base: &str) -> bool {
    let helper = |s: &str| TE_HELPERS.contains(&s);
    helper(base)
        || helper(&format!("{base}る"))
        || segment::masu_stem_verbs(base)
            .iter()
            .any(|e| e.reading_forms.iter().any(|r| helper(r.text.as_str())))
}

/// Whether the dictionary lists `spelled` as an adverb or a conjunction
/// of its own, not a verb (極めて, 加えて).
fn listed_as_adverb(spelled: &str) -> bool {
    entries_spelled(spelled).any(|e| {
        let classes = segment::classes(e);
        !classes.contains(Class::Verb)
            && classes
                .iter()
                .any(|c| matches!(c, Class::Adverb | Class::Conjunction))
    })
}

/// The く adverb (速く), on the word, or the な adjective's に adverb
/// (静か|に), on the word and the に.
fn adverb(text: &Text<'_>, w: &Word) -> Option<(usize, usize)> {
    let next = text.word_starting(w.end());
    if becomes(next) {
        return None;
    }
    // The adverb describes the verb or adjective after it: not before の
    // or から (多くの人, 古くからの), nor before a comma or the end, where
    // く joins clauses (顔は青白く、…).
    let next = next.filter(|n| !["の", "から", "まで"].contains(&n.base.as_str()))?;
    if w.reasons.contains(Reason::Adverbial) {
        return Some((w.start, w.len));
    }
    // An adverb of its own (まったく, 全く) isn't an adjective's form,
    // though its head spells one (全い); one that is a noun too (多く,
    // 遠く) is.
    let adverb_only = w.entry.is_some_and(|e| {
        let c = segment::classes(e);
        c.contains(Class::Adverb) && !c.contains(Class::Noun)
    });
    if w.reasons.is_empty()
        && !adverb_only
        && let Some(head) = w.base.strip_suffix('く')
        // いく is 行く: いい's adverb is よく.
        && head != "い"
        && adjective_head(head, "く")
    {
        return Some((w.start, w.len));
    }
    // そのように, どのように: ように's, not an adverb.
    let na = w.reasons.is_empty()
        && !w.base.ends_with("よう")
        && w.entry.is_some_and(segment::na_adjective_first)
        && next.class == Class::Particle
        && next.base == "に";
    // Not the に of になる, にする: 容易になった is "became easy".
    (na && !becomes(text.word_starting(next.end()))).then_some((w.start, w.len + next.len))
}

/// The さ noun (高さ, 便利さ), on the word.
fn sa_noun(w: &Word) -> Option<(usize, usize)> {
    if w.reasons.contains(Reason::Nominalization) {
        return Some((w.start, w.len));
    }
    let head = w.base.strip_suffix('さ').filter(|_| w.reasons.is_empty())?;
    adjective_head(head, "さ").then_some((w.start, w.len))
}

/// Whether `next`, the word right after, is なる or する (or their stem):
/// before them the adverb form goes with the verb, 高くなる, 得なくなる,
/// 容易になる are "become …", not "…ly".
fn becomes(next: Option<&Word>) -> bool {
    // 見える too: 元気に見える "looks well" is に見える.
    let verb = |base: &str| ["なる", "成る", "為る", "する", "見える"].contains(&base);
    // なり of 得なくなり is a word of its own, but なる's stem too.
    next.is_some_and(|v| {
        verb(&v.base)
            || segment::masu_stem_verbs(&v.base).iter().any(|e| {
                e.kanji_forms.iter().any(|k| verb(k.text.as_str()))
                    || e.reading_forms.iter().any(|r| verb(r.text.as_str()))
            })
    })
}

/// Whether `head` + い is an い adjective, or for the さ noun, `head` a な
/// adjective.
fn adjective_head(head: &str, ending: &str) -> bool {
    !head.is_empty()
        && (jmdict_core::lookup(&format!("{head}い"))
            .iter()
            .any(|e| segment::classes(e).contains(Class::Adjective))
            || (ending == "さ"
                && jmdict_core::lookup(head)
                    .iter()
                    .any(|e| segment::classes(e).contains(Class::NaAdjective))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The span the form `reasons` shows on in word `i` of `sentence`.
    fn form(sentence: &str, i: usize, reasons: &[Reason]) -> Option<(usize, usize)> {
        let words = crate::tests::dict_words(sentence);
        let text = Text::new(sentence, &words);
        reads_form(&text, words.get(i)?, Reasons::of(reasons))
    }

    #[test]
    fn the_te_join_shows_on_the_te_alone() {
        assert_eq!(form("食べて行く", 0, &[Reason::TeForm]), Some((2, 1)));
        // A request ending the sentence joins nothing.
        assert_eq!(form("食べて。", 0, &[Reason::TeForm]), None);
        assert_eq!(form("食べてよ", 0, &[Reason::TeForm]), None);
    }

    #[test]
    fn the_adverb_shows_on_the_word_or_with_its_ni() {
        assert_eq!(form("高く走る", 0, &[Reason::Adverbial]), Some((0, 2)));
        assert_eq!(form("静かに走る", 0, &[Reason::Adverbial]), Some((0, 3)));
        // Before なる it is "become", not "…ly"; before の no adverb.
        assert_eq!(form("高くなる", 0, &[Reason::Adverbial]), None);
        assert_eq!(form("高くの本", 0, &[Reason::Adverbial]), None);
    }

    #[test]
    fn the_sa_noun_shows_on_the_word() {
        assert_eq!(form("高さ", 0, &[Reason::Nominalization]), Some((0, 2)));
        assert_eq!(form("本", 0, &[Reason::Nominalization]), None);
    }

    #[test]
    fn the_presumptive_shows_on_its_karou() {
        assert_eq!(form("高かろう", 0, &[Reason::Presumptive]), Some((1, 3)));
        assert_eq!(form("高い", 0, &[Reason::Presumptive]), None);
    }
}
