//! Spellings that belong to another word than the point they spell.

use super::*;

/// Whether `w` is a verb nobody chooses to do (ある, 分かる, a potential):
/// it can't be forbidden.
fn not_chosen(w: &Word) -> bool {
    w.reasons.contains(Reason::Potential)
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
        .contains(&w.base.as_str())
}

/// Whether よく or よくも goes with the verb a な at `at` follows, which then
/// marvels at it (よく食べるな "you sure eat a lot"). Not across another verb
/// (よく切れる包丁を使うな) or a comma; a て-form belongs to the verb (よく
/// やってくれるな).
fn yoku_before(text: &Text<'_>, at: usize) -> bool {
    let Some(verb) = text.word_ending(at) else {
        return false;
    };
    let mut from = verb.start;
    for w in text.words_in(0, verb.start).iter().rev() {
        if w.end() != from {
            return false;
        }
        if ["よく", "よくも"].contains(&text.word(w)) {
            return true;
        }
        if matches!(w.class, Class::Verb | Class::Adjective) && !w.reasons.contains(Reason::TeForm)
        {
            return false;
        }
        from = w.start;
    }
    false
}

/// Whether a な at `at` can marvel or wish: after an adjective (いいな,
/// 行きたいな), the copula (きれいだな), a past or polite form (行ったな),
/// たら, だろう, のに, けど, or a verb nobody chooses to do (必要があるな).
/// Not after another verb's dictionary form (走るな "don't"), a stem (食べな
/// "eat") or a て-form (待ってな "wait").
fn marvels_after(text: &Text<'_>, at: usize) -> bool {
    const ENDINGS: [&str; 10] = [
        "た",
        "だ",
        "たら",
        "だら",
        "ない",
        "たい",
        "らしい",
        "いい",
        "だろう",
        "でしょう",
    ];
    text.word_ending(at).is_some_and(|w| {
        let t = text.word(w);
        match w.class {
            Class::Adjective => t.ends_with(['い', 'た']),
            // A noun with する (勉強したな, 参加しないな).
            _ if w.reasons.contains(Reason::SuruStem) => {
                t.ends_with(['た', 'い']) || w.reasons.contains(Reason::Polite)
            }
            Class::Verb | Class::Auxiliary | Class::Suffix | Class::Expression => {
                ENDINGS.iter().any(|e| t.ends_with(e))
                    || ["です", "ます"].contains(&t)
                    // Not さます, a verb of its own (さますな "don't wake").
                    || (t.ends_with("ます") && w.reasons.contains(Reason::Polite))
                    || (t.ends_with(['る', 'う']) && not_chosen(w))
            }
            // The copula, read as a particle in places, and clauses left
            // open (いいのにな, 暇だったらな).
            _ => [
                "だ",
                "です",
                "だろう",
                "でしょう",
                "だったら",
                "のに",
                "けど",
            ]
            .contains(&t),
        }
    })
}

/// The points of a て-form and its helper that a noun's で looks like (車で
/// 来た). Not ている: 独身でいる "stay single" is close to it.
const HELPED: [PointId; 8] = [
    PointId::TeKuru,
    PointId::TeYaru,
    PointId::TeKudasai,
    PointId::TeKureru,
    PointId::TeChoudai,
    PointId::TeMorau,
    PointId::TeAgeru,
    PointId::TeKara,
];

impl PatternStart<'_> {
    /// Whether `matched` here is another word than `e`: が + できる isn't
    /// がする (準備ができたら), くれ is くれる's command, never くる's
    /// (話してくれ), and よかったら, できたら after が are "if it is good",
    /// "when it's done" (点数がよかったら), not "if you like", "if
    /// possible".
    pub(super) fn misspelled(&self, e: &GrammarEntry, matched: &str) -> bool {
        let (text, start, head) = (self.text, self.pos, &self.head);
        let chars = &text.chars;
        let after = start + matched.chars().count();
        let word_at = |p: usize, bases: &[&str]| {
            text.word_starting(p)
                .is_some_and(|w| bases.contains(&w.base.as_str()))
        };
        let forward = |p: usize| word_at(p, &["動かす", "進める", "押す", "倒す", "出す"]);
        // でき of できた is できる's, even read as する's potential.
        let dekiru = |p: usize| text.word_start(p) && text.starts_at(p, "でき");
        match e.id {
            PointId::GaSuru => word_at(start + 1, &DEKIRU),
            // With an を it is にする's "can": 元通りにできなかった.
            PointId::NiSuru if dekiru(start + 1) => !text
                .word_starting(start + 1)
                .is_some_and(|w| has_object(text, w)),
            PointId::DeParticle => dekiru(start),
            // で|すべて: the す is the next word's.
            PointId::Desu if matched == "です" => {
                text.word_starting(start + 1).is_some_and(|w| w.len > 1)
            }
            // 目を通す "look over", 我を通す "get one's way".
            PointId::WoTooshite => ["目", "我", "意地", "筋", "袖"]
                .iter()
                .any(|w| text.before_is(start, w)),
            // The が of 元気がなかった, ことがたくさん: がる goes on in its own
            // row (がらない, がって). And ふさがる "be blocked".
            PointId::Garu => {
                !chars
                    .get(start + 1)
                    .is_some_and(|c| "らりるれろっ".contains(*c))
                    || text
                        .word_around(start)
                        .is_some_and(|w| ["ふさがる", "塞がる"].contains(&w.base.as_str()))
            }
            // The question's かい is no adjective: not か|かった, か|さ.
            PointId::KaiDai => !matched.ends_with('い'),
            // 住宅にたてこもる, 法律にたずさわる: not 足る "be worth".
            PointId::NiTaru => !["に足", "にたる", "にたり", "にたら"]
                .iter()
                .any(|t| matched.starts_with(t)),
            // 見るにつけ, 何かにつけ: not 身につける, 職につけない.
            PointId::NiTsuke => text.word_ending(start).is_some_and(|w| {
                w.class == Class::Noun
                    && !["それ", "何か", "何事", "万事", "事", "折"].contains(&text.word(w))
            }),
            // 一人につき, 一席につき, 工事中につき: not つく after a place or a
            // post (後ろにつき, トップの座につきたい).
            PointId::NiTsuki => {
                !head.is(After::Amount)
                    && ["後ろ", "の前", "横", "席", "座", "位", "職", "眠り", "床"]
                        .iter()
                        .any(|w| text.before_is(start, w))
            }
            // 太平洋上にあって "being on", 君にあって以来 "since I met you".
            PointId::NiAtte => text.before_is(start, "上") || text.starts_at(after, "以来"),
            // 風邪にかかっている: caught, not "depends on".
            PointId::NiKakatteIru => [
                "風邪",
                "かぜ",
                "流感",
                "インフルエンザ",
                "病",
                "病気",
                "症",
                "炎",
                "癌",
                "がん",
                "ガン",
                "麻痺",
                "はしか",
            ]
            .iter()
            .any(|w| text.before_is(start, w)),
            // ノブを前に動かす: forward.
            PointId::WoMaeNiShite => forward(after),
            PointId::MaeNi
                if text.before_is(start, "を")
                    && forward(after + usize::from(text.starts_at(after, "に"))) =>
            {
                true
            }
            // すぐ後に従えて: behind.
            PointId::TaAtoDe => text.starts_at(after, "従え"),
            PointId::Kakaru => !self.takes_time_or_money(),
            // 投げかける "cast at", 話しかける "speak to": to someone, not
            // "half-done".
            PointId::Kakeru => ["投げ", "話し", "呼び", "問い", "働き", "語り"]
                .iter()
                .any(|w| text.before_is(start, w)),
            // 強化, 悪化: words of their own, where 映画化, 国際化 add 化 to one.
            PointId::KaSuru => text
                .word_around(start)
                .is_some_and(|w| w.start + 1 == start),
            PointId::Kiru => start > 0 && dekiru(start - 1),
            _ if HELPED.contains(&e.id) && matched.starts_with('で') && self.de_particle() => true,
            PointId::TeKuru => {
                matched.ends_with("くれ")
                    // て来て|くれた, て来て|ほしい.
                    || ["てくれ", "てほし", "て欲し"]
                        .iter()
                        .any(|t| matched.find(t).is_some_and(|at| at > 0))
                    || dekiru(start)
            }
            // 持っていって, 出ていって: ていく's.
            PointId::TeIru if matched.starts_with("ていっ") || matched.starts_with("でいっ") => {
                true
            }
            // 傘をもっていく.
            PointId::WoMotte => text.word_starting(start + 1).is_some_and(|w| {
                w.base
                    .strip_prefix("もって")
                    .is_some_and(|rest| !rest.is_empty())
            }),
            // てき of 帰ってきます is てくる's, not the casual てく's stem.
            PointId::TeIku if matched.starts_with("てき") || matched.starts_with("でき") => {
                true
            }
            // で opens ていく only after a verb's sound change (読んで
            // いく), not after a noun (飛行機で行った).
            PointId::TeIku
                if matched.starts_with('で')
                    && (start == 0
                        || !chars
                            .get(start - 1)
                            .is_some_and(|c| ['ん', 'い'].contains(c))) =>
            {
                true
            }
            // とは before 思う, 言う… is a quote's と and は
            // (年老いてるとは思われなかった).
            PointId::ToWaSurprise => word_at(start + 2, &["思う", "言う", "考える", "信じる"]),
            // 上に "besides" and 〜上 "in terms of" don't follow の: 丘の
            // 上に is "on the hill" (but その上に is "besides").
            PointId::UeNi | PointId::Jou => {
                text.before_is(start, "の") && !text.before_is(start, "その")
            }
            // 致 of 一致して: the word's own kanji, not 致す "do".
            // 結果 "as a result" closes its clause (調査の結果、, た結果,
            // 結果として), unlike the noun (結果次第, 最終結果発表).
            PointId::Kekka => {
                !(matched.starts_with('た')
                    || matched.ends_with("として")
                    || chars.get(after).is_some_and(|&c| "、。".contains(c)))
            }
            // ところで "by the way" opens its clause: 上がるところで is
            // ところ + で.
            PointId::Tokorode => {
                start > 0 && !chars.get(start - 1).is_some_and(|&c| "、。「".contains(c))
            }
            // あまり after an amount is "over" (1,200人あまりの).
            PointId::AmariNi => head.is(After::Amount),
            PointId::Demo => self.demo_is_de_mo(),
            PointId::Ippai => self.one_cup(matched),
            PointId::MonoDa | PointId::TaMonoDa => self.a_thing(matched),
            // 彼女のもの|だから, 恐ろしいもの|でした.
            PointId::MonoDakara => {
                self.mono_of_noun() || (matched.ends_with("もので") && text.starts_at(after, "し"))
            }
            // 点 ending 交差点, 弱点: a kind of point, not "in terms of".
            PointId::Ten => {
                matched.starts_with('点') && !text.word_start(start) && text.word_end(start + 1)
            }
            // どうでもいい "who cares" is a phrase of its own.
            PointId::TeMoIi => {
                let bare = !matched.starts_with("ても") && !matched.starts_with("でも");
                text.before_is(start, "どう")
                    // Without も, で is a verb's (読んでいい), not a noun's
                    // (それでいい, 駅でよい人), and て no adjective's
                    // (安くてよい店).
                    || (bare && matched.starts_with('で') && !self.own_ending)
                    || (bare && text.before_is(start, "く"))
                    // 歩いてよく考えた: an adverb.
                    || (bare && (matched.ends_with("よく") || matched.ends_with("良く")))
            }
            // こじらせなくて良かった "glad it didn't".
            PointId::NakuteMoIi => {
                matched.starts_with("なくてよか") || matched.starts_with("なくて良か")
            }
            // ぶ of a verb before よう: 飛ぶような, not 〜ぶる's ぶよう.
            PointId::Buru => matched.starts_with("ぶよ"),
            // いら of いらいらさせる isn't 以来 conjugated.
            PointId::TeIrai => matched.starts_with("いら") && !matched.starts_with("いらい"),
            // 揃っていないか asks about a state; an invitation asks to do
            // something (行かないか).
            PointId::NaiKa => text.before_is(start, "てい") || text.before_is(start, "でい"),
            // もう before one or a little is "another, more" (もう1人,
            // もう一つ, もう少し), not "already"; not もう2日連続で "already
            // two days".
            PointId::Mou => ["少し", "ちょっと", "数", "一", "1", "１", "ひと", "いち"]
                .iter()
                .any(|w| text.starts_at(start + 2, w)),
            // The feeling's ことに follows a feeling in the past or an
            // adjective (驚いたことに, 残念なことに); after a plain verb it
            // is こと + に (働くことに同意した).
            PointId::KotoNiEmotion => {
                matches!(head, Head::Word { word: w, .. }
                    if w.class == Class::Verb && w.reasons.is_empty())
                    // ことにより, ことによる: "by", not "how (surprising)".
                    || chars.get(after) == Some(&'よ')
            }
            // 中 after a verb is なか, "while" (調査を行う中で); before の
            // and a number, "among" (18チーム中の14位). 中 after a particle
            // stands alone: なか "inside" (業務の中で), not じゅう or ちゅう.
            PointId::ChuuJuu => {
                text.word_ending(start)
                    .is_some_and(|w| w.class == Class::Particle)
                    || matches!(head, Head::Word { word: w, .. } if w.class == Class::Verb)
                    || (chars.get(start + 1) == Some(&'の')
                        && chars
                            .get(start + 2)
                            .is_some_and(|&c| japanese_utils::is_numeral(c)))
            }
            // と after an amount, right before a verb, is the result "as,
            // at" (14位と低迷, 削減と強化した), not "and", "with".
            PointId::ToParticle => {
                head.is(After::Amount)
                    && text.word_starting(start + 1).is_some_and(|w| {
                        w.class == Class::Verb || w.reasons.contains(Reason::SuruStem)
                    })
            }
            // After an amount 以上の is "N or more" (50人以上の), not "more
            // than expected" (予想以上の).
            PointId::IjouNi => matched == "以上の" && head.is(After::Amount),
            // Don't-do-it な goes after a verb one can choose to do: after
            // ある, a state or a potential (必要があるな, 見えるな) it
            // marvels.
            PointId::NaProhibition => {
                text.word_ending(start).is_some_and(not_chosen) || yoku_before(text, start)
            }
            // The short な of なあ closes a sentence, or a quoted one
            // (いいなと思う), that can't be a don't-do-it な's.
            PointId::Naa if matched == "な" => {
                !((marvels_after(text, start) || yoku_before(text, start))
                    && (ends_here(text, after, true)
                        || text.starts_at(after, "と")
                        || text.starts_at(after, "って")))
            }
            // A な adjective's な goes before a noun, or a word used like one
            // (静かな部屋, 簡単なはず, 必要なだけ): not before の, ん, よ, と…
            // (静かなのは, きれいなんだ), nor at the end.
            PointId::NaAdjective => {
                // Nor after 今 (今い is slang), or よう (どのような).
                let adjective = text.word_ending(start).is_some_and(|w| {
                    let t = text.word(w);
                    !t.ends_with("よう")
                        && !t.ends_with('様')
                        && entries_spelled(t)
                            .any(|e| segment::classes(e).contains(Class::NaAdjective))
                });
                !adjective
                    || ends_here(text, after, true)
                    || text.word_starting(after).is_none_or(|w| {
                        let t = text.word(w);
                        t.starts_with(['の', 'ん']) || ["よ", "ね", "と", "って", "か"].contains(&t)
                    })
            }
            // After a particle, あり is a noun only before the copula or the
            // end (それもありだね "an option too"); going on, it is ある's
            // stem joining clauses (通報があり、, 情報もあり、).
            PointId::Ari => {
                matches!(head, Head::Word { word: w, .. } if w.class == Class::Particle)
                    && !chars
                        .get(after)
                        .is_none_or(|c| "だでじか。！？!?」".contains(*c))
            }
            PointId::YoriHouGa if matched == "より" => self.yori_not_compared(),
            PointId::MaeNi => self.mae_not_before(matched == "前", after),
            PointId::AtoQuantity => self.ato_not_more(after),
            PointId::Passive | PointId::PotentialForm | PointId::Causative => {
                self.form_of_plain_verb(after)
            }
            // と before なる is the result (「…条約」となった), not a quote.
            PointId::ToQuote => word_at(after, &["なる"]),
            PointId::Itasu => text.word_around(start).is_some(),
            // み of a word with no kanji (きみ "you") isn't an adjective's.
            PointId::MiSuffix => text
                .word_around(start)
                .is_some_and(|w| !text.word(w).chars().any(japanese_utils::is_kanji)),
            // てく before れ is てくれ (しないでくれ).
            PointId::TeIku => matched.ends_with('く') && chars.get(after) == Some(&'れ'),
            // The で of ないで isn't a て-form's: しないでくれ is ないで and
            // くれ.
            PointId::TeKureru => matched.starts_with('で') && text.before_is(start, "ない"),
            PointId::DeYokereba | PointId::Dekireba => {
                (e.id == PointId::Dekireba || !matched.starts_with('で'))
                    && text.before_is(start, "が")
            }
            // ったら "speaking of" follows a noun (母ったら), not the middle
            // of a word (よかったら).
            PointId::Ttara => !text.word_start(start),
            _ => false,
        }
    }

    /// Whether the かかる here says what something takes: a time, an amount or
    /// a cost is right before it, but for particles and adverbs (一時間ほど
    /// かかる, お金がずいぶんかかる). Not 病気にかかる, 電話がかかる, 取りかかる.
    fn takes_time_or_money(&self) -> bool {
        const COSTS: [&str; 16] = [
            "時間",
            "金",
            "費",
            "費用",
            "料",
            "税",
            "代",
            "手間",
            "期間",
            "日数",
            "コスト",
            "年月",
            "月日",
            "くらい",
            "ぐらい",
            "全部",
        ];
        let text = self.text;
        let mut at = self.pos;
        if !text.word_start(at) {
            return false;
        }
        while let Some(w) = text.word_ending(at) {
            let word = text.word(w);
            if COSTS.iter().any(|c| word.ends_with(c)) || amount_before(text, at) {
                return true;
            }
            let between = match w.class {
                Class::Particle => !["に", "で", "へ"].contains(&word),
                Class::Adverb => true,
                _ => ["多く", "長く", "以上", "ほど", "大変", "余計"].contains(&word),
            };
            if !between {
                return false;
            }
            at = w.start;
        }
        false
    }

    /// Whether the で here is the particle (車で来た, 一人でやる, ロックで
    /// ください), not a て-form's: a word of its own, not after a negative
    /// (こすらないでください, 思わんでくれ).
    fn de_particle(&self) -> bool {
        let text = self.text;
        let own = text
            .word_starting(self.pos)
            .is_some_and(|w| w.class == Class::Particle && text.word(w) == "で");
        own && text.word_ending(self.pos).is_some_and(|p| {
            !p.reasons.contains(Reason::Negative)
                && !matches!(p.class, Class::Verb | Class::Auxiliary)
        })
    }

    /// The でも of "even, or something" stands for the clause's が or を
    /// (子供でもわかる, お茶でも飲む): with its own が or を after it, the
    /// clause makes it で + も "also in, also by" (地域でも被害が発生,
    /// 集会でも勝ち名乗りを挙げた), as after など (ショップなどでも). After
    /// こと it can be "even" (ちょっとしたことでも理解に苦しむ), and after a
    /// person, 今 or 場合 it is, whatever follows (子どもでもその名前を
    /// 知っている); どんな生徒でも is "any".
    fn demo_is_de_mo(&self) -> bool {
        // Besides [`crate::clause::PEOPLE`], and how words for people end (日本人, 学者).
        const EVEN: [&str; 11] = [
            "人",
            "者",
            "員",
            "男",
            "女",
            "男性",
            "女性",
            "プロ",
            "ドライバー",
            "今",
            "場合",
        ];
        let (text, start) = (self.text, self.pos);
        let end = start + 2;
        let clause_end = text
            .chars
            .iter()
            .skip(end)
            .position(|c| "、。！？「」".contains(*c))
            .map_or(text.chars.len(), |p| end + p);
        let ahead = text.words_in(end, clause_end);
        ["など", "等"].iter().any(|w| text.before_is(start, w))
            || self.demo_after_a_place()
            || (start > 0
                // Not after て (何としてでも) or an amount (少しでも長く),
                // nor before a can-do verb, whose object takes が
                // (金持ちでもすべてのものが買える).
                && !text.before_is(start, "て")
                && !self.head.is(After::Amount)
                && !crate::clause::PEOPLE.iter().chain(&EVEN).any(|w| text.before_is(start, w))
                && !self.demo_is_any()
                && !["少し", "ちょっと", "一つ", "一人", "一度", "一日", "一瞬"]
                    .iter()
                    .any(|w| text.before_is(start, w))
                && !ahead.iter().any(|w| {
                    w.reasons.contains(Reason::Potential) || DEKIRU.contains(&w.base.as_str())
                })
                && ahead.iter().any(|w| {
                    w.class == Class::Particle && ["が", "を"].contains(&w.base.as_str())
                }))
    }

    /// Whether the でも is the "any" of a question word before its noun
    /// (どんな生徒でも, どこの国でも).
    fn demo_is_any(&self) -> bool {
        let noun = self.text.word_ending(self.pos);
        noun.is_some_and(|w| {
            ["どの", "どんな", "どこの", "いつの", "どちらの"]
                .iter()
                .any(|q| self.text.before_is(w.start, q))
        })
    }

    /// で|も where も could go and leave its で: a place (日本でも "in Japan
    /// too"), の中でも "among" (not 中でも opening a clause, "above all") and
    /// ことでも知られる "known for". "Even" and "or something" have no such
    /// で (子供でもできる), and どこの国でも is "any".
    fn demo_after_a_place(&self) -> bool {
        const PLACES: [&str; 24] = [
            "ここ",
            "そこ",
            "あそこ",
            "日本",
            "北日本",
            "東日本",
            "西日本",
            "東京",
            "大阪",
            "京都",
            "札幌",
            "沖縄",
            "北海道",
            "アメリカ",
            "ヨーロッパ",
            "海外",
            "国内",
            "国外",
            "県内",
            "市内",
            "都内",
            "近所",
            "世界中",
            "各地",
        ];
        // A word, or a name's ending. 所 only ends the longer ones (保健所):
        // 長所 is a strong point.
        const ENDINGS: [&str; 14] = [
            "諸島", "列島", "半島", "地方", "地域", "都市", "県", "府", "市", "町", "村", "区",
            "州", "国",
        ];
        let (text, start) = (self.text, self.pos);
        let Some(w) = text.word_ending(start) else {
            return false;
        };
        let word = text.word(w);
        match word {
            _ if self.demo_is_any() => false,
            "中" => text
                .word_ending(w.start)
                .is_some_and(|p| text.word(p) == "の" || p.class == Class::Verb),
            "こと" => text
                .word_starting(start + 2)
                .is_some_and(|n| ["知る", "知られる"].contains(&n.base.as_str())),
            _ => {
                matches!(w.class, Class::Noun | Class::Suffix | Class::Unknown)
                    && (PLACES.contains(&word)
                        || ENDINGS.iter().any(|e| word.ends_with(e))
                        || (w.len >= 3 && word.ends_with('所')))
            }
        }
    }

    /// より compares after what it compares with; opening a clause it is
    /// the adverb "more" (、より大きな), after これ, それ "from" (これより),
    /// and after a date before a verb "since" (1日より施行された,
    /// 2004年より駐留している).
    fn yori_not_compared(&self) -> bool {
        let (text, start, head) = (self.text, self.pos, &self.head);
        let opens = start
            .checked_sub(1)
            .and_then(|i| text.chars.get(i))
            .is_none_or(|c| "、。「」".contains(*c));
        let demonstrative = ["これ", "それ", "ここ", "そこ"]
            .iter()
            .any(|w| text.before_is(start, w));
        let verb_next = text
            .word_starting(start + 2)
            .is_some_and(|w| w.class == Class::Verb || w.reasons.contains(Reason::SuruStem));
        // A date's より is "from, since" (22日より、ベイルートを).
        let date = head.is(After::Amount)
            && start > 0
            && text
                .chars
                .get(start - 1)
                .is_some_and(|c| "日月年時".contains(*c));
        opens || demonstrative || (head.is(After::Amount) && verb_next) || date
    }

    /// 前に after an amount is "ago", "ahead" (10年前に, 数分前に), not
    /// "before (doing)"; a bare 前 before a noun is "former"
    /// (前参議院幹事長): 前 goes on with a particle (前から, 前の).
    fn mae_not_before(&self, bare: bool, after: usize) -> bool {
        let (text, start) = (self.text, self.pos);
        // Past ほど, くらい: 3週間ほど前から.
        let around = ["ほど", "程", "くらい", "ぐらい"].iter().find_map(|w| {
            text.before_is(start, w)
                .then(|| head_before(text, start - w.chars().count()).is(After::Amount))
        });
        self.head.is(After::Amount)
            || around == Some(true)
            || (bare
                && !text
                    .chars
                    .get(after)
                    .is_some_and(|c| "からのはにでまも、。".contains(*c)))
    }

    /// あと "N more" goes before an amount (あと3日, あと少し): その後,
    /// 夕食の後 are "after". その後, この後 are "after that", dates after
    /// them or not (その後1952年に).
    fn ato_not_more(&self, after: usize) -> bool {
        let text = self.text;
        let that = ["その", "この", "あの"]
            .iter()
            .any(|w| text.before_is(self.pos, w));
        let more = text
            .chars
            .get(after)
            .is_some_and(|&c| japanese_utils::is_numeral(c))
            || ["少し", "ちょっと", "わずか", "一", "数", "何", "もう"]
                .iter()
                .any(|w| text.starts_at(after, w));
        that || !more
    }

    /// A verb's form inside a verb that is plain (免れる): the word's own
    /// spelling, unless it reads as another verb's form too (取れる, 取る's
    /// potential).
    fn form_of_plain_verb(&self, after: usize) -> bool {
        let start = self.pos;
        self.text.word_around(start).is_some_and(|w| {
            w.class == Class::Verb
                && after <= w.end()
                && w.reasons.is_empty()
                && !deinflect::deinflect_with_reasons(&w.base).iter().any(|d| {
                    d.text != w.base
                        && d.reasons.iter().any(|r| {
                            matches!(r, Reason::Passive | Reason::Potential | Reason::Causative)
                        })
                        && jmdict_core::lookup(&d.text)
                            .iter()
                            .any(|e| segment::classes(e).contains(Class::Verb))
                })
        })
    }
}
