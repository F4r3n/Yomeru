//! Points found where they make no sense: one rule per kind.

use crate::*;

impl Analyzer<'_> {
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
    ///   ようにする after この, その… ("in this way"); が必要 before
    ///   とする (必要とする "to require");
    /// - と right after a closing quote mark quotes (「…」と彼は言う).
    pub(crate) fn drop_strays(
        &self,
        text: &Text<'_>,
        words: &[Word],
        grammar: &mut Vec<GrammarMatch>,
    ) {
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
            .filter(|m| m.entries.iter().any(|e| e.id == PointId::BaHodo))
            .map(|m| (m.start, m.len))
            .collect();
        let entry = |id: PointId| self.dict.by_id(id);
        // Where a さ noun ends (美しさ): its さ isn't the particle さ.
        let sa_noun_ends: Vec<usize> = grammar
            .iter()
            .filter(|m| m.entries.iter().any(|e| e.id == PointId::SaNoun))
            .map(|m| m.start + m.len)
            .collect();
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
        // is half of a doubled adverb (すら of すらすら, とき of ときどき); short points only.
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
                                && doubled(chars, w.start, end, w_end)))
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
        let mut particle: Vec<(usize, PointId)> = Vec::new();
        // と right after a closing quote mark, with no point there yet.
        for (i, c) in chars.iter().enumerate() {
            if ['」', '』'].contains(c)
                && chars.get(i + 1) == Some(&'と')
                && !grammar.iter().any(|m| m.start == i + 1)
                && let Some(e) = entry(PointId::ToQuote)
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
                && let Some(e) = m.entries.iter().find(|e| e.id == PointId::ToQuote).cloned()
            {
                m.entries = vec![e];
                continue;
            }
            let spelled = text.slice(m.start, end).unwrap_or_default().to_owned();
            let prev = before(m.start).map(text_of).unwrap_or_default();
            // Borrows the match's points: each rule below that changes them
            // goes on to the next match.
            let has = |id: PointId| m.entries.iter().any(|e| e.id == id);
            if has(PointId::KaParticle) && spelled == "か" && m.start > 0 {
                let counter = prev.starts_with('何') && prev.chars().count() > 1;
                let id = if counter {
                    Some(PointId::NanCounterKa)
                } else if question(&prev) {
                    Some(PointId::KaMoQuestionWords)
                } else {
                    None
                };
                if let Some(e) = id.and_then(entry) {
                    m.entries = vec![e];
                    continue;
                }
            }
            // 悩んでも, 選んでも, 言わないでも: a verb's ても (voiced after ん).
            if has(PointId::Demo)
                && spelled == "でも"
                && words.iter().any(|w| {
                    w.class == Class::Verb && w.start < m.start && m.start <= w.start + w.len
                })
                && let Some(e) = entry(PointId::Temo)
            {
                m.entries = vec![e];
                continue;
            }
            // 茶魔のです: a noun's の and です (んです needs な after a noun).
            if has(PointId::NDesu)
                && spelled.starts_with('の')
                && before(m.start).is_some_and(|w| {
                    w.reasons.is_empty()
                        && !matches!(
                            w.class,
                            Class::Verb | Class::Adjective | Class::NaAdjective | Class::Auxiliary
                        )
                })
                && let (Some(no), Some(desu)) = (entry(PointId::NoParticle), entry(PointId::Desu))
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
            if has(PointId::YouGa)
                && spelled.ends_with('と')
                && !chars.get(end).is_some_and(|c| "、もま".contains(*c))
                && !matches!(text.slice(end, end + 3), Some("しまい" | "すまい"))
                && let Some(e) = entry(PointId::YouToSuru)
            {
                m.entries = vec![e];
                continue;
            }
            if has(PointId::NiShite)
                && spelled == "にして"
                && chars.get(end) != Some(&'、')
                && !amount(m.start)
                && !["一瞬", "瞬時", "一夜", "一日"].contains(&prev.as_str())
                && let Some(e) = entry(PointId::NiSuru)
            {
                m.entries = vec![e];
                continue;
            }
            if (has(PointId::CommandForm) || has(PointId::TeIru))
                && (spelled.ends_with("てよ") || spelled.ends_with("でよ"))
                && ends(end)
            {
                if let Some(e) = entry(PointId::TeKudasai) {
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
                    .all(|e| e.id.as_str().starts_with("ni-") && e.pattern.ends_with('て'))
            {
                if let Some(e) = entry(PointId::NiParticle) {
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
            m.entries.retain(|e| match e.id {
                PointId::SaParticle => !inside_word(m.start) && !sa_noun_ends.contains(&end),
                PointId::NaiTo | PointId::NiIku | PointId::ToConditional => !inside_word(m.start),
                PointId::Yo => ends(end),
                // 私たちが必要とするもの: 必要とする "to require", with no がある (not 必要となる).
                PointId::HitsuyouGaAru => {
                    let keep = !(spelled.ends_with("必要")
                        && chars.get(end) == Some(&'と')
                        && chars.get(end + 1).is_some_and(|c| "すしさせ".contains(*c)));
                    if !keep && spelled.starts_with('が') {
                        particle.push((m.start, PointId::GaParticle));
                    }
                    keep
                }
                PointId::Tsui => !chars.get(end).is_some_and(|c| ['て', 'た'].contains(c)),
                PointId::Demo => !question(&prev),
                PointId::YouNiPurpose | PointId::YouNiSuru => {
                    !(m.start >= 2
                        && ["その", "この", "あの", "どの"]
                            .contains(&text.slice(m.start - 2, m.start).unwrap_or_default()))
                }
                PointId::WoMotoNi => chars.get(end) != Some(&'戻'),
                PointId::Daiichi => {
                    spelled != "第一"
                        || !chars.get(end).is_some_and(|&c| japanese_utils::is_kanji(c))
                }
                // への, からの… end in の (not 以前からある).
                PointId::ParticlePlusNo => spelled.ends_with('の'),
                // それどころか: one word.
                PointId::KoSoADo => {
                    !(spelled == "あれ" && m.start == 0 && chars.get(end) == Some(&'、'))
                        && !word_at(m.start).is_some_and(|w| {
                            w.start == m.start
                                && w.len > m.len
                                && w.entry.is_some()
                                && w.reasons.is_empty()
                                && w.class == Class::Conjunction
                        })
                }
                PointId::KotoNiEmotion => !(m.start > 0 && chars.get(m.start - 1) == Some(&'の')),
                // そんなこと, このこと: the noun "thing", nothing nominalized.
                PointId::KotoNominalizer | PointId::KotoWaGa => ![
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
                PointId::DakeNi => {
                    chars.get(end) == Some(&'、')
                        || !before(m.start).is_some_and(|w| {
                            w.reasons.is_empty() && matches!(w.class, Class::Noun | Class::Unknown)
                        })
                }
                // それには, それにも: それ and に, not "besides".
                PointId::Soreni => !chars.get(end).is_some_and(|c| ['は', 'も'].contains(c)),
                // 今週末に: the end of a time word; 末に "after (much)"
                // follows の or a past verb (努力の末に, 考えた末に).
                PointId::SueNi => {
                    spelled.starts_with(['の', 'た'])
                        || m.start == 0
                        || matches!(chars.get(m.start - 1), Some('の' | 'た' | 'だ'))
                }
                // 腹を立てた: 立てる, not 〜たて "freshly".
                PointId::Tate => {
                    !(spelled == "立て"
                        && chars.get(end).is_some_and(|c| "たてるまらず".contains(*c)))
                }
                // 準備をはじめた: the verb "begin".
                PointId::WoHajime => {
                    let keep = !chars.get(end).is_some_and(|c| "たてまるよ".contains(*c));
                    if !keep {
                        particle.push((m.start, PointId::WoParticle));
                    }
                    keep
                }
                // 何でもありません: "it's nothing".
                PointId::DeAru => {
                    !(spelled.starts_with("でも")
                        && m.start > 0
                        && chars.get(m.start - 1) == Some(&'何'))
                }
                // 君だって "even you": the question only ends a clause.
                PointId::DatteQuestion => ends(end) || chars.get(end) == Some(&'？'),
                // 堂々とした: a "-ly" word's と, not とする "assume".
                PointId::ToSuru => !before(m.start).is_some_and(|w| w.class == Class::Adverb),
                // 無駄なことだ, 思いついたことだ, ことだと思う: "it is a … thing".
                PointId::KotoDaAdvice => {
                    !(m.start > 0 && chars.get(m.start - 1) == Some(&'な')
                        || before(m.start).is_some_and(|w| w.reasons.contains(Reason::Past))
                        || (m.start > 0 && chars.get(m.start - 1) == Some(&'た'))
                        || chars.get(end) == Some(&'と'))
                }
                // 亡くなった, 重なった, 単なる: なる inside another word.
                PointId::Naru => !words.iter().any(|w| {
                    w.start < m.start
                        && m.start < w.start + w.len
                        && (w.class == Class::Prenominal
                            || ["亡くなる", "重なる", "連なる", "異なる", "生る"]
                                .contains(&w.base.as_str()))
                }),
                // 300系は、, 第2課は, 13人は…メンバーだ: a topic, not "at
                // least" (二回は歯をみがく, 100人は出席した).
                PointId::NumberWa => {
                    let number = before(m.start).map_or(m.start, |w| w.start);
                    let clause: String = chars
                        .iter()
                        .skip(end)
                        .take_while(|c| !"、。！？".contains(**c))
                        .collect();
                    !(chars.get(end) == Some(&'、')
                        || chars
                            .iter()
                            .take(number)
                            .rev()
                            .find(|c| !c.is_numeric())
                            .is_some_and(|c| *c == '第')
                        || ["だ", "である", "です", "だという", "だった"]
                            .iter()
                            .any(|k| {
                                clause.strip_suffix(k).is_some_and(|rest| {
                                    rest.chars()
                                        .last()
                                        .is_some_and(|c| !('ぁ'..='ゖ').contains(&c))
                                })
                            }))
                }
                PointId::KuAdverb => {
                    let next = text.slice(end, end + 3).unwrap_or_default();
                    !amount(m.start)
                        // 楽しくありません, 少なくない: the adjective's
                        // negative, not an adverb.
                        && !(spelled.ends_with('く')
                            && ["ない", "なかっ", "なく", "あり", "はな", "もな"]
                                .iter()
                                .any(|k| next.starts_with(k)))
                        // 駅近く, ５年近く, 遠くへ: the noun "near", "far".
                        && !(["近く", "遠く"].contains(&spelled.as_str())
                            && (before(m.start).is_some_and(|w| {
                                matches!(w.class, Class::Noun | Class::Suffix)
                                    || (w.start > 0
                                        && chars.get(w.start - 1).is_some_and(|c| c.is_numeric()))
                            }) || ["へ", "に", "の", "で", "から", "まで", "を"]
                                .iter()
                                .any(|k| next.starts_with(k))))
                }
                // 帰れるよう, いただけますよう, 遅れないよう: "so that"; the
                // volitional よう only follows a stem (食べよう).
                PointId::Volitional => {
                    !(spelled == "よう"
                        && m.start > 0
                        && (chars
                            .get(m.start - 1)
                            .is_some_and(|c| ['る', 'す'].contains(c))
                            || text.slice(m.start.saturating_sub(2), m.start) == Some("ない")))
                }
                // 計画していたもの。: news prose's "it is a case of", not
                // the casual "because" (だって寒いもの).
                PointId::MonoReason => {
                    !(spelled == "もの"
                        && !text.slice(0, m.start).is_some_and(|t| t.contains("だって"))
                        && words.iter().any(|w| {
                            w.class == Class::Particle
                                && ["を", "が"].contains(&w.base.as_str())
                                && w.start < m.start
                        }))
                }
                PointId::HodoNai => !ba_hodo.iter().any(|&(s, l)| s < end && m.start < s + l),
                PointId::Aida | PointId::AidaNi => {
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
                        particle.push((m.start, PointId::NoParticle));
                    }
                    keep
                }
                PointId::Ageru => !word_at(m.start).is_some_and(|w| {
                    w.start < m.start && !["あげる", "上げる"].contains(&w.base.as_str())
                }),
                // Xの前に is "before" for an event (食事の前に, 授業の前に) and
                // "in front of" for a place or thing (映画館の前に).
                PointId::MaeNi => {
                    !(m.start >= 1 && chars.get(m.start - 1) == Some(&'の'))
                        || before(m.start - 1).is_some_and(|w| {
                            let t = text_of(w);
                            (w.reasons.is_empty() && w.entry.is_some_and(segment::takes_suru))
                                || EVENTS.iter().any(|e| t.ends_with(e))
                        })
                }
                // 召し上がる: one verb.
                PointId::Agaru => {
                    !word_at(m.start).is_some_and(|w| w.start < m.start && w.base.starts_with('召'))
                }
                // といけない, てはいけない: "must not", not "can go".
                PointId::PotentialForm => {
                    !(m.start >= 2
                        && text.slice(m.start - 1, m.start + 3) == Some("いけない")
                        && matches!(chars.get(m.start - 2), Some('と' | 'は' | 'ゃ')))
                }
                PointId::MaPrefix => !word_at(m.start).is_some_and(|w| {
                    w.start == m.start
                        && w.entry.is_some_and(|x| {
                            x.reading_forms
                                .first()
                                .is_some_and(|r| !r.text.starts_with('ま'))
                        })
                }),
                PointId::GaSuru => {
                    let keep = SENSES.iter().any(|n| {
                        let k = n.chars().count();
                        m.start >= k && text.slice(m.start - k, m.start) == Some(n)
                    });
                    if !keep {
                        particle.push((m.start, PointId::GaParticle));
                    }
                    keep
                }
                // Running into the middle of another word (によろ of によろしく).
                PointId::NiYotte => !words.iter().any(|w| {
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
        const ENDINGS: [(Reason, PointId, &[&str]); 5] = [
            (
                Reason::Polite,
                PointId::Masu,
                &["ませんでした", "ません", "ました", "ます"],
            ),
            (
                Reason::Progressive,
                PointId::TeIru,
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
                PointId::Tai,
                &["たかった", "たくない", "たくて", "たい", "たく"],
            ),
            (
                Reason::TeIku,
                PointId::TeIku,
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
                PointId::TeKuru,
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
                        && m.entries.iter().any(|e| e.id == PointId::Passive)
                })
                && let Some(e) = entry(PointId::Passive)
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
                let id = if id == PointId::TeIru
                    && w.reasons.contains(Reason::Past)
                    && ending.contains('た')
                {
                    PointId::TeIta
                } else {
                    id
                };
                let kin: &[PointId] = match id {
                    PointId::Masu => &[PointId::Masu, PointId::Mashou],
                    PointId::TeIru | PointId::TeIta => &[PointId::TeIru, PointId::TeIta],
                    _ => &[id],
                };
                let shown = grammar.iter().chain(added.iter()).any(|m| {
                    m.start <= start
                        && start < m.start + m.len
                        && m.entries.iter().any(|e| kin.contains(&e.id))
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
        // でも the breakdown reads as で + も (地域でも被害が, see the
        // text matcher's "demo") shows its two particles.
        for w in words {
            // Not after a question word: 誰でも, どちらでも are "any".
            let after_question = words
                .iter()
                .find(|v| v.start + v.len == w.start)
                .is_some_and(|v| question(&text_of(v)));
            if w.class == Class::Particle
                && text_of(w) == "でも"
                && !after_question
                && !grammar.iter().any(|m| {
                    !m.entries.is_empty() && m.start <= w.start && w.start < m.start + m.len
                })
            {
                particle.push((w.start, PointId::DeParticle));
                particle.push((w.start + 1, PointId::MoParticle));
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
}

/// Whether `start..mid` comes again at `mid..end`, its first kana maybe voiced (ときどき).
fn doubled(chars: &[char], start: usize, mid: usize, end: usize) -> bool {
    const VOICED: &str = "がぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽ";
    const PLAIN: &str = "かきくけこさしすせそたちつてとはひふへほはひふへほ";
    let plain = |c: char| {
        VOICED
            .chars()
            .position(|v| v == c)
            .and_then(|i| PLAIN.chars().nth(i))
            .unwrap_or(c)
    };
    let (Some(a), Some(b)) = (chars.get(start..mid), chars.get(mid..end)) else {
        return false;
    };
    a.first().map(|&c| plain(c)) == b.first().map(|&c| plain(c)) && a.get(1..) == b.get(1..)
}
