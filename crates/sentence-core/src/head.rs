//! What a point comes after (its `after` kinds), and the glosses a word's
//! first sense holds (`inside_glosses`).

use crate::*;
use japanese_utils::is_numeral;

/// What comes before a match: the word before it, with its text, or, for a
/// match starting inside a word (釣り|に行く of 釣りに行く), the text of
/// that word before it.
pub(crate) enum Head<'w> {
    Word {
        word: &'w Word,
        /// Its text as written.
        text: &'w str,
        /// A numeral comes right before it: the counter of 二|リットル,
        /// ５００００|円.
        numeral_before: bool,
        /// It follows a verb or adjective: る of 走って|る.
        after_verb: bool,
    },
    Text(&'w str),
    /// Digits, which the lattice leaves between words (１００は).
    Digits,
    /// A word in Latin letters (Claude Codeでは, AIによって): a noun.
    Latin,
    Nothing,
}

pub(crate) fn head_before<'w>(text: &Text<'w>, at: usize) -> Head<'w> {
    let chars = &text.chars;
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
            .is_some_and(|&c| c.is_ascii_alphanumeric() || matches!(c, 'Ａ'..='Ｚ' | 'ａ'..='ｚ'))
    };
    let Some(w) = text.words_in(0, at).last() else {
        return if gap_digits(0) {
            Head::Digits
        } else if latin(0) {
            Head::Latin
        } else {
            Head::Nothing
        };
    };
    let spelled = |end: usize| text.slice(w.start, end).unwrap_or_default();
    match (w.end()).cmp(&at) {
        std::cmp::Ordering::Equal => {
            let numeral_before = w
                .start
                .checked_sub(1)
                .and_then(|i| chars.get(i))
                .is_some_and(|&c| is_numeral(c) || matches!(c, '数' | '何' | '幾'));
            let after_verb = text.word_ending(w.start).is_some_and(|p| {
                matches!(p.class, Class::Verb | Class::Adjective | Class::Auxiliary)
            });
            Head::Word {
                word: w,
                text: spelled(at),
                numeral_before,
                after_verb,
            }
        }
        // A gap between it and the match: digits, or punctuation.
        std::cmp::Ordering::Less if gap_digits(w.end()) => Head::Digits,
        std::cmp::Ordering::Less if latin(w.end()) => Head::Latin,
        std::cmp::Ordering::Less => Head::Nothing,
        // The counter inside a number word: 代 of ２０代.
        std::cmp::Ordering::Greater if at == w.start + leading_digits(chars, w) => Head::Digits,
        std::cmp::Ordering::Greater => Head::Text(spelled(at)),
    }
}

/// Whether a sentence may end at `at`: the end, punctuation, a line
/// break, or a sentence-ending particle (よ, ね, さ, な, かな…) closing it.
/// 、 counts only with `comma`.
pub(crate) fn ends_here(text: &Text<'_>, at: usize, comma: bool) -> bool {
    let Some(&next) = text.chars.get(at) else {
        return true;
    };
    if next == '、' {
        return comma;
    }
    if !japanese_utils::is_japanese(next)
        || matches!(
            next,
            '。' | '！' | '？' | '!' | '?' | '」' | '』' | '）' | '…' | '・' | '〜'
        )
    {
        return true;
    }
    text.word_starting(at).is_some_and(|w| {
        ["よ", "ね", "さ", "な", "かな", "かしら", "よね"].contains(&text.word(w))
            && ends_here(text, w.end(), comma)
    })
}

/// The leads a matched form of `e` may hold its own verb stem in: あり,
/// ありえ… of ありえない (the uru point written whole). Not the start of
/// the point's own text: 得 of 得よう, に of に行く.
pub(crate) fn own_heads<'m>(
    matched: &'m str,
    e: &'m GrammarEntry,
) -> impl Iterator<Item = String> + 'm {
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
/// word: `start *ing` holds in "to start eating", not in "to start". A
/// leading `=` asks for the whole gloss: `=us` isn't in "focus".
pub(crate) fn gloss_has(gloss: &str, want: &str) -> bool {
    if let Some(whole) = want.strip_prefix('=') {
        return gloss == whole;
    }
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

/// Whether an amount ends at `at`: 三日, 二|リットル, １５, 数ヶ月.
pub(crate) fn amount_before(text: &Text<'_>, at: usize) -> bool {
    head_before(text, at).is(After::Amount)
}

/// Whether `t` starts with a numeral, or with 数, 何, 幾 before more
/// (数日, 何回, 幾つ: "some", "how many").
fn starts_amount(t: &str) -> bool {
    let mut c = t.chars();
    match c.next() {
        Some(f) if is_numeral(f) => true,
        Some(f) => "数何幾".contains(f) && c.next().is_some(),
        None => false,
    }
}

impl Head<'_> {
    /// Whether this is a word of `kind`.
    pub(crate) fn is(&self, kind: After) -> bool {
        match (self, kind) {
            // Nothing before it in its clause: the sentence's start, or
            // punctuation (では、始めましょう).
            (Head::Nothing, After::ClauseStart) => true,
            (Head::Latin, k) => matches!(k, After::NounOrDemonstrative | After::NounOrParticle),
            // An amount: a word that starts with a numeral (三十分, 一度,
            // 五つ), a word right after one (二|リットル), or digits.
            (
                Head::Word {
                    text: t,
                    numeral_before,
                    ..
                },
                After::Amount,
            ) => *numeral_before || starts_amount(t),
            (Head::Text(t), After::Amount) => starts_amount(t),
            (Head::Digits, After::Amount) => true,
            // A noun (東京のような, 雪のように), a name in katakana, or
            // この, その, あの, どの (このような).
            (Head::Word { word: w, .. }, After::NounOrDemonstrative) => {
                // こんな, そんな too (こんな風に).
                // And the particles that leave a noun one (2頭のみとなる).
                matches!(w.class, Class::Noun | Class::Suffix | Class::Unknown)
                    || (w.class == Class::Prenominal && w.base.ends_with(['の', 'な']))
                    || ["のみ", "だけ", "まで", "など", "ばかり"].contains(&w.base.as_str())
            }
            (Head::Digits, After::NounOrDemonstrative | After::NounOrParticle) => true,
            // の or その, not a noun (賢島間 is a section of a line).
            (Head::Word { word: w, .. }, After::ParticleOrDemonstrative) => {
                (w.class == Class::Particle && w.reasons.is_empty())
                    || (w.class == Class::Prenominal && w.base.ends_with(['の', 'な']))
            }
            // A noun (私の), a suffix (由利さんの), a name in katakana, or
            // a particle (東京からの): not a verb or adjective, whose の
            // explains or asks (得たのか).
            (
                Head::Word {
                    word: w,
                    after_verb,
                    ..
                },
                After::NounOrParticle,
            ) => {
                // Unconjugated (失敗した is a verb), and a suffix on a noun
                // (さん of 由利さん, not る of 走って|る).
                w.reasons.is_empty()
                    && match w.class {
                        Class::Noun | Class::Unknown | Class::Particle => true,
                        Class::Suffix => !after_verb,
                        // A noun read as an adverb (夜 of 夜型, 今日).
                        Class::Adverb => w
                            .entry
                            .is_some_and(|e| segment::classes(e).contains(Class::Noun)),
                        _ => false,
                    }
            }
            (Head::Text(t), After::NounOrParticle) => jmdict_core::lookup(t)
                .iter()
                .any(|e| spelled(e, t) && segment::classes(e).contains(Class::Noun)),
            (Head::Text(t), After::NounOrDemonstrative) => {
                ["こ", "そ", "あ", "ど"].contains(t)
                    || jmdict_core::lookup(t)
                        .iter()
                        .any(|e| spelled(e, t) && segment::classes(e).contains(Class::Noun))
            }
            // A verb, adjective or ending, conjugated or not (行くの,
            // 行ったのか, 高いの, 走って|る|の).
            (
                Head::Word {
                    word: w,
                    after_verb,
                    ..
                },
                After::Predicate,
            ) => match w.class {
                Class::Verb | Class::Adjective | Class::Auxiliary => true,
                Class::Suffix => *after_verb,
                // A な adjective's な (静かな上に).
                Class::Particle if w.base == "な" => true,
                // The copula's past and guess (日曜だったから, 来るだろうから).
                _ => {
                    !w.reasons.is_empty()
                        || ["だった", "でした", "だろう", "でしょう"].contains(&w.base.as_str())
                }
            },
            (Head::Text(t), After::Predicate) => jmdict_core::lookup(t).iter().any(|e| {
                spelled(e, t)
                    && segment::classes(e)
                        .iter()
                        .any(|c| matches!(c, Class::Verb | Class::Adjective | Class::Auxiliary))
            }),
            // An adjective's stem (寒|がる, 欲し|がる), a な adjective
            // (嫌|がる), or a verb's stem + た (行きた|がる).
            (Head::Word { text: t, .. } | Head::Text(t), After::AdjectiveStem) => {
                let is =
                    |e: &jmdict_core::segment::Entry, c: Class| segment::classes(e).contains(c);
                jmdict_core::lookup(&format!("{t}い"))
                    .iter()
                    .any(|e| is(e, Class::Adjective))
                    || jmdict_core::lookup(t)
                        .iter()
                        .any(|e| spelled(e, t) && is(e, Class::NaAdjective))
                    || t.strip_suffix('た')
                        .is_some_and(|stem| !segment::masu_stem_verbs(stem).is_empty())
            }
            (Head::Word { word: w, .. }, After::VerbPlain) => {
                (w.class == Class::Verb && w.reasons.is_empty())
                    || w.reasons == Reasons::of(&[Reason::SuruStem])
            }
            // Or text read otherwise that is a verb's stem too: 取れ, 取る's
            // command, is 取れる's stem (取れかける).
            // 来, 来る's stem, which is irregular (来そうだ).
            (Head::Word { text: t, .. } | Head::Text(t), After::MasuStem) if *t == "来" => true,
            // The み of てみたい, split off as a word of its own.
            (Head::Word { text: t, .. } | Head::Text(t), After::MasuStem) if *t == "み" => true,
            (
                Head::Word {
                    word: w, text: t, ..
                },
                After::MasuStem,
            ) => {
                w.reasons == Reasons::of(&[Reason::MasuStem])
                    // Not a particle spelling one (で, 出る's).
                    || ((w.reasons.is_empty() || w.reasons == Reasons::of(&[Reason::Imperative]))
                        && w.class != Class::Particle
                        && !segment::masu_stem_verbs(t).is_empty())
            }
            (Head::Word { word: w, .. }, After::TeForm) => w.reasons.contains(Reason::TeForm),
            // By its first sense only: 自然 is first a noun (自然と人間).
            (Head::Word { word: w, .. }, After::ToAdverb) => {
                w.reasons.is_empty() && w.entry.is_some_and(segment::to_adverb)
            }
            (Head::Word { word: w, .. }, After::SuruNoun) => {
                w.reasons.is_empty() && w.entry.is_some_and(segment::takes_suru)
            }
            (Head::Text(t), After::VerbPlain) => jmdict_core::lookup(t)
                .iter()
                .any(|e| segment::classes(e).contains(Class::Verb) && spelled(e, t)),
            // A する noun's し too (休憩し|たい), or する's own.
            (Head::Text(t), After::MasuStem) => {
                !segment::masu_stem_verbs(t).is_empty()
                    || *t == "し"
                    || t.strip_suffix('し').is_some_and(|n| {
                        jmdict_core::lookup(n)
                            .iter()
                            .any(|e| spelled(e, n) && segment::takes_suru(e))
                    })
            }
            (Head::Text(t), After::SuruNoun) => jmdict_core::lookup(t)
                .iter()
                .any(|e| segment::takes_suru(e) && spelled(e, t)),
            _ => false,
        }
    }

    /// Not a kind `after` can name: a noun or な-adjective before the な
    /// of a predicate (休みなの, 好きなのか).
    fn is_noun(&self) -> bool {
        match self {
            Head::Latin => true,
            Head::Word { word: w, .. } => {
                w.reasons.is_empty()
                    && matches!(w.class, Class::Noun | Class::NaAdjective | Class::Unknown)
            }
            _ => false,
        }
    }

    /// A verb's ます-stem: 見守り, なられ.
    fn is_masu_stem(&self) -> bool {
        matches!(self, Head::Word { word: w, .. } if w.reasons.contains(Reason::MasuStem))
    }
}

/// Whether `e` may come after `head`, where the text it matched is
/// `matched`.
pub(crate) fn fits_after(e: &GrammarEntry, head: &Head<'_>, matched: &str) -> bool {
    // A dialect sentence ending follows a whole predicate: 見守り|で isn't
    // Kansai で (へん takes 食べ|へん).
    if e.variety.is_some() && e.ends && head.is_masu_stem() {
        return false;
    }
    e.after.is_empty()
        || e.after.iter().any(|&k| head.is(k))
        // The few nouns ほど "to the extent" takes: 山ほど, どれほど.
        || (e.id == PointId::HodoExtent
            && matches!(head, Head::Word { text: "これ" | "それ" | "あれ" | "どれ" | "山", .. }))
        // The copula a noun takes before a predicate's ending (休みなの,
        // 雨だから, 学生ですから), or opening a sentence (だから、…); not
        // a dialect point (Kansai で of おい|で).
        || (e.after.contains(&After::Predicate)
            && e.variety.is_none()
            && matched.starts_with(['な', 'だ', 'で'])
            && (head.is_noun() || matches!(head, Head::Nothing)))
        // A form holding its verb: あり of ありえない, 泣く of 泣くに泣けない.
        // A key holds that verb and goes on as the text does (ありえない for
        // ありえなかった): not any stem the text opens with (抜け of
        // 抜けません for 抜く).
        || e.after.iter().any(|&k| {
            matches!(k, After::MasuStem | After::VerbPlain)
                && own_heads(matched, e).any(|lead| {
                    let next = matched[lead.len()..].chars().next();
                    Head::Text(&lead).is(k)
                        && e.keys().any(|key| {
                            key.strip_prefix(lead.as_str())
                                .is_some_and(|rest| rest.chars().next() == next)
                        })
                })
        })
}

/// The verbs `stem` is the ます-stem of, which the deinflection rules
/// don't read: 信じ (信じる), 歌い (歌う), 乗り (乗る).
pub(crate) fn masu_stem_of(stem: &str) -> Vec<String> {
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
