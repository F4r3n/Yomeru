//! Text patterns, as written or conjugated, on word edges.

use crate::*;

impl Analyzer<'_> {
    /// The longest text pattern at each point that ends where it may,
    /// less those inside a longer one.
    pub(crate) fn text_matches(&self, text: &Text<'_>, words: &[Word]) -> Vec<GrammarMatch> {
        let mut found: Vec<GrammarMatch> = Vec::new();
        for start in 0..text.len() {
            let soft_start = !text.can_start(start);
            let head = head_before(&text.chars, words, start);
            // Inside a word, but not at a compound's edge: only a suffix
            // point ending the word (新|型, 痛|み).
            let inside = soft_start && !text.soft_start(start);
            // The last kana of a plain verb (食べ|る), where a point holding
            // it starts (るところだ, ることがある): the end of the verb.
            let tail_end = text
                .holder(words, start)
                .filter(|w| {
                    w.start < start
                        && start + 1 == w.start + w.len
                        && w.class == Class::Verb
                        && w.reasons.is_empty()
                })
                .map(|w| w.start + w.len)
                .filter(|_| {
                    text.chars.get(start).is_some_and(|&c| {
                        matches!(
                            c,
                            'う' | 'く' | 'ぐ' | 'す' | 'つ' | 'ぬ' | 'ぶ' | 'む' | 'る'
                        )
                    })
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
                    && text.holder(words, p).is_some_and(|w| {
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
                && text.holder(words, start).is_some_and(|w| {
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
            let word_here = text
                .holder(words, start)
                .filter(|w| w.start == start && w.len >= 2);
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
                                .any(|e| segment::classes(e).contains(Class::Adjective))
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
            // Whether the word starting here, cut at an end, leaves a rest
            // no likely word reads: worked out once per end.
            let unread_rest: std::cell::RefCell<Vec<(usize, bool)>> = Default::default();
            let rest_unread = |w: &Word, end: usize| {
                if let Some(&(_, unread)) = unread_rest.borrow().iter().find(|(e, _)| *e == end) {
                    return unread;
                }
                let rest = text.slice(end, w.start + w.len).unwrap_or_default();
                let n = rest.chars().count();
                let unread = !segment::candidates_at(rest, 0, &segment::Costs::default())
                    .iter()
                    // A likely one: not わなかった as 悪い's.
                    .any(|c| c.len == n && c.class != Class::Unknown && c.cost <= 2000);
                unread_rest.borrow_mut().push((end, unread));
                unread
            };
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
                    && text
                        .holder(words, start)
                        .filter(|w| w.start == start)
                        .is_some_and(|w| {
                            w.entry
                                .is_none_or(|e| !segment::classes(e).contains(Class::Expression))
                        })
            };
            // Spellings that belong to another word: が + できる isn't がする
            // (準備ができたら), くれ is くれる's command, never くる's
            // (話してくれ), and よかったら, できたら after が are "if it is
            // good", "when it's done" (点数がよかったら), not "if you
            // like", "if possible".
            let misspelled = |e: &GrammarEntry, matched: &str| match e.id {
                PointId::GaSuru => words.iter().any(|w| {
                    w.start == start + 1 && ["できる", "出来る"].contains(&w.base.as_str())
                }),
                PointId::TeKuru => {
                    matched.ends_with("くれ")
                        // でき of できた is できる's, not a で-form's.
                        || (matched.starts_with("でき")
                            && words.iter().any(|w| {
                                w.start == start && ["できる", "出来る"].contains(&w.base.as_str())
                            }))
                }
                // てき of 帰ってきます is てくる's, not the casual てく's
                // stem.
                PointId::TeIku if matched.starts_with("てき") || matched.starts_with("でき") => {
                    true
                }
                // で opens ていく only after a verb's sound change (読んで
                // いく), not after a noun (飛行機で行った).
                PointId::TeIku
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
                PointId::ToWaSurprise => words.iter().any(|w| {
                    w.start == start + 2
                        && ["思う", "言う", "考える", "信じる"].contains(&w.base.as_str())
                }),
                // 上に "besides" and 〜上 "in terms of" don't follow の: 丘の
                // 上に is "on the hill" (but その上に is "besides").
                PointId::UeNi | PointId::Jou => {
                    start > 0
                        && text.chars.get(start - 1) == Some(&'の')
                        && !(start >= 2 && text.slice(start - 2, start) == Some("その"))
                }
                // 致 of 一致して: the word's own kanji, not 致す "do".
                // 結果 "as a result" closes its clause (調査の結果、, た結果,
                // 結果として), unlike the noun (結果次第, 最終結果発表).
                PointId::Kekka => {
                    !(matched.starts_with('た')
                        || matched.ends_with("として")
                        || text
                            .chars
                            .get(start + matched.chars().count())
                            .is_some_and(|&c| "、。".contains(c)))
                }
                // ところで "by the way" opens its clause: 上がるところで
                // is ところ + で.
                PointId::Tokorode => {
                    start > 0
                        && !text
                            .chars
                            .get(start - 1)
                            .is_some_and(|&c| "、。「".contains(c))
                }
                // あまり after an amount is "over" (1,200人あまりの).
                PointId::AmariNi => head.is(After::Amount),
                // The でも of "even, or something" stands for the clause's
                // が or を (子供でもわかる, お茶でも飲む): with its own が or
                // を after it, the clause makes it で + も "also in, also
                // by" (地域でも被害が発生, 集会でも勝ち名乗りを挙げた), as
                // after など (ショップなどでも). After こと it can be "even"
                // (ちょっとしたことでも理解に苦しむ).
                PointId::Demo => {
                    let end = start + 2;
                    let clause_end = text
                        .chars
                        .iter()
                        .skip(end)
                        .position(|c| "、。！？「」".contains(*c))
                        .map_or(text.chars.len(), |p| end + p);
                    ["など", "等"].iter().any(|w| {
                        text.slice(start.saturating_sub(w.chars().count()), start) == Some(*w)
                    }) || (start > 0
                        // Not after て (何としてでも) or an amount (少しでも
                        // 長く), nor before a can-do verb, whose object
                        // takes が (金持ちでもすべてのものが買える).
                        && text.chars.get(start - 1) != Some(&'て')
                        && !head.is(After::Amount)
                        && !["少し", "ちょっと", "一つ", "一人", "一度", "一日", "一瞬"]
                            .iter()
                            .any(|w| text.slice(start.saturating_sub(w.chars().count()), start) == Some(*w))
                        && !words.iter().any(|w| {
                            w.start >= end
                                && w.start < clause_end
                                && (w.reasons.contains(Reason::Potential)
                                    || ["できる", "出来る"].contains(&w.base.as_str()))
                        })
                        && words.iter().any(|w| {
                            w.class == Class::Particle
                                && ["が", "を"].contains(&w.base.as_str())
                                && w.start >= end
                                && w.start < clause_end
                        }))
                }
                // もう before one or a little is "another, more" (もう1人,
                // もう一つ, もう少し), not "already".
                PointId::Mou => {
                    let rest: String = text.chars.iter().skip(start + 2).take(2).collect();
                    // Not もう2日連続で "already two days".
                    ["少し", "ちょっと", "数", "一", "1", "１", "ひと", "いち"]
                        .iter()
                        .any(|w| rest.starts_with(w))
                }
                // The feeling's ことに follows a feeling in the past or an
                // adjective (驚いたことに, 残念なことに); after a plain verb
                // it is こと + に (働くことに同意した).
                PointId::KotoNiEmotion => {
                    matches!(&head, Head::Word { word: w, .. }
                    if w.class == Class::Verb && w.reasons.is_empty())
                        // ことにより, ことによる: "by", not "how (surprising)".
                        || text.chars.get(start + matched.chars().count()) == Some(&'よ')
                }
                // 中 after a verb is なか, "while" (調査を行う中で); before
                // の and a number, "among" (18チーム中の14位).
                PointId::ChuuJuu => {
                    let rest: String = text.chars.iter().skip(start + 1).take(2).collect();
                    // 中 after a particle stands alone: なか "inside"
                    // (業務の中で), not じゅう or ちゅう.
                    words
                        .iter()
                        .any(|w| w.start + w.len == start && w.class == Class::Particle)
                        || matches!(&head, Head::Word { word: w, .. } if w.class == Class::Verb)
                        || rest
                            .strip_prefix('の')
                            .is_some_and(|r| r.starts_with(is_numeral))
                }
                // と after an amount, right before a verb, is the result
                // "as, at" (14位と低迷, 削減と強化した), not "and", "with".
                PointId::ToParticle => {
                    head.is(After::Amount)
                        && words.iter().any(|w| {
                            w.start == start + 1
                                && (w.class == Class::Verb || w.reasons.contains(Reason::SuruStem))
                        })
                }
                // After an amount 以上の is "N or more" (50人以上の), not
                // "more than expected" (予想以上の).
                PointId::IjouNi => matched == "以上の" && head.is(After::Amount),
                // Don't-do-it な goes after a verb one can choose to do: after
                // ある, a state or a potential (必要があるな, 見えるな) it
                // marvels.
                PointId::NaProhibition => words.iter().any(|w| {
                    w.start + w.len == start
                        && (w.reasons.contains(Reason::Potential)
                            || [
                                "ある",
                                "有る",
                                "できる",
                                "出来る",
                                "わかる",
                                "分かる",
                                "見える",
                                "聞こえる",
                                "要る",
                                "違う",
                                "似合う",
                            ]
                            .contains(&w.base.as_str()))
                }),
                // After a particle, あり is a noun only before the copula or
                // the end (それもありだね "an option too"); going on, it is
                // ある's stem joining clauses (通報があり、, 情報もあり、).
                PointId::Ari => {
                    let next = text.chars.get(start + matched.chars().count());
                    matches!(&head, Head::Word { word: w, .. } if w.class == Class::Particle)
                        && !next.is_none_or(|c| "だでじか。！？!?」".contains(*c))
                }
                // より compares after what it compares with; opening a clause
                // it is the adverb "more" (、より大きな), after これ, それ
                // "from" (これより), and after a date before a verb "since"
                // (1日より施行された, 2004年より駐留している).
                PointId::YoriHouGa if matched == "より" => {
                    let before = start
                        .checked_sub(1)
                        .and_then(|i| text.chars.get(i))
                        .is_none_or(|c| "、。「」".contains(*c));
                    let demonstrative = ["これ", "それ", "ここ", "そこ"]
                        .iter()
                        .any(|w| start >= 2 && text.slice(start - 2, start) == Some(*w));
                    let verb_next = words
                        .iter()
                        .find(|w| w.start == start + 2)
                        .is_some_and(|w| {
                            w.class == Class::Verb || w.reasons.contains(Reason::SuruStem)
                        });
                    // A date's より is "from, since" (22日より、ベイルートを).
                    let date = head.is(After::Amount)
                        && text
                            .chars
                            .get(start.wrapping_sub(1))
                            .is_some_and(|c| "日月年時".contains(*c));
                    before || demonstrative || (head.is(After::Amount) && verb_next) || date
                }
                // 前に after an amount is "ago", "ahead" (10年前に, 数分前に),
                // not "before (doing)"; a bare 前 before a noun is "former"
                // (前参議院幹事長): 前 goes on with a particle (前から, 前の).
                PointId::MaeNi => {
                    let next = text.chars.get(start + matched.chars().count());
                    // Past ほど, くらい: 3週間ほど前から.
                    let around = ["ほど", "程", "くらい", "ぐらい"].iter().find_map(|w| {
                        let n = w.chars().count();
                        (start >= n && text.slice(start - n, start) == Some(*w))
                            .then(|| head_before(&text.chars, words, start - n).is(After::Amount))
                    });
                    head.is(After::Amount)
                        || around == Some(true)
                        || (matched == "前"
                            && !next.is_some_and(|c| "からのはにでまも、。".contains(*c)))
                }
                // あと "N more" goes before an amount (あと3日, あと少し):
                // その後, 夕食の後 are "after".
                PointId::AtoQuantity => {
                    // その後, この後 are "after that", dates after them or not
                    // (その後1952年に).
                    let that = ["その", "この", "あの"]
                        .iter()
                        .any(|w| start >= 2 && text.slice(start - 2, start) == Some(*w));
                    let rest: String = text
                        .chars
                        .iter()
                        .skip(start + matched.chars().count())
                        .take(3)
                        .collect();
                    that || !(rest.starts_with(is_numeral)
                        || ["少し", "ちょっと", "わずか", "一", "数", "何", "もう"]
                            .iter()
                            .any(|w| rest.starts_with(w)))
                }
                // A verb's form inside a verb that is plain (免れる): the
                // word's own spelling, unless it reads as another verb's
                // form too (取れる, 取る's potential).
                PointId::Passive | PointId::PotentialForm | PointId::Causative => {
                    words.iter().any(|w| {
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
                                        .any(|e| segment::classes(e).contains(Class::Verb))
                            })
                    })
                }
                // と before なる is the result (「…条約」となった), not a quote.
                PointId::ToQuote => words
                    .iter()
                    .any(|w| w.start == start + matched.chars().count() && w.base == "なる"),
                PointId::Itasu => words
                    .iter()
                    .any(|w| w.start < start && start < w.start + w.len),
                // み of a word with no kanji (きみ "you") isn't an adjective's.
                PointId::MiSuffix => words.iter().any(|w| {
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
                PointId::TeIku => {
                    matched.ends_with('く')
                        && text.chars.get(start + matched.chars().count()) == Some(&'れ')
                }
                // The で of ないで isn't a て-form's: しないでくれ is ないで
                // and くれ.
                PointId::TeKureru => {
                    matched.starts_with('で')
                        && start >= 2
                        && text.slice(start - 2, start) == Some("ない")
                }
                PointId::DeYokereba | PointId::Dekireba => {
                    (e.id == PointId::Dekireba || !matched.starts_with('で'))
                        && start > 0
                        && text.chars.get(start - 1) == Some(&'が')
                }
                // ったら "speaking of" follows a noun (母ったら), not the
                // middle of a word (よかったら).
                PointId::Ttara => !text.word_start(start),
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
                    && text.holder(words, end).is_some_and(|w| {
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
                    && !e.after.contains(&After::Amount)
                    && !e.formation.iter().any(|f| f.starts_with("Number"));
                if after_number {
                    return false;
                }
                // A compound verb's first half, a verb's ます-stem, is that
                // verb, not a point spelled the same (通り of 通り抜けた,
                // 通り過ぎた isn't "as"), but for a prefix point.
                let compound_head = !e.prefix
                    && text.soft(end)
                    && text.holder(words, start).is_some_and(|w| {
                        w.start == start
                            && end < w.start + w.len
                            && w.class == Class::Verb
                            && w.entry.is_some()
                    })
                    && !segment::masu_stem_verbs(text.slice(start, end).unwrap_or_default())
                        .is_empty();
                if compound_head {
                    return false;
                }
                // A compound's second half, conjugated, is the compound's own
                // ending: the point is there only if the word the dictionary
                // lists whole ends in it (走り抜く ends in 抜く; 通り抜ける
                // ends in 抜ける, not 抜く's potential).
                let matched_here = text.slice(start, end).unwrap_or_default();
                let not_its_ending = !e.keys().any(|k| k == matched_here)
                    && text.holder(words, start).is_some_and(|w| {
                        w.entry.is_some()
                            && w.start < start
                            && start < w.start + w.stem
                            && end <= w.start + w.len
                            && !e.keys().any(|k| w.base.ends_with(k))
                            // After a ます-stem: a compound verb (not 取っ of
                            // 取ってくれた, read as 取って来る's).
                            && !segment::masu_stem_verbs(
                                text.slice(w.start, start).unwrap_or_default(),
                            )
                            .is_empty()
                    });
                if not_its_ending {
                    return false;
                }
                // Inside a word the dictionary lists whole, a point with
                // `inside_glosses` only where the word's first sense says
                // it (食べかける "to start eating", not 出かける "to go
                // out", whose later "to be about to leave" is rare).
                let holder = text
                    .holder(words, start)
                    .filter(|w| w.start < start && start < w.start + w.len && w.entry.is_some());
                if holder
                    .and_then(|w| w.entry)
                    .is_some_and(|entry| !said_inside(e, entry))
                {
                    return false;
                }
                // Nor, without `inside_glosses` or an affix flag, a point
                // that takes chars of a word's own stem, the part its
                // dictionary form shares: らしい of すばらしい, たり of
                // ぴったり, 込む of 見込まれる, あり of あり金, 通り of
                // 通り過ぎた, 立て of 立てさせる. Its conjugated ending
                // (燃え|ている) is open.
                if e.inside_glosses.is_empty() && !e.suffix && !e.prefix {
                    let stem_end = |w: &Word| {
                        w.start
                            + text
                                .chars
                                .iter()
                                .skip(w.start)
                                .take(w.len)
                                .zip(w.base.chars())
                                .take_while(|(a, b)| *a == b)
                                .count()
                    };
                    // A content word, not an expression holding particles
                    // (には, これにより, そのような).
                    let content = |w: &Word| {
                        w.entry.is_some()
                            && matches!(
                                w.class,
                                Class::Noun
                                    | Class::NaAdjective
                                    | Class::Verb
                                    | Class::Adjective
                                    | Class::Adverb
                            )
                    };
                    // A word, conjugated or a verb's stem (書き|方, 太り|気味,
                    // 驚いた|ことに) too.
                    let is_word = |t: &str| {
                        let n = t.chars().count();
                        n > 0
                            && (jmdict_core::lookup_longest_match(t, n)
                                .is_some_and(|(_, l)| l == n)
                                || (!t.ends_with('っ') && !segment::masu_stem_verbs(t).is_empty()))
                    };
                    let in_stem = text.holder(words, start).is_some_and(|w| {
                        content(w)
                            && w.class != Class::Verb
                            && (w.start < start
                                && start < stem_end(w)
                                // The head before it no word (すばら, ぴっ),
                                // unlike 私|たち, 子供|らしい.
                                && !is_word(text.slice(w.start, start).unwrap_or_default()))
                    });
                    // An adverb or adjective written in kana only hides no
                    // point in its stem, whatever its later chars spell
                    // (うっ|すら, あ|えて, なん|とか), unless what comes before
                    // is a demonstrative (その|ような), a verb's form
                    // (あった|ら, やり|かねない) or ends in の (いつもの|ように).
                    let verb_form = |t: &str| {
                        t == "し"
                            || !segment::masu_stem_verbs(t).is_empty()
                            || deinflect::deinflect(t).iter().any(|f| {
                                f.text != t
                                    && jmdict_core::lookup(&f.text)
                                        .iter()
                                        .any(|e| segment::classes(e).contains(Class::Verb))
                            })
                    };
                    let kana_word = text.holder(words, start).is_some_and(|w| {
                        let head = text.slice(w.start, start).unwrap_or_default();
                        w.entry.is_some()
                            && matches!(w.class, Class::Adverb | Class::Adjective)
                            && w.start < start
                            && end <= stem_end(w)
                            && text
                                .slice(w.start, w.start + w.len)
                                .is_some_and(|t| t.chars().all(|c| ('ぁ'..='ゖ').contains(&c)))
                            && !head.ends_with('の')
                            && text.chars.get(start) != Some(&'の')
                            && !(head.chars().count() == 2
                                && ["こ", "そ", "あ", "ど"].iter().any(|d| head.starts_with(d)))
                            // どうし|たら: any end of it.
                            && !head
                                .char_indices()
                                .any(|(i, _)| {
                                    let t = &head[i..];
                                    (t == "し" || t.chars().count() > 1) && verb_form(t)
                                })
                    });
                    if in_stem || kana_word {
                        return false;
                    }
                }
                // An adjective's own suffix (熱っぽい, 未練がましい) goes there too.
                if okurigana && !e.suffix && !e.after.contains(&After::AdjectiveStem) {
                    return false;
                }
                // A point read conjugated isn't a run of particles: なよ,
                // split な|よ, isn't なる's.
                let matched_text = text.slice(start, end).unwrap_or_default();
                // The words under the point are all particles, one at least:
                // the first item, then the rest, in one pass.
                let particles_only = || {
                    let particle = |w: &Word| w.class == Class::Particle && w.reasons.is_empty();
                    let mut over = words
                        .iter()
                        .filter(|w| w.start < end && start < w.start + w.len);
                    over.next().is_some_and(particle) && over.all(particle)
                };
                let conjugated = !e.keys().any(|k| k == matched_text);
                // Nor are a word's forms that don't conjugate: つく isn't the
                // adverb つい's.
                let fixed_word = |k: &str| {
                    let entries = jmdict_core::lookup(k);
                    let fixed = |x: &&segment::Entry| {
                        !segment::classes(x).iter().any(|c| {
                            matches!(
                                c,
                                Class::Verb
                                    | Class::Adjective
                                    | Class::Auxiliary
                                    | Class::Expression
                            )
                        })
                    };
                    // One spelled `k` at least, and all of them fixed.
                    let mut spelled = entries.iter().filter(|x| {
                        x.kanji_forms.iter().any(|f| f.text.as_str() == k)
                            || x.reading_forms.iter().any(|f| f.text.as_str() == k)
                    });
                    spelled.next().is_some_and(fixed) && spelled.all(fixed)
                };
                if conjugated && e.keys().all(fixed_word) {
                    return false;
                }
                if conjugated && particles_only() {
                    return false;
                }
                // Nor is the start of a conjugated word, stopping inside it
                // (かな of かなわなかった), but for a prefix point.
                // The rest a word of its own reads as that word's split
                // (時間さえ|ない, a 冴えない misread).
                if !e.prefix
                    && text.holder(words, start).is_some_and(|w| {
                        w.start == start
                            && end < w.start + w.len
                            && !w.reasons.is_empty()
                            && rest_unread(w, end)
                    })
                {
                    return false;
                }
                // A verb's stem before its own ます is no point (あり of
                // あります).
                if text.chars.get(end) == Some(&'ま')
                    && text.holder(words, end).is_some_and(|w| {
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
        // Each match is judged against the whole list, then the list is cut
        // once: nothing is copied to read the list while it shrinks.
        let top: Vec<bool> = found
            .iter()
            .map(|m| !found.iter().any(|o| within(m, o)))
            .collect();
        // Nor a point inside the same point (れば inside ければ).
        let in_same = |m: &GrammarMatch| {
            found.iter().any(|o| {
                (o.start, o.len) != (m.start, m.len)
                    && o.start <= m.start
                    && m.start + m.len <= o.start + o.len
                    && m.entries
                        .iter()
                        .any(|e| o.entries.iter().any(|x| x.id == e.id))
            })
        };
        let hidden = |m: &GrammarMatch| {
            let shown = m.entries.iter().any(|e| NESTED_SHOWN.contains(&e.id));
            let pattern_only = m
                .entries
                .iter()
                .any(|e| [PointId::Masu, PointId::KaParticle, PointId::QuestionKa].contains(&e.id));
            let inner = text.slice(m.start, m.start + m.len).unwrap_or_default();
            let end = m.start + m.len;
            found.iter().zip(&top).any(|(o, &top)| {
                // ます of a polite word, not of ますます.
                let masu = m.entries.iter().any(|e| e.id == PointId::Masu)
                    && words.iter().any(|w| {
                        w.start <= m.start
                            && end <= w.start + w.len
                            && w.reasons.contains(Reason::Polite)
                    });
                let spelled = !masu
                    && o.entries.iter().any(|e| {
                        e.pattern.contains(inner)
                            || (!pattern_only && e.keys().any(|k| k.contains(inner)))
                    });
                // Ending it, or but for a question か (いただけますか).
                let ends = end == o.start + o.len
                    || (end + 1 == o.start + o.len && text.chars.get(end) == Some(&'か'));
                (o.start, o.len) != (m.start, m.len)
                    && (top || m.len == 1)
                    && o.start <= m.start
                    && end <= o.start + o.len
                    && !(shown && ends && !spelled)
            })
        };
        let keep: Vec<bool> = found.iter().map(|m| !in_same(m) && !hidden(m)).collect();
        let mut keep = keep.into_iter();
        found.retain(|_| keep.next().unwrap_or(true));
        found
    }
}
