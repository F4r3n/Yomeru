//! Conjugations read from the words' deinflection (passive, causative).

use crate::*;

/// A godan verb's u-row kana, with its e-row and a-row ones (く, け, か).
const GODAN: [(char, char, char); 9] = [
    ('う', 'え', 'わ'),
    ('く', 'け', 'か'),
    ('ぐ', 'げ', 'が'),
    ('す', 'せ', 'さ'),
    ('つ', 'て', 'た'),
    ('ぬ', 'ね', 'な'),
    ('ぶ', 'べ', 'ば'),
    ('む', 'め', 'ま'),
    ('る', 'れ', 'ら'),
];

/// Whether `c` is an a-row kana a verb keeps for other endings too (盗ま|れた).
fn a_row(c: char) -> bool {
    "あかがさざただなばぱまらわ".contains(c)
}

/// The verbs with the spelling `t`.
fn verbs_spelled(t: &str) -> impl Iterator<Item = &'static segment::Entry> + '_ {
    entries_spelled(t).filter(|e| segment::classes(e).contains(Class::Verb))
}

/// The ichidan verb on a godan `base`'s e-row: 続く's 続ける.
fn e_row_verb(base: &str) -> Option<String> {
    let last = base.chars().last()?;
    let &(_, e, _) = GODAN.iter().find(|(u, _, _)| *u == last)?;
    Some(format!("{}{e}る", base.strip_suffix(last)?))
}

/// The godan verb whose a-row a `base` ending in る is spelled on: 刺さる's
/// 刺す.
fn u_row_verb(base: &str) -> Option<String> {
    let stem = base.strip_suffix('る')?;
    let a = stem.chars().last()?;
    let &(u, _, _) = GODAN.iter().find(|(_, _, r)| *r == a)?;
    let stem = stem.strip_suffix(a).filter(|s| !s.is_empty())?;
    Some(format!("{stem}{u}"))
}

/// Whether the verb `base` (働かせる) is the causative of another
/// dictionary verb (働く): then the chars the two share.
fn lexical_causative(deinflector: &mut deinflect::Deinflector, base: &str) -> Option<usize> {
    const CAUSE: [&str; 7] = [
        "make ",
        "let ",
        "cause",
        "allow",
        "force",
        "have someone",
        "keep ",
    ];
    if !base.ends_with("せる") {
        return None;
    }
    // Unless the dictionary's first sense of it isn't "make" or "let":
    // 合わせる "to match", 知らせる "to notify", 見せる "to show" are
    // verbs of their own, 働かせる "to make someone work" a causative.
    if verbs_spelled(base).any(|e| !first_gloss_has(e, &CAUSE)) {
        return None;
    }
    let root = deinflector
        .run_with_reasons(base)
        .filter(|(_, r)| *r == Reasons::of(&[Reason::Causative]))
        .map(|(f, _)| f.to_owned())
        .find(|f| {
            jmdict_core::lookup(f)
                .iter()
                .any(|e| segment::classes(e).contains(Class::Verb))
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
    let Some(partner) = e_row_verb(base) else {
        return false;
    };
    let verbs = |t: &str| {
        jmdict_core::lookup(t)
            .into_iter()
            .filter(|e| segment::classes(e).contains(Class::Verb))
    };
    !verbs(base).any(segment::transitive) && verbs(&partner).any(segment::transitive)
}

/// Whether the potential of the godan `base` is better read another way:
/// `Some(true)` when it is also the passive of a transitive verb (刺さる's
/// 刺される is 刺す's passive, 抜かる's 抜かれる 抜く's), `Some(false)` when
/// JMdict lists it as a transitive verb of its own that isn't "can" and it
/// has an object (宿題をすませた, 話を聞かせて; 行ける, 思える stay).
fn potential_read_otherwise(base: &str, object: bool) -> Option<bool> {
    const CAN: [&str; 4] = ["able", "can ", "possible", "potential"];
    if u_row_verb(base).is_some_and(|v| verbs_spelled(&v).any(segment::transitive)) {
        return Some(true);
    }
    if !object {
        return None;
    }
    verbs_spelled(&e_row_verb(base)?)
        .any(|e| segment::transitive(e) && !first_gloss_has(e, &CAN))
        .then_some(false)
}

/// Whether a を before `w`, in its clause, gives it an object.
pub(crate) fn has_object(text: &Text<'_>, w: &Word) -> bool {
    text.words_in(0, w.start).iter().any(|o| {
        o.base == "を"
            && !text
                .chars
                .get(o.start..w.start)
                .unwrap_or_default()
                .iter()
                .any(|c| "、。".contains(*c))
    })
}

/// Whether a command ending at `end` ends its sentence or is quoted
/// (自作せよと, 来いよ): 含め、 and 刺され、 mid-sentence are stems.
fn ends_command(chars: &[char], end: usize) -> bool {
    ends_sentence(chars, end)
        || matches!(
            chars.get(end..),
            Some(['と' | 'よ' | 'や' | 'ね', ..] | ['っ', 'て', ..])
        )
}

/// The forms `w` shows: its deinflection's, with a lexical causative's
/// causative, less the readings the sentence rules out.
fn shown_reasons(text: &Text<'_>, w: &Word, lexical: bool) -> Reasons {
    let mut reasons = w.reasons;
    if lexical {
        reasons = reasons.union(Reasons::of(&[Reason::Causative]));
    }
    if reasons.contains(Reason::Potential) {
        reasons = potential_read(text, w, reasons);
    }
    if reasons.contains(Reason::Imperative) && !ends_command(&text.chars, w.end()) {
        reasons = reasons.without(Reason::Imperative);
    }
    reasons
}

/// `reasons` with the potential read as what `w` rather is: the verb
/// 片づける, the adverb 敢えて, the passive 刺される.
fn potential_read(text: &Text<'_>, w: &Word, reasons: Reasons) -> Reasons {
    // 片づける read as 片づく's potential is the verb 片づける, when it has
    // an object (状態を片づける; 落ち着けない is "can't").
    let object = has_object(text, w);
    // あえて: the adverb 敢えて, not あう's potential.
    if (object && lexical_potential(&w.base))
        || entries_spelled(text.word(w)).any(|e| segment::classes(e).contains(Class::Adverb))
    {
        return reasons.without(Reason::Potential);
    }
    if reasons.contains(Reason::Passive) {
        return reasons;
    }
    match potential_read_otherwise(&w.base, object) {
        Some(true) => reasons
            .without(Reason::Potential)
            .union(Reasons::of(&[Reason::Passive])),
        Some(false) => reasons.without(Reason::Potential),
        None => reasons,
    }
}

/// Where `w`'s ending starts: with the verb's last kana when the form
/// changes it (泳|げます, 飲|もう), without it when it is the a-row kana
/// the verb keeps for other endings too (盗ま|れた, 書か|せた). A lexical
/// causative's, after what it shares with its own verb (働か|せた).
fn ending_start(chars: &[char], w: &Word, lexical: Option<usize>) -> usize {
    let a_row_at = |p: usize| chars.get(p).is_some_and(|&c| a_row(c));
    let last = w.end().saturating_sub(1);
    if let Some(shared) = lexical {
        let after = w.start + shared;
        return (after + usize::from(a_row_at(after))).min(last);
    }
    // する and 来る change whole (しろ, 来い, させる), and くれ is くれる's
    // command whole.
    let whole = ["する", "為る", "くる", "来る"].contains(&w.base.as_str())
        || (w.base == "くれる" && w.reasons.contains(Reason::Imperative));
    let offset = if whole {
        0
    } else if a_row_at(w.start + w.stem) {
        w.attach
    } else {
        w.stem
    };
    (w.start + offset).min(last)
}

/// Whether `t`, read as a word + する, is a kana word that only goes before
/// a noun, no form of する: ちょっとした "slight", そうした "such".
fn set_word(t: &str, w: &Word) -> bool {
    w.reasons.contains(Reason::SuruStem)
        && t.chars().all(kana_letter)
        && entries_spelled(t).any(|e| segment::classes(e).contains(Class::Prenominal))
}

/// Whether `w`, a verb JMdict also lists as a helper (はじめる, える), stands
/// alone here, after a particle or an adverb: 準備をはじめた, 大金をえた, not
/// 赤くなりはじめた.
fn main_verb(text: &Text<'_>, w: &Word) -> bool {
    w.class == Class::Auxiliary
        && w.entry
            .is_some_and(|e| segment::classes(e).contains(Class::Verb))
        && text.word_ending(w.start).is_none_or(|p| {
            // 赤く|なり|はじめた: なる's stem, read as the particle なり.
            matches!(p.class, Class::Particle | Class::Adverb) && text.word(p) != "なり"
        })
}

/// Whether `m` shows only points of the forms `of`.
fn only_inflects(m: &GrammarMatch, of: &[Inflection]) -> bool {
    m.entries.iter().all(|e| {
        matches!(&e.check, AnswerCheck::Inflection { forms }
            if forms.iter().all(|f| of.contains(f)))
    })
}

/// Adds to `grammar` the plain pasts and negatives of `hidden` no point
/// holds any more: the た of 招待に応じた, once に応じて is ruled out. A slot
/// point reaches over words and hides none.
pub(crate) fn restore_plain(
    text: &Text<'_>,
    hidden: Vec<GrammarMatch>,
    grammar: &mut Vec<GrammarMatch>,
) {
    for h in hidden {
        // 堂々とした顔つき, 安全を主眼とした法律: how it is, not what was done.
        if text.starts_at(h.start, "した")
            && text.before_is(h.start, "と")
            && !ends_sentence(&text.chars, h.end())
        {
            continue;
        }
        let held = grammar
            .iter()
            .any(|m| m.kind != MatchKind::Slots && h.start < m.end() && m.start < h.end());
        if !held {
            grammar.push(h);
        }
    }
}

impl Analyzer<'_> {
    /// Adds the words' conjugation points to `grammar`, the points found in
    /// the text, less those a point spelled as written already holds. The
    /// plain pasts and negatives left out are returned: one shows after all
    /// if the rules drop the point that holds it ([`restore_plain`]).
    pub(crate) fn merge_conjugations(
        &self,
        text: &Text<'_>,
        grammar: &mut Vec<GrammarMatch>,
    ) -> Vec<GrammarMatch> {
        let plain = |c: &GrammarMatch| {
            only_inflects(c, &[Inflection::Past, Inflection::Negative])
                || c.has(PointId::IAdjectiveForms)
        };
        // A verb form inside a conjugated word is what the word's
        // conjugation says, not what its text spells: 開催された is
        // passive, though れた also spells potential's ending.
        for m in grammar.iter_mut() {
            let in_conjugated = text
                .word_at(m.start)
                .is_some_and(|w| w.entry.is_some() && !w.reasons.is_empty() && m.end() <= w.end());
            if in_conjugated {
                m.entries
                    .retain(|e| !matches!(e.check, AnswerCheck::Inflection { .. }));
            }
        }
        grammar.retain(|m| !m.entries.is_empty());
        // A conjugation the text matching already found (させられた as
        // causative-passive's pattern) isn't shown twice.
        let mut conjugations = self.conjugation_matches(text);
        conjugations.retain(|c| {
            !grammar
                .iter()
                .any(|m| c.start < m.end() && m.start < c.end() && c.shares_point(m))
        });
        // A point spelled as written holds its command, volitional,
        // potential, past or negative form: the しろ of 雨にしろ, the ろう
        // of てやろう, the いけない of てはいけない, the た of たことがある,
        // the ない of ないでください aren't points of their own. But てくれ
        // is てくれる as a command: its くれ shows (話してくれ).
        let all_plain: Vec<GrammarMatch> =
            conjugations.iter().filter(|c| plain(c)).cloned().collect();
        conjugations.retain(|c| {
            const FIXED: [Inflection; 5] = [
                Inflection::Imperative,
                Inflection::Volitional,
                Inflection::Potential,
                Inflection::Past,
                Inflection::Negative,
            ];
            !only_inflects(c, &FIXED)
                || !grammar.iter().any(|m| {
                    m.start <= c.start
                        && c.end() <= m.end()
                        && (m.start, m.len) != (c.start, c.len)
                        && {
                            let t = text.slice(m.start, m.end()).unwrap_or_default();
                            !t.ends_with("くれ")
                                && (self.dict
                            .lookup(t)
                            .iter()
                            .any(|e| m.entries.iter().any(|x| x.id == e.id))
                            // Or conjugated itself: the いけなかった of
                            // なければいけなかった.
                            || t.contains("いけな")
                                && m.end() == c.end()
                                && m.entries
                                    .iter()
                                    .any(|e| e.keys().any(|k| k.ends_with("いけない"))))
                        }
                })
        });
        // The plain past and negative give way to any point their ending
        // overlaps, even one starting inside it: the た of 行ったことがある
        // and 降ったら is たことがある's and たら's.
        conjugations.retain(|c| {
            !plain(c)
                || !grammar
                    .iter()
                    .any(|m| c.start < m.end() && m.start < c.end())
        });
        let hidden = all_plain
            .into_iter()
            .filter(|p| !conjugations.iter().any(|c| c.start == p.start))
            .collect();
        grammar.extend(conjugations);
        hidden
    }

    /// The conjugation points of each conjugated word, on its ending. A
    /// causative-passive word shows that point, not causative and passive
    /// besides.
    pub(crate) fn conjugation_matches(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        let mut deinflector = deinflect::Deinflector::default();
        let mut out = Vec::new();
        for w in text
            .words
            .iter()
            .filter(|w| w.entry.is_some() && !oh_no(text, w))
        {
            // A causative JMdict lists as a verb of its own (働かせる,
            // 待たせる) is still one: its own verb's.
            let lexical = (!w.reasons.contains(Reason::Causative))
                .then(|| lexical_causative(&mut deinflector, &w.base))
                .flatten();
            let reasons = shown_reasons(text, w, lexical.is_some());
            let entries = self.inflection_points(text, w, reasons);
            if entries.is_empty() || set_word(text.word(w), w) {
                continue;
            }
            let start = ending_start(&text.chars, w, lexical);
            let len = w.end() - start;
            out.push(GrammarMatch::new(
                start,
                len,
                entries,
                MatchKind::Conjugation,
            ));
        }
        out
    }

    /// The points of the forms `reasons` hold on `w`, but for one a larger
    /// form they hold covers.
    fn inflection_points(
        &self,
        text: &Text<'_>,
        w: &Word,
        reasons: Reasons,
    ) -> Vec<Arc<GrammarEntry>> {
        if reasons.is_empty() {
            return Vec::new();
        }
        // The plain past and negative are a plain verb's, a noun's with
        // する too (結婚した, class noun): not an
        // adjective's (楽しかった) or the copula's (だった), whose points
        // are their own, nor a polite one's (ました, ません: ます), nor
        // inside another form (見られた, 食べていた, 食べたかった).
        let plain =
            (w.class == Class::Verb || reasons.contains(Reason::SuruStem) || main_verb(text, w))
                && reasons
                    .iter()
                    .all(|r| matches!(r, Reason::Past | Reason::Negative | Reason::SuruStem));
        let fits = |f: Inflection| match f {
            Inflection::Past | Inflection::Negative if !plain => false,
            // The negative past is the past's: なかった is one of its forms.
            Inflection::Negative if reasons.contains(Reason::Past) => false,
            _ => reasons.contains_all(f.reasons()),
        };
        // An adjective's past is its own point (寒かった), but not an
        // expression's ending in a verb's ない (思ってもみなかった).
        if w.class == Class::Adjective
            && reasons == Reasons::of(&[Reason::Past])
            && !w
                .entry
                .is_some_and(|e| segment::classes(e).contains(Class::Expression))
        {
            return self
                .dict
                .by_id(PointId::IAdjectiveForms)
                .into_iter()
                .collect();
        }
        let mut entries: Vec<Arc<GrammarEntry>> = Vec::new();
        for (f, e) in &self.inflections {
            let covered = Inflection::ALL
                .iter()
                .any(|&g| g != *f && fits(g) && g.reasons().contains_all(f.reasons()));
            if fits(*f) && !covered && !entries.iter().any(|x| x.id == e.id) {
                entries.push(e.clone());
            }
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::chars;

    /// A word of `len` chars from 0, with the stem and attach chars given.
    fn verb(base: &str, len: usize, stem: usize, attach: usize) -> Word {
        Word {
            start: 0,
            len,
            entry: None,
            base: base.to_owned(),
            reasons: Reasons::EMPTY,
            class: Class::Verb,
            stem,
            attach,
            phrase: false,
        }
    }

    #[test]
    fn a_godan_verb_has_its_e_row_and_a_row_partners() {
        assert_eq!(e_row_verb("続く").as_deref(), Some("続ける"));
        assert_eq!(e_row_verb("片づく").as_deref(), Some("片づける"));
        assert_eq!(e_row_verb("見"), None);
        assert_eq!(e_row_verb(""), None);
        assert_eq!(u_row_verb("刺さる").as_deref(), Some("刺す"));
        assert_eq!(u_row_verb("抜かる").as_deref(), Some("抜く"));
        // Nothing before the a-row kana, or no a-row kana.
        assert_eq!(u_row_verb("さる"), None);
        assert_eq!(u_row_verb("食べる"), None);
        assert!(a_row('か') && a_row('わ') && !a_row('き'));
    }

    #[test]
    fn a_command_ends_its_sentence_or_is_quoted() {
        for s in ["来い", "来い。", "来いよ", "来いって", "来いと"] {
            assert!(ends_command(&chars(s), 2), "{s}");
        }
        assert!(!ends_command(&chars("含め、た"), 2));
        assert!(!ends_command(&chars("来いた"), 2));
    }

    #[test]
    fn an_object_is_a_wo_in_the_same_clause() {
        let has = |s: &str| {
            let words = crate::tests::dict_words(s);
            let eat = words.iter().find(|w| w.base == "食べる").unwrap();
            has_object(&Text::new(s, &words), eat)
        };
        assert!(has("本を食べる"));
        assert!(!has("本を、食べる"));
        assert!(!has("本は食べる"));
    }

    #[test]
    fn the_ending_starts_where_the_form_changes_the_verb() {
        // 泳|げます: the form changes ぐ.
        assert_eq!(
            ending_start(&chars("泳げます"), &verb("泳ぐ", 4, 1, 2), None),
            1
        );
        // 盗ま|れた: ま is the a-row kana the verb keeps.
        assert_eq!(
            ending_start(&chars("盗まれた"), &verb("盗む", 4, 1, 2), None),
            2
        );
        // する changes whole.
        assert_eq!(
            ending_start(&chars("しろ"), &verb("する", 2, 0, 0), None),
            0
        );
        // 働か|せた: past what the causative shares with 働く, and its か.
        assert_eq!(
            ending_start(&chars("働かせた"), &verb("働かせる", 4, 3, 3), Some(1)),
            2
        );
        // Never the whole word.
        assert_eq!(
            ending_start(&chars("見た"), &verb("見る", 2, 5, 5), None),
            1
        );
    }
}
