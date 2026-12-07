//! Points that are a word's form (the く adverb, the さ noun).

use crate::*;

impl Analyzer<'_> {
    /// The points read off a word's form ([`reads_form`]), on the whole
    /// word.
    pub(crate) fn read_matches(&self, chars: &[char], words: &[Word]) -> Vec<GrammarMatch> {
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
pub(crate) fn reads_form(
    chars: &[char],
    words: &[Word],
    i: usize,
    reasons: Reasons,
) -> Option<usize> {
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
        // A て form the dictionary lists as an adverb or a conjunction of
        // its own (極めて重要, 加えて、, 喜んで貸す) is that word, not a join,
        // unless the verb takes an object (頂点を極めて, 塩を加えて) or ends
        // a clause it doesn't open (合格を喜んで、, 彼は喜んで、). する's
        // own して stays a join.
        let clause = chars
            .get(..w.start)
            .and_then(|b| b.iter().rposition(|c| "、。！？「」".contains(*c)))
            .map_or(0, |p| p + 1);
        let before = words.iter().take(i).filter(|v| v.start >= clause);
        // Its own object is right before it: in トラックを過って横転させ,
        // the を is 横転させる's.
        let verb_use = i
            .checked_sub(1)
            .and_then(|j| words.get(j))
            .is_some_and(|v| {
                v.class == Class::Particle && v.base == "を" && v.start + v.len == w.start
            })
            || (chars.get(end) == Some(&'、') && before.count() > 0);
        let spelled: String = chars.iter().skip(w.start).take(w.len).collect();
        if w.base != "する"
            && !verb_use
            && jmdict_core::lookup(&spelled).iter().any(|e| {
                let classes = segment::classes(e);
                (e.kanji_forms.iter().any(|f| f.text.as_str() == spelled)
                    || e.reading_forms.iter().any(|f| f.text.as_str() == spelled))
                    && !classes.contains(&Class::Verb)
                    && classes
                        .iter()
                        .any(|c| matches!(c, Class::Adverb | Class::Conjunction))
            })
        {
            return None;
        }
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
