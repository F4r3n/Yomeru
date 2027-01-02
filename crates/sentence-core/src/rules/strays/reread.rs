//! Matches the words around them read as another point: each rule here
//! gives the match its reading and is the last done to it.

use super::around::{Around, Spot, question};
use super::keep::KOSOADO_NO;
use super::takes_ni::noni_is_no_ni;
use crate::*;

/// Verbs of asking or telling, whose よう(に) is what is asked.
const ASKING: [&str; 18] = [
    "言う",
    "いう",
    "頼む",
    "たのむ",
    "伝える",
    "求める",
    "促す",
    "命じる",
    "命ずる",
    "勧める",
    "注意",
    "注意する",
    "指示",
    "指示する",
    "要請",
    "要請する",
    "要求",
    "要求する",
];

impl Around<'_> {
    /// と right after a closing quote mark, with no point there yet.
    pub(super) fn quote_marks(&self, grammar: &[GrammarMatch]) -> Vec<GrammarMatch> {
        let mut added = Vec::new();
        for (i, c) in self.chars.iter().enumerate() {
            if ['」', '』'].contains(c)
                && self.char_is(i + 1, 'と')
                && !grammar.iter().any(|m| m.start == i + 1)
                && let Some(e) = self.entry(PointId::ToQuote)
            {
                added.push(GrammarMatch::new(i + 1, 1, vec![e], MatchKind::Text));
            }
        }
        added
    }

    /// Gives `m` the reading the words around it call for, adding the
    /// points it splits into to `added`; whether a rule did.
    pub(super) fn reread(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        self.quoted(m)
            || self.adverbs_to(m, spot, added)
            || self.plain_to_wa(m, spot, added)
            || self.plain_koto(m, spot, added)
            || self.some_ka(m, spot)
            || self.verbs_temo(m, spot)
            || self.nouns_no_desu(m, spot, added)
            || self.trying(m, spot)
            || self.ni_suru(m, spot)
            || self.looks_like(m, spot)
            || self.i_hear(m, spot)
            || self.although(m, spot)
            || self.thats_so(m, spot, added)
            || self.partly_because(m, spot, added)
            || self.was_once(m, spot)
            || self.te_itte(m, spot)
            || self.it_seems(m, spot)
            || self.just_like(m, spot, added)
            || self.in_the_way(m, spot)
            || self.so_that(m, spot)
            || self.te_yo(m, spot, added)
            || self.ni_verb(m, spot, added)
    }

    /// 「…」と: the quote's と, of the homographs.
    fn quoted(&self, m: &mut GrammarMatch) -> bool {
        if m.len == 1
            && (self.after_char(m.start, '」') || self.after_char(m.start, '』'))
            && let Some(e) = m.entries.iter().find(|e| e.id == PointId::ToQuote).cloned()
        {
            m.entries = vec![e];
            return true;
        }
        false
    }

    /// はっきりと|見える, ずらりと|並ぶ, 堂々と|した, はっきりと|は: the
    /// adverb's と, not "it seems", "along with", "suppose" or the とは of
    /// surprise.
    fn adverbs_to(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        const LONGER: [PointId; 6] = [
            PointId::ToWaSurprise,
            PointId::ToMieru,
            PointId::ToNarande,
            PointId::ToSuru,
            PointId::ToNaru,
            PointId::ToShite,
        ];
        let surprise = m.has(PointId::ToWaSurprise);
        if !LONGER.iter().any(|&id| m.has(id))
            || !head_before(self.text, spot.start).is(After::ToAdverb)
            || !m.read_as(self.dict, PointId::ToAdverb)
        {
            return false;
        }
        m.move_to(spot.start, 1);
        if surprise && let Some(e) = self.entry(PointId::WaParticle) {
            added.push(GrammarMatch::new(
                spot.start + 1,
                1,
                vec![e],
                MatchKind::Text,
            ));
        }
        true
    }

    /// 彼女とは気が合わない, 人生とは: a noun's と and は. The とは of surprise
    /// follows a clause (君に会うとは) or ends the sentence, and とはいえ
    /// "although" isn't in 正しいとはいえない.
    fn plain_to_wa(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        const SAID: [&str; 8] = [
            "言う",
            "いう",
            "言える",
            "いえる",
            "思う",
            "思える",
            "考える",
            "考えられる",
        ];
        let at = spot.start + 2;
        let said = self
            .text
            .word_starting(at)
            .is_some_and(|w| SAID.contains(&w.base.as_str()));
        let plain = if m.has(PointId::ToWaSurprise) {
            !self.ends(at) && (said || !head_before(self.text, spot.start).is(After::Predicate))
        } else {
            m.has(PointId::ToWaIe)
                && self
                    .text
                    .slice(spot.end, self.chars.len())
                    .is_some_and(|t| {
                        ["ない", "なかった", "ず", "ません"]
                            .iter()
                            .any(|n| t.starts_with(n))
                    })
        };
        if !plain {
            return false;
        }
        // What is called or said (「真夏日」とは, 人生とは、), or "with".
        let quotes = said
            || m.has(PointId::ToWaIe)
            || self.char_is(at, '、')
            || self.after_char(spot.start, '」')
            || self.after_char(spot.start, '』');
        let to = if quotes {
            PointId::ToQuote
        } else {
            PointId::ToParticle
        };
        if !m.read_as(self.dict, to) {
            return false;
        }
        m.move_to(spot.start, 1);
        if let Some(e) = self.entry(PointId::WaParticle) {
            added.push(GrammarMatch::new(
                spot.start + 1,
                1,
                vec![e],
                MatchKind::Text,
            ));
        }
        true
    }

    /// 現れたことに驚いた, 携わったことで知られる: こと makes the clause a
    /// noun, and に or で is its particle. The ことに that opens a sentence
    /// with a feeling follows a word of feeling (驚いたことに) or an
    /// adjective before a comma (重要なことには、); ことで is "by, because
    /// of" but for what someone is known for.
    fn plain_koto(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        let particle = if m.has(PointId::KotoNiEmotion) {
            // 彼女のことに, and the adverb 殊に after a comma, aren't this.
            if self.after_char(spot.start, 'の')
                || !head_before(self.text, spot.start).is(After::Predicate)
                    && !self.after_char(spot.start, 'な')
                || self.feels(spot)
            {
                return false;
            }
            PointId::NiParticle
        } else if m.has(PointId::KotoDe)
            && spot.spelled == "ことで"
            && self
                .text
                .word_starting(spot.end)
                .is_some_and(|w| ["知る", "知られる", "有名", "名高い"].contains(&w.base.as_str()))
        {
            PointId::DeParticle
        } else {
            return false;
        };
        // そんなことに: the noun "thing", nothing nominalized.
        if ["そんな", "こんな", "あんな", "どんな"].contains(&spot.prev) {
            m.move_to(spot.start + 2, 1);
            return m.read_as(self.dict, particle);
        }
        if !m.read_as(self.dict, PointId::KotoNominalizer) {
            return false;
        }
        m.move_to(spot.start, 2);
        // `bare_ni` adds a に that is a word, unless a point holds it
        // (ことに対して).
        let next = self.text.word_starting(spot.start + 2);
        if next.is_none_or(|w| self.text.word(w) != "に")
            && let Some(e) = self.entry(particle)
        {
            added.push(GrammarMatch::new(
                spot.start + 2,
                1,
                vec![e],
                MatchKind::Text,
            ));
        }
        true
    }

    /// Whether the ことに at `spot` tells a feeling about what follows.
    fn feels(&self, spot: &Spot<'_>) -> bool {
        const FEELINGS: [&str; 30] = [
            "驚く",
            "おどろく",
            "困る",
            "こまる",
            "がっかり",
            "がっかりする",
            "呆れる",
            "あきれる",
            "嬉しい",
            "うれしい",
            "悲しい",
            "かなしい",
            "悔しい",
            "悪い",
            "ありがたい",
            "有り難い",
            "面白い",
            "おもしろい",
            "恥ずかしい",
            "惜しい",
            "残念",
            "不思議",
            "奇妙",
            "妙",
            "意外",
            "皮肉",
            "幸運",
            "不運",
            "幸い",
            "不幸",
        ];
        // 残念|な|ことに: the adjective is before its な.
        let na = self
            .text
            .word_ending(spot.start)
            .filter(|w| self.text.word(w) == "な");
        let at = na.map_or(spot.start, |w| w.start);
        // がっかり|した|ことに: the feeling is before the する.
        let Some(word) = self.text.word_ending(at).and_then(|w| {
            if self.text.word(w) == "した" {
                self.text.word_ending(w.start)
            } else {
                Some(w)
            }
        }) else {
            return false;
        };
        let describes = na.is_some() || word.class == Class::Adjective;
        let after = spot.end + usize::from(self.char_is(spot.end, 'は'));
        FEELINGS.contains(&word.base.as_str()) || describes && self.char_is(after, '、')
    }

    /// か after a question word is "some-" (何枚か, どちらか).
    fn some_ka(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        if !(m.has(PointId::KaParticle) && spot.spelled == "か" && spot.start > 0) {
            return false;
        }
        let counter = spot.prev.starts_with('何') && spot.prev.chars().count() > 1;
        let id = if counter {
            PointId::NanCounterKa
        } else if question(spot.prev) {
            PointId::KaMoQuestionWords
        } else {
            return false;
        };
        m.read_as(self.dict, id)
    }

    /// 悩んでも, 選んでも, 言わないでも: a verb's ても (voiced after ん).
    fn verbs_temo(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::Demo)
            && spot.spelled == "でも"
            && spot
                .start
                .checked_sub(1)
                .and_then(|p| self.text.word_at(p))
                .is_some_and(|w| w.class == Class::Verb)
            && m.read_as(self.dict, PointId::Temo)
    }

    /// 茶魔のです: a noun's の and です (んです needs な after a noun).
    fn nouns_no_desu(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        if m.has(PointId::NDesu)
            && spot.spelled.starts_with('の')
            && self.text.word_ending(spot.start).is_some_and(|w| {
                w.reasons.is_empty()
                    && !matches!(
                        w.class,
                        Class::Verb | Class::Adjective | Class::NaAdjective | Class::Auxiliary
                    )
            })
            && let (Some(no), Some(desu)) =
                (self.entry(PointId::NoParticle), self.entry(PointId::Desu))
        {
            added.push(GrammarMatch::new(
                m.start + 1,
                m.len - 1,
                vec![desu],
                MatchKind::Text,
            ));
            m.move_to(m.start, 1);
            m.entries = vec![no];
            return true;
        }
        false
    }

    /// 得ようと努力した: trying to, not "even if" (that ようと is
    /// followed by 、, も or まい). An adjective's かろうと never tries.
    fn trying(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::YouGa)
            && spot.spelled.ends_with('と')
            && !spot.spelled.ends_with("かろうと")
            && !self
                .chars
                .get(spot.end)
                .is_some_and(|c| "、もま".contains(*c))
            && !matches!(
                self.text.slice(spot.end, spot.end + 3),
                Some("しまい" | "すまい")
            )
            && m.read_as(self.dict, PointId::YouToSuru)
    }

    /// 負けそう, おいしそう: "looks like", on a stem with no だ; not そう "so".
    fn looks_like(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::KoSoADo)
            && spot.spelled == "そう"
            && self.on_a_stem(spot.start)
            && m.read_as(self.dict, PointId::SouDaAppearance)
    }

    /// 雨だそうで、, 降るそうで: the hearsay そうだ joining clauses. Not
    /// 高いそうではない.
    fn i_hear(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::KoSoADo)
            && spot.spelled == "そう"
            && self.char_is(spot.end, 'で')
            && !self.char_is(spot.end + 1, 'は')
            && self.text.word_ending(spot.start).is_some_and(|w| {
                let t = self.text.word(w);
                t == "だ"
                    || (matches!(w.class, Class::Verb | Class::Adjective)
                        && (w.base == t || w.reasons.contains(Reason::Past) || t.ends_with("ない")))
            })
            && m.read_as(self.dict, PointId::SouDaHearsay)
    }

    /// 帰るつもりだったのに, 安いのに, 行ったのに: "although". Only after a
    /// verb's dictionary form may のに say what for (切るのに使う).
    fn although(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::Noni)
            && m.has(PointId::NoniPurpose)
            && !noni_is_no_ni(self.text, spot.start, spot.end)
            && self.text.word_ending(spot.start).is_some_and(|w| {
                // ことができる|のに; not だった, an expression too.
                let plain = match w.class {
                    Class::Verb => true,
                    Class::Expression => !w.base.ends_with(['た', 'だ', 'い']),
                    _ => false,
                };
                // 旅行する is a noun with its する.
                !(plain && w.reasons.is_empty() || self.text.word(w).ends_with("する"))
            })
            && m.read_as(self.dict, PointId::Noni)
    }

    /// 絶対そうだ, 私もそうだ: そう "so" and the copula. The hearsay そうだ
    /// follows a whole clause (降るそうだ, 学生だそうだ), the looks-like one
    /// a stem (おいしそうだ), which rules the hearsay out.
    fn thats_so(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        // なさそう, よさそう are the looks-like point's own forms, which
        // hold the そうです of なさそうです too.
        let own = |t: &str| ["なさ", "よさ"].contains(&t);
        if m.has(PointId::SouDaHearsay) && spot.spelled.strip_suffix("そう").is_some_and(own) {
            return m.read_as(self.dict, PointId::SouDaAppearance);
        }
        let copula = spot
            .spelled
            .strip_prefix("そう")
            .is_some_and(|rest| rest.starts_with(['だ', 'で']));
        if !copula || !(m.has(PointId::SouDaHearsay) || m.has(PointId::SouDaAppearance)) {
            return false;
        }
        match head_before(self.text, spot.start) {
            // そうだ、行こう: it opens the clause.
            Head::Nothing if !self.after_char(spot.start, '」') => {}
            Head::Word {
                word: w, text: t, ..
            } => {
                // 食べたそうだ: "ate, I hear", or たい's stem. A plain form
                // may spell another verb's stem (ない, 綯う's).
                let clause = w.reasons.contains(Reason::Past)
                    || t == "だ"
                    || (w.class == Class::Adjective && t.ends_with('い'))
                    || (w.class == Class::Verb && w.reasons.is_empty() && w.base == t)
                    || (w.class == Class::Expression
                        && t.ends_with([
                            'う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る', 'い', 'た', 'だ',
                        ]));
                if clause {
                    return m.has(PointId::SouDaHearsay)
                        && !w.reasons.contains(Reason::Past)
                        && m.read_as(self.dict, PointId::SouDaHearsay);
                }
                if self.on_a_stem(spot.start) {
                    return m.read_as(self.dict, PointId::SouDaAppearance);
                }
                if head_before(self.text, spot.start).is(After::Predicate) {
                    return false;
                }
            }
            Head::Text(t) if own(t) => {
                m.entries.clear();
                return true;
            }
            // In a word's middle, or after 」, a digit or a Latin word.
            _ => return false,
        }
        let Some(desu) = self.entry(PointId::Desu) else {
            return false;
        };
        if !m.read_as(self.dict, PointId::KoSoADo) {
            return false;
        }
        added.push(GrammarMatch::new(
            spot.start + 2,
            spot.len - 2,
            vec![desu],
            MatchKind::Text,
        ));
        m.move_to(spot.start, 2);
        true
    }

    /// Whether what ends at `at` is a verb's or adjective's stem. Of the
    /// words that are one only by their spelling, not から (辛い), nor the
    /// な-adjectives also said before "so" (絶対そう, 本当そう).
    fn on_a_stem(&self, at: usize) -> bool {
        const BEFORE_SO: [&str; 12] = [
            "また",
            "又",
            "そう",
            "絶対",
            "本当",
            "ほんとう",
            "ほんと",
            "多分",
            "たぶん",
            "案外",
            "結構",
            "確か",
        ];
        let head = head_before(self.text, at);
        let Head::Word {
            word: w, text: t, ..
        } = &head
        else {
            return head.is(After::MasuStem) || head.is(After::AdjectiveStem);
        };
        // 良くなりそう, 良さそう, なさそう: read as a particle and a noun.
        if ["なり", "良さ", "よさ", "なさ"].contains(t) {
            return true;
        }
        !matches!(
            w.class,
            Class::Particle | Class::Conjunction | Class::Prenominal
        ) && !BEFORE_SO.contains(t)
            && (w.reasons.contains(Reason::MasuStem)
                || head.is(After::MasuStem)
                || head.is(After::AdjectiveStem))
    }

    /// 先生だったことがある: "was once", as after a verb's past; the だった is
    /// the copula's own match.
    fn was_once(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        spot.prev == "だった"
            && (m.has(PointId::KotoGaAruSometimes) || m.has(PointId::KotoWaNai))
            && m.read_as(self.dict, PointId::TaKotoGaAru)
    }

    /// 疲れていたこともあって: "partly because", not an experience.
    fn partly_because(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        if !(m.has(PointId::TaKotoGaAru)
            && spot.spelled.ends_with("こともあって")
            && m.read_as(self.dict, PointId::KotoMoAtte))
        {
            return false;
        }
        m.move_to(spot.start + 1, spot.len - 1);
        if let Some(e) = self.entry(PointId::TaForm) {
            added.push(GrammarMatch::new(
                spot.start,
                1,
                vec![e],
                MatchKind::Conjugation,
            ));
        }
        true
    }

    /// 持ってって, 持ってった: short for ていって, ていった, not ている, whose て
    /// form is てて. Within the verb: 待って|って言った quotes.
    fn te_itte(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::TeIru)
            && ["てっ", "でっ"].iter().any(|t| spot.spelled.starts_with(t))
            && self
                .text
                .word_at(spot.start)
                .is_some_and(|w| w.start < spot.start && spot.end <= w.end())
            && m.read_as(self.dict, PointId::TeIku)
    }

    /// 理由があるように思われる, 避けたように感じた: "it seems", ようだ's ように, not
    /// "so that" nor "as". Not そのように思う "think so".
    fn it_seems(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        /// What takes how things seem. 聞こえる of みんなに聞こえるように comes
        /// before, and 思い出す, 思う存分 are words of their own.
        const SEEMS: [&str; 9] = [
            "思う",
            "思える",
            "思われる",
            "おもう",
            "おもえる",
            "おもわれる",
            "感じる",
            "感じられる",
            "聞こえる",
        ];
        let after = spot.end
            + usize::from(
                ["は", "も"]
                    .iter()
                    .any(|p| self.text.starts_at(spot.end, p)),
            );
        let seems = m.has(PointId::YouNiPurpose)
            && spot.spelled.ends_with("ように")
            && !KOSOADO_NO
                .iter()
                .any(|w| self.text.before_is(spot.start, w))
            && self
                .text
                .word_starting(after)
                .is_some_and(|w| SEEMS.contains(&w.base.as_str()))
            && m.read_as(self.dict, PointId::YouDa);
        if seems {
            // The ない of ないように is the verb's.
            m.move_to(spot.end - 3, 3);
        }
        seems
    }

    /// 好きなように, 必要なように, 行きたいように, 同じように: "the way, just as",
    /// after what isn't a verb or its ない; before する too (好きなようにしなさい
    /// isn't "make sure that").
    fn just_like(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        // 同じ|よう|な isn't the volitional.
        if m.has(PointId::Volitional)
            && spot.spelled == "よう"
            && self.text.before_is(spot.start, "同じ")
            && self.char_is(spot.end, 'な')
        {
            m.move_to(spot.start, 3);
            return m.read_as(self.dict, PointId::NoYouNa);
        }
        let like = (m.has(PointId::YouNiPurpose) || m.has(PointId::YouNiSuru))
            && spot.spelled.starts_with("ように")
            && ["な", "たい", "同じ"]
                .iter()
                .any(|w| self.text.before_is(spot.start, w))
            && m.read_as(self.dict, PointId::NoYouNa);
        if like {
            m.move_to(spot.start, 3);
            // ようにしてください held the request.
            if self.text.starts_at(spot.end - 5, "てください")
                && let Some(e) = self.entry(PointId::TeKudasai)
            {
                added.push(GrammarMatch::new(spot.end - 5, 5, vec![e], MatchKind::Text));
            }
        }
        like
    }

    /// 前に言ったように, そのように考える: "as, in that way", the like of
    /// のように, not "so that".
    fn in_the_way(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        m.has(PointId::YouNiPurpose)
            && spot.spelled == "ように"
            && (self
                .text
                .word_ending(spot.start)
                .is_some_and(|w| w.reasons.contains(Reason::Past))
                || spot
                    .start
                    .checked_sub(2)
                    .and_then(|from| self.text.slice(from, spot.start))
                    .is_some_and(|t| KOSOADO_NO.contains(&t)))
            && m.read_as(self.dict, PointId::NoYouNa)
    }

    /// 間に合うよう急いだ: ように "so that" without its に, after a verb's
    /// plain or ます form (the volitional よう follows a stem). Before a verb
    /// of asking it is what is asked (来るよう言った), with に or not.
    fn so_that(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        let bare = m.has(PointId::Volitional)
            && spot.spelled == "よう"
            && self.text.word_ending(spot.start).is_some_and(|w| {
                let t = self.text.word(w);
                (matches!(w.class, Class::Verb | Class::Auxiliary | Class::Expression)
                    || w.reasons.contains(Reason::SuruStem))
                    && !w.reasons.contains(Reason::Past)
                    && (t.ends_with("ない")
                        || t.ends_with("ます")
                        || t.ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る']))
            });
        let with_ni = m.has(PointId::YouNiPurpose) && spot.spelled == "ように";
        if !(bare || with_ni) {
            return false;
        }
        // 知らないようで, 来るようね: ようだ's.
        if bare
            && self
                .text
                .word_starting(spot.end)
                .is_some_and(|w| ["で", "でも", "ね", "さ", "よ"].contains(&self.text.word(w)))
        {
            return m.read_as(self.dict, PointId::YouDa);
        }
        let asks = self
            .text
            .word_starting(spot.end)
            .is_some_and(|w| ASKING.contains(&w.base.as_str()));
        if asks {
            m.read_as(self.dict, PointId::YouNiIu)
        } else {
            bare && m.read_as(self.dict, PointId::YouNiPurpose)
        }
    }

    /// にして that isn't "only at" (40にして人生は…), "in an instant" or
    /// "both" (before 、) is にする's (席にしてください).
    fn ni_suru(&self, m: &mut GrammarMatch, spot: &Spot<'_>) -> bool {
        // Not inside a word (一緒|に), nor ending the sentence (１にして。).
        let only_at = self.text.word_around(spot.start).is_none()
            && amount_before(self.text, spot.start)
            && !self.ends(spot.end);
        m.has(PointId::NiShite)
            && spot.spelled == "にして"
            && !self.char_is(spot.end, '、')
            && !only_at
            && !["一瞬", "瞬時", "一夜", "一日"].contains(&spot.prev)
            && m.read_as(self.dict, PointId::NiSuru)
    }

    /// てよ of a request (聞いてよ) is the て-form and よ, not a command
    /// of ている.
    fn te_yo(&self, m: &mut GrammarMatch, spot: &Spot<'_>, added: &mut Vec<GrammarMatch>) -> bool {
        if !((m.has(PointId::CommandForm) || m.has(PointId::TeIru))
            && (spot.spelled.ends_with("てよ") || spot.spelled.ends_with("でよ"))
            && self.ends(spot.end))
        {
            return false;
        }
        // してよ is found as する's command and as ている: its て once.
        let there = added
            .iter()
            .any(|a| a.start == spot.end - 2 && a.has(PointId::TeKudasai));
        if !there && let Some(e) = self.entry(PointId::TeKudasai) {
            added.push(GrammarMatch::new(spot.end - 2, 1, vec![e], MatchKind::Text));
        }
        m.entries.clear();
        true
    }

    /// に応じた ending the sentence: the verb, after the particle に.
    fn ni_verb(
        &self,
        m: &mut GrammarMatch,
        spot: &Spot<'_>,
        added: &mut Vec<GrammarMatch>,
    ) -> bool {
        if !(spot.spelled.starts_with('に')
            && spot.spelled.ends_with('た')
            && ends_sentence(self.chars, spot.end)
            && m.entries
                .iter()
                .all(|e| e.id.as_str().starts_with("ni-") && e.pattern.ends_with('て')))
        {
            return false;
        }
        // 間に合った has no に of its own.
        if !self.in_time(spot.start)
            && let Some(e) = self.entry(PointId::NiParticle)
        {
            added.push(GrammarMatch::new(spot.start, 1, vec![e], MatchKind::Text));
        }
        m.entries.clear();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::around::around;
    use super::*;
    use crate::tests::entry;

    fn ids(m: &GrammarMatch) -> Vec<PointId> {
        m.entries.iter().map(|e| e.id).collect()
    }

    #[test]
    fn a_to_after_a_closing_quote_mark_quotes() {
        around("「本」と言う", |a| {
            let added = a.quote_marks(&[]);
            assert_eq!(added.len(), 1);
            assert_eq!(
                (added[0].start, ids(&added[0])),
                (3, vec![PointId::ToQuote])
            );
            // Already a point there.
            let there = GrammarMatch::new(3, 1, vec![entry(PointId::ToQuote)], MatchKind::Text);
            assert!(a.quote_marks(&[there]).is_empty());
        });
        around("本と言う", |a| assert!(a.quote_marks(&[]).is_empty()));
    }

    #[test]
    fn of_the_homographs_after_a_quote_mark_only_the_quote_stays() {
        around("「本」と言う", |a| {
            let mut m = GrammarMatch::new(
                3,
                1,
                vec![entry(PointId::ToConditional), entry(PointId::ToQuote)],
                MatchKind::Text,
            );
            let spot = a.spot(&m);
            assert!(a.reread(&mut m, &spot, &mut Vec::new()));
            assert_eq!(ids(&m), [PointId::ToQuote]);
        });
    }

    #[test]
    fn a_to_without_a_quote_mark_keeps_its_homographs() {
        around("本と言う", |a| {
            let mut m = GrammarMatch::new(
                1,
                1,
                vec![entry(PointId::ToConditional), entry(PointId::ToQuote)],
                MatchKind::Text,
            );
            let spot = a.spot(&m);
            assert!(!a.reread(&mut m, &spot, &mut Vec::new()));
            assert_eq!(ids(&m), [PointId::ToConditional, PointId::ToQuote]);
        });
    }
}
