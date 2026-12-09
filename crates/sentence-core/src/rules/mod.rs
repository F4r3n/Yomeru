//! Readings the matchers find that the words around them rule out or
//! change.

use crate::*;

mod strays;

/// Whether the と ending at `end` quotes: a verb of saying, thinking or
/// naming follows it (いいと言う, ケンと呼ぶ, 言われる too: the base is
/// 言う), maybe past adverbs, a 、 and the subject (としばしば言われる,
/// と、私はふと思った). `talk` counts 話す,
/// which may be "with" (友達と話す).
pub(crate) fn quotes_at(chars: &[char], words: &[Word], end: usize, talk: bool) -> bool {
    // After a verb or adjective, と can't be "with": 話す quotes too
    // (悪かったと話し), and so does any する verb or 見る right after it
    // (起こったと報道されている, あると見ていた): a report's verbs are too
    // many to list.
    let after_predicate = words.iter().any(|w| {
        w.start + w.len + 1 == end
            && matches!(w.class, Class::Verb | Class::Adjective | Class::Auxiliary)
    });
    // ものと見ている, ものと受け止めた: "take it that", any verb quotes.
    let after_mono = end >= 3 && chars.get(end - 3..end - 1) == Some(&['も', 'の'][..]);
    let after_predicate = after_predicate || after_mono;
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
    // Beyond the list, a verb whose first sense says, thinks, judges,
    // expects or finds out (と見込まれている, と断言した, とわかった):
    // and not "with" (新品と交換, 友達と相談) or "when" (押すと開く).
    const SAYING: [&str; 50] = [
        "to say",
        "to think",
        "to consider",
        "to believe",
        "to expect",
        "to anticipate",
        "to count on",
        "estimat",
        "assert",
        "declar",
        "judg",
        "conclu",
        "report",
        "announc",
        "to state",
        "statement",
        "to claim",
        "suppos",
        "assum",
        "presum",
        "to guess",
        "suspect",
        "understand",
        "realiz",
        "predict",
        "to call",
        "explain",
        "explanation",
        "comment",
        "to insist",
        "to admit",
        "to deny",
        "conjectur",
        "infer",
        "convict",
        "confiden",
        "to hope",
        "to doubt",
        "criticiz",
        "blame",
        "condemn",
        "persua",
        "indicat",
        "to be aware",
        "to find out",
        "worry",
        // The nouns of する verbs: 期待, 供述.
        "expectation",
        "anticipation",
        "testimony",
        "deposition",
    ];
    // Not "X as Y" (人格者とみなす "regard (as)", "consider (to be)"):
    // there と is the particle.
    let says = |w: &Word| {
        w.entry.is_some_and(|e| {
            e.senses.iter().take(1).any(|sense| {
                // One pass: a gloss saying it, and none "regard (as)".
                let (mut saying, mut as_) = (false, false);
                for g in sense.glosses.iter() {
                    let g = g.text.as_str().to_lowercase();
                    as_ |= g.contains("(as)") || g.contains("(to be)");
                    saying |= SAYING.iter().any(|k| g.contains(k));
                }
                saying && !as_
            })
        })
    };
    // ものと交換する, ものと違う: "with", not a quote.
    const WITH: [&str; 12] = [
        "exchange", "replac", "swap", "compar", "differ", "similar", "resembl", "mix", "combin",
        "match", "marry", "consult",
    ];
    let with = |w: &Word| {
        w.entry.is_some_and(|e| {
            e.senses.first().is_some_and(|sense| {
                sense.glosses.iter().any(|g| {
                    let g = g.text.as_str().to_lowercase();
                    WITH.iter().any(|k| g.contains(k))
                })
            })
        })
    };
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
                        && (w.class == Class::Verb || w.reasons.contains(Reason::SuruStem))
                        && ((after_predicate
                            && (w.reasons.contains(Reason::SuruStem)
                                || w.base == "見る"
                                || after_mono)
                            && !(after_mono && with(w)))
                            // 乗員と見られる "taken to be": 見る's passive.
                            || (["見る", "みる"].contains(&w.base.as_str())
                                && w.reasons.contains(Reason::Passive))))
                    || ((at == end || chars.get(end) == Some(&'も'))
                        && (w.class == Class::Verb || w.reasons.contains(Reason::SuruStem))
                        && says(w)))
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
    // とのこと, との認識 after a predicate; 」などと.
    if end > 0
        && chars.get(end - 1) == Some(&'と')
        && ((after_predicate && chars.get(end) == Some(&'の'))
            || (end >= 4 && chars.get(end - 4..end - 1) == Some(&['」', 'な', 'ど'][..])))
    {
        return true;
    }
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
            let mut next = words.iter().find(|n| n.start == at + w.len);
            // テレビ朝日などは報じた: など between the subject and は.
            if let Some(n) = next
                && n.class == Class::Particle
                && n.base == "など"
                && let Some(after) = words.iter().find(|a| a.start == n.start + n.len)
                && after.class == Class::Particle
                && ["は", "が", "も"].contains(&after.base.as_str())
            {
                at += n.len;
                next = Some(after);
            }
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
pub(crate) fn drop_misreads(text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
    let adverbs: Vec<(usize, usize)> = grammar
        .iter()
        .filter(|m| m.entries.iter().any(|e| e.id == PointId::KuAdverb))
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
        m.entries.retain(|e| match e.id {
            PointId::NiParticle => !adverbs.iter().any(|&(s, l)| s <= m.start && end <= s + l),
            PointId::YouNiPurpose => !match &head {
                Head::Word { word: w, .. } => {
                    w.reasons.contains(Reason::Past)
                        || (w.class == Class::Prenominal && w.base.ends_with('の'))
                }
                _ => false,
            },
            PointId::AmariNai => matched.contains("ない") || negative_after(end),
            PointId::Kamoshirenai | PointId::KaMoQuestionWords => !words.iter().any(|w| {
                let w_end = w.start + w.len;
                (w.start < m.start && m.start < w_end) || (w.start < end && end < w_end)
            }),
            // あれ of あれば, a verb's form; not その of そのよう.
            PointId::KoSoADo => !words
                .iter()
                .any(|w| !w.reasons.is_empty() && w.start <= m.start && end <= w.start + w.len),
            _ => true,
        });
    }
    grammar.retain(|m| !m.entries.is_empty());
}

/// Whether the noun phrase ending at `at` names its clause's topic: back
/// to the clause's start (or a 、), a は after a noun or の (船体は,
/// 死亡したのは) with only nouns, numbers, の and verbs or adjectives that
/// modify a noun between it and `at` (貧困層の住民が暮らす地域): no
/// particle that would take a verb of its own (を, に, で, へ, と, から).
pub(crate) fn topic_names(chars: &[char], words: &[Word], at: usize) -> bool {
    // 約60mで: digits and Latin letters the lattice leaves out.
    let bare = at > 0
        && chars
            .get(at - 1)
            .is_some_and(|c| c.is_numeric() || c.is_ascii_alphabetic() || "％%".contains(*c));
    match words.iter().rfind(|w| w.start + w.len == at) {
        Some(last) if !matches!(last.class, Class::Noun | Class::Suffix | Class::Unknown) => {
            return false;
        }
        None if !bare => return false,
        _ => {}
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
                // 満床で: も marks the topic too.
                "は" | "も" => {
                    topic = true;
                    break;
                }
                // 25歳と52歳の男性で: と joining nouns.
                "の" | "が" | "と" => {}
                _ => return false,
            }
        }
    }
    topic
}

impl Analyzer<'_> {
    /// ませんか invites only to do something one chooses to: on a verb of
    /// receiving or a potential (いただけませんか, もらえませんか: a
    /// request) or one nobody chooses (ありませんか, わかりませんか: a
    /// question), it is ます's negative and a question か; so it is after
    /// ている (知っていませんか: "don't you know?").
    pub(crate) fn unask_invitations(
        &self,
        text: &Text<'_>,
        words: &[Word],
        grammar: &mut Vec<GrammarMatch>,
    ) {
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
            if !m.entries.iter().any(|e| e.id == PointId::MasenKa) || m.len != 4 {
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
            m.entries.retain(|e| e.id != PointId::MasenKa);
            let entries = |ids: &[PointId]| -> Vec<Arc<GrammarEntry>> {
                ids.iter().filter_map(|&id| self.dict.by_id(id)).collect()
            };
            for (start, len, ids) in [
                (m.start, 3, &[PointId::Masu][..]),
                (
                    m.start + 3,
                    1,
                    &[PointId::KaParticle, PointId::QuestionKa][..],
                ),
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
    pub(crate) fn try_to(&self, text: &Text<'_>, words: &[Word], grammar: &mut Vec<GrammarMatch>) {
        let (try_to, wont, mean_to) = (
            self.dict.by_id(PointId::YouToSuru),
            self.dict.by_id(PointId::YouToShinai),
            self.dict.by_id(PointId::YouToOmou),
        );
        let mut taken = Vec::new();
        for m in grammar.iter_mut() {
            let think = m.entries.iter().any(|e| e.id == PointId::ToOmou);
            if !think && !m.entries.iter().any(|e| e.id == PointId::ToSuru) {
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
                m.entries.retain(|e| e.id != PointId::ToSuru);
            }
        }
        grammar.retain(|m| {
            !m.entries.is_empty()
                && !(m.entries.iter().all(|e| e.id == PointId::YouGa)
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
    pub(crate) fn copula(&self, text: &Text<'_>, words: &[Word], grammar: &mut [GrammarMatch]) {
        let (desu, join, isnt) = (
            self.dict.by_id(PointId::Desu),
            self.dict.by_id(PointId::TeFormSequence),
            self.dict.by_id(PointId::JaNaiKa),
        );
        let ends_sentence = |at: usize| {
            text.chars
                .get(at)
                .is_none_or(|c| "。！？!?」…".contains(*c))
        };
        for m in grammar.iter_mut() {
            let only = |id: PointId| m.entries.iter().all(|e| e.id == id);
            if only(PointId::SouDaHearsay)
                && matches!(head_before(&text.chars, words, m.start), Head::Nothing)
                && text.slice(m.start, m.start + m.len) == Some("そうです")
                && let Some(e) = &desu
            {
                m.entries = vec![e.clone()];
                m.start += 2;
                m.len = 2;
                m.pieces = vec![(m.start, m.len)];
            } else if only(PointId::Desu)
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
            } else if only(PointId::DeParticle)
                && m.len == 1
                && text.chars.get(m.start + 1) == Some(&'、')
                && (words.iter().any(|w| {
                    w.start + w.len == m.start
                        && w.reasons.is_empty()
                        && w.entry
                            .is_some_and(|e| segment::classes(e).contains(Class::NaAdjective))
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
    pub(crate) fn time_words(
        &self,
        text: &Text<'_>,
        words: &[Word],
        grammar: &mut Vec<GrammarMatch>,
    ) {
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
        let go_after = self.dict.by_id(PointId::GoAfter);
        for m in grammar.iter_mut() {
            // Borrow the match's points: a branch that changes them is the
            // last thing done to the match.
            let has = |id: PointId| m.entries.iter().any(|e| e.id == id);
            let only = |id: PointId| matches!(m.entries.as_slice(), [e] if e.id == id);
            let spelled = text.slice(m.start, m.start + m.len).unwrap_or_default();
            if has(PointId::Goro) && has(PointId::Koro) {
                let keep = if time(m.start) {
                    PointId::Goro
                } else {
                    PointId::Koro
                };
                m.entries.retain(|e| e.id == keep);
            } else if only(PointId::Aida)
                // 15日間: 間 after a counted time is the length.
                && (amount(m.start)
                    || before(m.start).is_some_and(|w| {
                        w.start > 0
                            && text.chars.get(w.start - 1).is_some_and(|c| numeral(*c))
                    }))
            {
                m.entries.clear();
            } else if has(PointId::GoAfter) && has(PointId::AtoQuantity) {
                m.entries.retain(|e| e.id == PointId::GoAfter);
            } else if only(PointId::TaAtoDe)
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
            } else if only(PointId::AtoQuantity)
                && amount(m.start)
                && let Some(e) = &go_after
            {
                // 数日後: only あと's spelling fit, but after an amount.
                m.entries = vec![e.clone()];
            }
        }
        grammar.retain(|m| !m.entries.is_empty());
        // 頃 ending a word the dictionary has whole (子供の頃).
        if let Some(koro) = self.dict.by_id(PointId::Koro) {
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

    /// ないで ending a sentence, or before ね, よ, くれ, is a request
    /// with ください left out (忘れないでね, 干渉しないでくれ), not
    /// "without doing".
    pub(crate) fn ask_not(&self, chars: &[char], grammar: &mut [GrammarMatch]) {
        let Some(ask) = self.dict.by_id(PointId::NaideKudasai) else {
            return;
        };
        let ends = |at: usize| chars.get(at).is_none_or(|c| "。！？!?」』…".contains(*c));
        for m in grammar.iter_mut() {
            if !m.entries.iter().any(|e| e.id == PointId::Naide) || m.len != 3 {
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
}
