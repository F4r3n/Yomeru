//! Conjugations read from the words' deinflection (passive, causative).

use crate::*;

/// Whether the verb `base` (働かせる) is the causative of another
/// dictionary verb (働く): then the chars the two share.
pub(crate) fn lexical_causative(
    deinflector: &mut deinflect::Deinflector,
    base: &str,
) -> Option<usize> {
    if !(base.ends_with("せる") || base.ends_with("させる")) {
        return None;
    }
    // Unless the dictionary's first sense of it isn't "make" or "let":
    // 合わせる "to match", 知らせる "to notify", 見せる "to show" are
    // verbs of their own, 働かせる "to make someone work" a causative.
    let own = jmdict_core::lookup(base).iter().any(|e| {
        segment::classes(e).contains(Class::Verb)
            && (e.kanji_forms.iter().any(|f| f.text.as_str() == base)
                || e.reading_forms.iter().any(|f| f.text.as_str() == base))
            && e.senses.first().is_some_and(|s| {
                !s.glosses.iter().any(|g| {
                    let g = g.text.to_lowercase();
                    [
                        "make ",
                        "let ",
                        "cause",
                        "allow",
                        "force",
                        "have someone",
                        "keep ",
                    ]
                    .iter()
                    .any(|k| g.contains(k))
                })
            })
    });
    if own {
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
pub(crate) fn lexical_potential(base: &str) -> bool {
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
    let verbs = |t: &str| {
        jmdict_core::lookup(t)
            .into_iter()
            .filter(|e| segment::classes(e).contains(Class::Verb))
    };
    !verbs(base).any(segment::transitive) && verbs(&verb).any(segment::transitive)
}

/// Whether the potential of the godan `base` is better read another way:
/// `Some(true)` when it is also the passive of a transitive verb (刺さる's
/// 刺される is 刺す's passive, 抜かる's 抜かれる 抜く's), `Some(false)` when
/// JMdict lists it as a transitive verb of its own that isn't "can" and it
/// has an object (宿題をすませた, 話を聞かせて; 行ける, 思える stay).
pub(crate) fn potential_read_otherwise(base: &str, object: bool) -> Option<bool> {
    const ROWS: [(char, char, char); 9] = [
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
    // The verbs spelled `t`. A fn, not a closure: its iterator borrows `t`.
    fn verbs(t: &str) -> impl Iterator<Item = &'static segment::Entry> + '_ {
        jmdict_core::lookup(t).into_iter().filter(move |e| {
            segment::classes(e).contains(Class::Verb)
                && (e.kanji_forms.iter().any(|f| f.text.as_str() == t)
                    || e.reading_forms.iter().any(|f| f.text.as_str() == t))
        })
    }
    let chars: Vec<char> = base.chars().collect();
    // 刺さる: a-row kana, then る.
    if let [stem @ .., a, 'る'] = chars.as_slice()
        && !stem.is_empty()
        && let Some(&(u_row, _, _)) = ROWS.iter().find(|(_, _, r)| r == a)
    {
        let other: String = stem.iter().chain([&u_row]).collect();
        if verbs(&other).any(segment::transitive) {
            return Some(true);
        }
    }
    if !object {
        return None;
    }
    let (last, stem) = chars.split_last()?;
    let &(_, e_row, _) = ROWS.iter().find(|(u, _, _)| u == last)?;
    let own: String = stem.iter().chain([&e_row, &'る']).collect();
    verbs(&own)
        .any(|e| {
            segment::transitive(e)
                && e.senses.first().is_some_and(|s| {
                    !s.glosses.iter().any(|g| {
                        let g = g.text.to_lowercase();
                        ["able", "can ", "possible", "potential"]
                            .iter()
                            .any(|k| g.contains(k))
                    })
                })
        })
        .then_some(false)
}

impl Analyzer<'_> {
    /// The conjugation points of each conjugated word, on its ending. A
    /// causative-passive word shows that point, not causative and passive
    /// besides.
    pub(crate) fn conjugation_matches(&self, chars: &[char], words: &[Word]) -> Vec<GrammarMatch> {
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
            // あえて: the adverb 敢えて, not あう's potential.
            let surface: String = chars.iter().skip(w.start).take(w.len).collect();
            if reasons.contains(Reason::Potential)
                && jmdict_core::lookup(&surface).iter().any(|e| {
                    segment::classes(e).contains(Class::Adverb)
                        && (e.kanji_forms.iter().any(|f| f.text.as_str() == surface)
                            || e.reading_forms.iter().any(|f| f.text.as_str() == surface))
                })
            {
                reasons = reasons.iter().filter(|r| *r != Reason::Potential).collect();
            }
            if reasons.contains(Reason::Potential)
                && !reasons.contains(Reason::Passive)
                && let Some(passive) = potential_read_otherwise(&w.base, object)
            {
                reasons = reasons.iter().filter(|r| *r != Reason::Potential).collect();
                if passive {
                    reasons = reasons.union(Reasons::of(&[Reason::Passive]));
                }
            }
            // A command ends its sentence, or is quoted (自作せよと, 来い
            // よ): 含め、 and 刺され、 mid-sentence are stems.
            let end = w.start + w.len;
            // Two chars hold the longest of the quote's words (って).
            let next: String = chars.iter().skip(end).take(2).collect();
            let commands = chars.get(end).is_none_or(|c| "。！？!?」…』".contains(*c))
                || ["と", "って", "よ", "や", "ね"]
                    .iter()
                    .any(|k| next.starts_with(k));
            if reasons.contains(Reason::Imperative) && !commands {
                reasons = reasons
                    .iter()
                    .filter(|r| *r != Reason::Imperative)
                    .collect();
            }
            if reasons.is_empty() {
                continue;
            }
            // The plain past and negative are a plain verb's: not an
            // adjective's (楽しかった) or the copula's (だった), whose points
            // are their own, nor a polite one's (ました, ません: ます), nor
            // inside another form (見られた, 食べていた, 食べたかった).
            let plain = w.class == Class::Verb
                && reasons
                    .iter()
                    .all(|r| matches!(r, Reason::Past | Reason::Negative));
            let fits = |f: Inflection| match f {
                Inflection::Past | Inflection::Negative if !plain => false,
                // The negative past is the past's: なかった is one of its forms.
                Inflection::Negative if reasons.contains(Reason::Past) => false,
                _ => reasons.contains_all(f.reasons()),
            };
            let mut entries: Vec<Arc<GrammarEntry>> = Vec::new();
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
}
