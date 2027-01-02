//! Points of a match the words around it rule out, one rule per point.

use super::around::{Around, Spot, nothing_after, question};
use crate::phrases::WAY;
use crate::*;

/// Nouns of a sense: がする after them is "there is a smell, a sound…".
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

/// Nouns of a time or event that don't take する.
const EVENTS: [&str; 24] = [
    "コンサート",
    "ライブ",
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

/// この, その, あの, どの.
pub(super) const KOSOADO_NO: [&str; 4] = ["その", "この", "あの", "どの"];

/// The particle a こと, ところ or のに point's match ends in (ことを, ところへ),
/// and where.
fn ending_particle(spot: &Spot<'_>) -> Option<(usize, PointId)> {
    let id = match ["こと", "ところ", "なの", "の"]
        .iter()
        .find_map(|noun| spot.spelled.strip_prefix(noun))?
    {
        "は" => PointId::WaParticle,
        "が" => PointId::GaParticle,
        "を" => PointId::WoParticle,
        "に" => PointId::NiParticle,
        "へ" => PointId::EParticle,
        _ => return None,
    };
    Some((spot.end - 1, id))
}

/// Whether the 〜に from `start` to `end` is a noun and the に a verb or an
/// adjective takes (罪に問われる, 困難に打ち勝つ), though JMdict lists the noun
/// as a な adjective too, not its adverb (簡単に).
pub(super) fn noun_with_ni(text: &Text<'_>, start: usize, end: usize) -> bool {
    /// Nouns whatever follows.
    const NOUNS: [&str; 10] = [
        "罪",
        "人柄",
        "疑問",
        "不足",
        "不平",
        "困難",
        "危険",
        "ソフト",
        "大",
        "黄",
    ];
    /// Nouns only before one of `TAKES_NI`: 反対に is "on the contrary" too.
    const EITHER: [&str; 9] = [
        "反対", "真実", "怠惰", "平和", "偶然", "幸運", "親切", "勤勉", "雄弁",
    ];
    const TAKES_NI: [&str; 10] = [
        "直面",
        "基づ",
        "起因",
        "貢献",
        "頼",
        "恵まれ",
        "対し",
        "感謝",
        "かかっている",
        "感銘",
    ];
    let Some(noun) = text.slice(start, end).and_then(|t| t.strip_suffix('に')) else {
        return false;
    };
    // An adverb may come between: 親切にいくら感謝しても, 雄弁に深い感銘を.
    let after = |at: usize| TAKES_NI.iter().any(|t| text.starts_at(at, t));
    NOUNS.contains(&noun)
        || (EITHER.contains(&noun)
            && (after(end) || text.word_starting(end).is_some_and(|w| after(w.end()))))
}

impl Around<'_> {
    /// Whether the point `id` of the match at `spot` stays. A point a rule
    /// drops may leave its particle to show alone (が of がした): pushed on
    /// `particle`.
    pub(super) fn keeps(
        &self,
        spot: &Spot<'_>,
        id: PointId,
        particle: &mut Vec<(usize, PointId)>,
    ) -> bool {
        let (start, end, spelled, prev) = (spot.start, spot.end, spot.spelled, spot.prev);
        match id {
            PointId::SaParticle => !self.inside_word(start) && !self.sa_noun_ends_at(end),
            PointId::NaiTo | PointId::NiIku | PointId::ToConditional => !self.inside_word(start),
            // 自由に: the adverb's.
            // 間に合った: one verb.
            PointId::NiParticle => !self.in_adverb(start, end) && !self.in_time(start),
            // かも of あたかも, 何も of 何もかも.
            PointId::Kamoshirenai | PointId::KaMoQuestionWords => {
                self.text.word_around(start).is_none() && self.text.word_around(end).is_none()
            }
            // 喜びのあまり, あんまりご無沙汰して: "too much". Not every
            // 〜ない point: なかなか面白い, いいえ、少しも stand without one.
            PointId::AmariNai => spelled.contains("ない") || self.negative_after(end),
            PointId::Yo => self.ends(end),
            // 仕方がない is a word of its own (`join_no_way`).
            PointId::GaAru => !self.text.word_around(start).is_some_and(|w| {
                WAY.iter()
                    .any(|way| w.base.strip_prefix(way) == Some("がない"))
            }),
            // たいしたことない: its た isn't a past verb's.
            PointId::TaKotoGaAru => !self
                .text
                .word_at(start)
                .is_some_and(|w| w.class == Class::Prenominal || w.end() > start + 1),
            // 大したことはない, そんなことはない: a "thing", not "no need to",
            // which follows a verb. Its は or も shows alone.
            PointId::KotoWaNai => {
                let keep = !self
                    .text
                    .word_ending(start)
                    .is_some_and(|w| w.class == Class::Prenominal);
                if !keep {
                    match self.chars.get(start + 2) {
                        Some('は') => particle.push((start + 2, PointId::WaParticle)),
                        Some('も') => particle.push((start + 2, PointId::MoParticle)),
                        _ => {}
                    }
                }
                keep
            }
            // 静かなの: a noun made of the clause, not "of".
            PointId::NoParticle => prev != "な",
            // しか of しかたがない.
            PointId::ShikaNai => {
                !(self.text.starts_at(start, "しかたが") || self.text.starts_at(start, "しかたな"))
            }
            // 私たちが必要とするもの: 必要とする "to require", with no がある (not 必要となる).
            PointId::HitsuyouGaAru => {
                let keep = !(spelled.ends_with("必要")
                    && self.char_is(end, 'と')
                    && self
                        .chars
                        .get(end + 1)
                        .is_some_and(|c| "すしさせ".contains(*c)));
                if !keep && spelled.starts_with('が') {
                    particle.push((start, PointId::GaParticle));
                }
                keep
            }
            PointId::Tsui => !self
                .chars
                .get(end)
                .is_some_and(|c| ['て', 'た'].contains(c)),
            // 何でもない "it's nothing" (何でもあります is "has everything").
            PointId::Demo => {
                !question(prev) && !(self.after_char(start, '何') && nothing_after(self.text, end))
            }
            // 言ったように: "as".
            PointId::YouNiPurpose
                if self
                    .text
                    .word_ending(start)
                    .is_some_and(|w| w.reasons.contains(Reason::Past)) =>
            {
                false
            }
            PointId::YouNiPurpose | PointId::YouNiSuru => {
                !(start >= 2
                    && KOSOADO_NO.contains(&self.text.slice(start - 2, start).unwrap_or_default()))
            }
            PointId::WoMotoNi => !self.char_is(end, '戻'),
            PointId::Daiichi => {
                spelled != "第一"
                    || !self
                        .chars
                        .get(end)
                        .is_some_and(|&c| japanese_utils::is_kanji(c))
            }
            // 聞いたところによると, 聞いたところでは: "from what I heard", its
            // own point, not "when I" or "even if".
            PointId::TaTokoroDiscovery => !["によると", "によれば"]
                .iter()
                .any(|t| self.text.starts_at(end, t)),
            PointId::TaTokoroDe => !self.char_is(end, 'は'),
            // 両親は２人ともなくなった: とも "both" and 亡くなる, not "without
            // meaning to" (見るともなく).
            PointId::ToMoNaku => !amount_before(self.text, start),
            // への, からの… end in の (not 以前からある).
            PointId::ParticlePlusNo => spelled.ends_with('の'),
            PointId::KoSoADo => self.kosoado(spot),
            PointId::KotoNiEmotion => {
                let keep = !self.after_char(start, 'の');
                if !keep {
                    particle.extend(ending_particle(spot));
                }
                keep
            }
            // そんなこと, このこと: the noun "thing", nothing nominalized.
            // Its particle still shows (そんなことを言う).
            PointId::KotoNominalizer | PointId::KotoWaGa => {
                let keep = !["そんな", "こんな", "あんな", "どんな"].contains(&prev)
                    && !KOSOADO_NO.contains(&prev);
                if !keep {
                    particle.extend(ending_particle(spot));
                }
                keep
            }
            // 慣れているのに気づく: の and the に its verb takes.
            PointId::Noni | PointId::NoniPurpose => {
                let keep = !self.verb_takes_ni(end);
                if !keep {
                    particle.extend(ending_particle(spot));
                }
                keep
            }
            // 机のところに, 岡を越えたところに: a place.
            PointId::TokoroNi => {
                let keep = self.tokoro_is_a_moment(spot);
                if !keep {
                    particle.extend(ending_particle(spot));
                }
                keep
            }
            // 人間だけに "only to people": だけ and に; "precisely
            // because" follows a clause or comes before 、 (静かなだけに, 店だけに、).
            PointId::DakeNi => {
                let keep = self.char_is(end, '、')
                    || !self.text.word_ending(start).is_some_and(|w| {
                        w.reasons.is_empty() && matches!(w.class, Class::Noun | Class::Unknown)
                    });
                if !keep {
                    particle.push((end - 1, PointId::NiParticle));
                }
                keep
            }
            // それには, それにも: それ and に, not "besides".
            // Nor inside a clause (今回はそれに先駆ける) or before what
            // takes the に (それに対する, それにふさわしい).
            PointId::Soreni => {
                const TAKES_NI: [&str; 20] = [
                    "は",
                    "も",
                    "対",
                    "関",
                    "従",
                    "向",
                    "ふさわし",
                    "相応し",
                    "よる",
                    "よっ",
                    "より",
                    "加え",
                    "比べ",
                    "応じ",
                    "応え",
                    "答え",
                    "基づ",
                    "伴",
                    "気づ",
                    "似",
                ];
                let opens = start == 0
                    || self.chars.get(start - 1).is_some_and(|c| {
                        "、，。！？!?「『
 　"
                        .contains(*c)
                    });
                let keep = opens && !TAKES_NI.iter().any(|t| self.text.starts_at(end, t));
                if !keep {
                    particle.push((end - 1, PointId::NiParticle));
                }
                keep
            }
            // 今週末に: the end of a time word; 末に "after (much)"
            // follows の or a past verb (努力の末に, 考えた末に).
            PointId::SueNi => {
                spelled.starts_with(['の', 'た'])
                    || start == 0
                    || matches!(self.chars.get(start - 1), Some('の' | 'た' | 'だ'))
            }
            // 腹を立てた: 立てる, たてこもる, not 〜たて "freshly".
            PointId::Tate => {
                !self.text.starts_at(start, "たてこも")
                    && !(spelled == "立て"
                        && self
                            .chars
                            .get(end)
                            .is_some_and(|c| "たてるまらず".contains(*c)))
            }
            // 準備をはじめた: the verb "begin".
            PointId::WoHajime => {
                let keep = !self
                    .chars
                    .get(end)
                    .is_some_and(|c| "たてまるよ".contains(*c));
                if !keep {
                    particle.push((start, PointId::WoParticle));
                }
                keep
            }
            // 何でもありません: "it's nothing".
            PointId::DeAru => !(spelled.starts_with("でも") && self.after_char(start, '何')),
            // 君だって "even you": the question only ends a clause.
            PointId::DatteQuestion => self.ends(end) || self.char_is(end, '？'),
            PointId::KotoDaAdvice => self.advice(spot),
            // 亡くなった, 重なった, 単なる: なる inside another word.
            // 元気な|よう: なる's volitional is なろう.
            PointId::Naru if spelled == "なよう" => false,
            PointId::Naru => !self.text.word_around(start).is_some_and(|w| {
                w.class == Class::Prenominal
                    || ["亡くなる", "重なる", "連なる", "異なる", "生る"].contains(&w.base.as_str())
            }),
            PointId::NumberWa => self.at_least(spot),
            PointId::KuAdverb => {
                let noun = noun_with_ni(self.text, start, end);
                if noun {
                    particle.push((end - 1, PointId::NiParticle));
                }
                !noun && self.adverb(spot)
            }
            // 計画していたもの。: news prose's "it is a case of", not
            // the casual "because" (だって寒いもの).
            PointId::MonoReason => {
                !(spelled == "もの"
                    && !self
                        .text
                        .slice(0, start)
                        .is_some_and(|t| t.contains("だって"))
                    && self.text.words_in(0, start).iter().any(|w| {
                        w.class == Class::Particle && ["を", "が"].contains(&w.base.as_str())
                    }))
            }
            PointId::HodoNai => !self.in_ba_hodo(start, end),
            // どうやって|やる: "how", not やってやる "do for".
            PointId::TeYaru => !["どうやっ", "こうやっ", "そうやっ"].iter().any(|how| {
                start
                    .checked_sub(4)
                    .and_then(|at| self.text.slice(at, start))
                    .is_some_and(|before| before == *how)
            }),
            // なんとか, 何|とか: "somehow".
            PointId::Toka => {
                !self.after_char(start, '何')
                    && !self
                        .text
                        .word_around(start)
                        .is_some_and(|w| w.class != Class::Particle)
            }
            // 間に合わせる: not に合わせる "to match".
            PointId::NiAwasete => !self.in_time(start),
            // やっとって: やる's.
            PointId::Yatto => !self
                .text
                .word_starting(start)
                .is_some_and(|w| w.end() > end && !w.reasons.is_empty()),
            PointId::Aida | PointId::AidaNi => self.during(spot, particle),
            PointId::Ageru => !self
                .text
                .word_around(start)
                .is_some_and(|w| !["あげる", "上げる"].contains(&w.base.as_str())),
            PointId::MaeNi => self.before_event(start),
            // 召し上がる: one verb.
            PointId::Agaru => !self
                .text
                .word_around(start)
                .is_some_and(|w| w.base.starts_with('召')),
            // といけない, てはいけない: "must not", not "can go".
            PointId::PotentialForm => {
                !(start >= 2
                    && self.text.slice(start - 1, start + 3) == Some("いけない")
                    && matches!(self.chars.get(start - 2), Some('と' | 'は' | 'ゃ')))
            }
            // 真実: 真 of a word not read ま….
            PointId::MaPrefix => !self.text.word_starting(start).is_some_and(|w| {
                w.entry.is_some_and(|x| {
                    x.reading_forms
                        .first()
                        .is_some_and(|r| !r.text.starts_with('ま'))
                })
            }),
            PointId::GaSuru => {
                let keep = SENSES.iter().any(|n| {
                    let k = n.chars().count();
                    start >= k && self.text.slice(start - k, start) == Some(n)
                });
                if !keep {
                    particle.push((start, PointId::GaParticle));
                }
                keep
            }
            // Running into the middle of another word (によろ of によろしく).
            PointId::NiYotte => !self
                .text
                .word_around(end)
                .is_some_and(|w| w.entry.is_some() && start < w.start),
            _ => true,
        }
    }

    /// Whether the word at `at`, past a は, takes the に before it: のに is
    /// の and に in 慣れているのに気づく, 到着したのには驚いた, where ことに could
    /// stand too, not "although" or "in order to".
    pub(super) fn verb_takes_ni(&self, at: usize) -> bool {
        const TAKES_NI: [&str; 18] = [
            "気づく",
            "気付く",
            "慣れる",
            "驚く",
            "おどろく",
            "びっくり",
            "びっくりする",
            "飽きる",
            "耐える",
            "耐えられる",
            "夢中",
            "興味",
            "違いない",
            "いらいら",
            "いらいらする",
            "反対する",
            "賛成する",
            "感心する",
        ];
        const SPELLED: [&str; 8] = [
            "気がつ",
            "気が付",
            "腹を立て",
            "腹が立",
            "がまん",
            "我慢",
            "熱中",
            "ちがいな",
        ];
        let text = self.text;
        let at = at + usize::from(text.starts_at(at, "は"));
        text.word_starting(at)
            .is_some_and(|w| TAKES_NI.contains(&w.base.as_str()))
            || SPELLED.iter().any(|t| text.starts_at(at, t))
    }

    /// Whether the ところに here is "just when": after what was going on
    /// (寝ようとしたところに, 食べているところへ), a past clause closed by a
    /// comma (帰ってきたところへ、), or いい, 忙しい. Else it is a place
    /// (机のところに, 岡を越えたところに住む).
    fn tokoro_is_a_moment(&self, spot: &Spot<'_>) -> bool {
        let (text, start) = (self.text, spot.start);
        let before = |ends: &[&str]| ends.iter().any(|w| text.before_is(start, w));
        let going_on = before(&[
            "うとした",
            "うとしている",
            "うとしていた",
            "ている",
            "でいる",
            "ていた",
            "でいた",
        ]) && !before(&["住んでいる", "住んでいた"]);
        going_on
            || before(&["忙しい"])
            || (before(&["いい"]) && !spot.spelled.ends_with('を'))
            || (before(&["た", "だ"]) && text.starts_at(spot.end, "、"))
    }

    /// あれ、 opening a sentence is "hey"; それどころか is one word; あれ of
    /// あれば is a verb's form (not その of そのよう).
    fn kosoado(&self, spot: &Spot<'_>) -> bool {
        !(spot.spelled == "あれ" && spot.start == 0 && self.char_is(spot.end, '、'))
            && !self.text.word_starting(spot.start).is_some_and(|w| {
                w.len > spot.len
                    && w.entry.is_some()
                    && w.reasons.is_empty()
                    && w.class == Class::Conjunction
            })
            && !self
                .text
                .word_at(spot.start)
                .is_some_and(|w| !w.reasons.is_empty() && spot.end <= w.end())
    }

    /// 無駄なことだ, 思いついたことだ, ことだと思う: "it is a … thing",
    /// not advice.
    fn advice(&self, spot: &Spot<'_>) -> bool {
        !(self.after_char(spot.start, 'な')
            || self
                .text
                .word_ending(spot.start)
                .is_some_and(|w| w.reasons.contains(Reason::Past))
            || self.after_char(spot.start, 'た')
            || self.char_is(spot.end, 'と'))
    }

    /// 二回は歯をみがく, 100人は出席した: "at least". Not a topic: 300系は、,
    /// 第2課は, 13人は…メンバーだ.
    fn at_least(&self, spot: &Spot<'_>) -> bool {
        let number = self
            .text
            .word_ending(spot.start)
            .map_or(spot.start, |w| w.start);
        let clause = clause_from(self.chars, spot.end);
        let ordinal = self
            .chars
            .iter()
            .take(number)
            .rev()
            .find(|&&c| !japanese_utils::is_digit(c))
            .is_some_and(|c| *c == '第');
        let copula_ends = ["だ", "である", "です", "だという", "だった"]
            .iter()
            .any(|k| {
                clause
                    .strip_suffix(k)
                    .is_some_and(|rest| rest.chars().last().is_some_and(|c| !kana_letter(c)))
            });
        !(self.char_is(spot.end, '、') || ordinal || copula_ends)
    }

    /// The く adverb, but not an adjective's negative (楽しくありません,
    /// 少なくない), nor the nouns 近く, 遠く (駅近く, ５年近く, 遠くへ).
    fn adverb(&self, spot: &Spot<'_>) -> bool {
        // The rest of the text: a 3-char window misses 高くない ending it.
        let next = self.text.from(spot.end).unwrap_or_default();
        let negative = spot.spelled.ends_with('く')
            && ["ない", "なかっ", "なく", "あり", "はな", "もな"]
                .iter()
                .any(|k| next.starts_with(k));
        let near_far = ["近く", "遠く"].contains(&spot.spelled)
            && (self.text.word_ending(spot.start).is_some_and(|w| {
                matches!(w.class, Class::Noun | Class::Suffix)
                    || amount_before(self.text, spot.start)
            }) || ["へ", "に", "の", "で", "から", "まで", "を"]
                .iter()
                .any(|k| next.starts_with(k)));
        !negative && !near_far
    }

    /// 間 "while", but not of "between" (XとYの間: its の shows alone) or a
    /// length of time (一時間).
    fn during(&self, spot: &Spot<'_>, particle: &mut Vec<(usize, PointId)>) -> bool {
        let at = if spot.spelled.starts_with('の') {
            spot.start + 1
        } else {
            spot.start
        };
        // 一分|間, not 三日|の間に "within three days".
        let length = at == spot.start && amount_before(self.text, at);
        let between = self.between(at);
        if between && spot.spelled.starts_with('の') {
            particle.push((spot.start, PointId::NoParticle));
        }
        !between && !length
    }

    /// Xの前に is "before" for an event (食事の前に, 授業の前に) and "in
    /// front of" for a place or thing (映画館の前に).
    fn before_event(&self, start: usize) -> bool {
        !self.after_char(start, 'の')
            || self.text.word_ending(start - 1).is_some_and(|w| {
                let t = self.text.word(w);
                (w.reasons.is_empty() && w.entry.is_some_and(segment::takes_suru))
                    || EVENTS.iter().any(|e| t.ends_with(e))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::super::around::around;
    use super::*;
    use crate::tests::entry;

    /// Whether `id` stays on a match of `start..start + len` in `s`, and
    /// the particles its drop leaves.
    fn keeps(s: &str, start: usize, len: usize, id: PointId) -> (bool, Vec<(usize, PointId)>) {
        around(s, |a| keeps_in(a, start, len, id))
    }

    fn keeps_in(
        a: &Around<'_>,
        start: usize,
        len: usize,
        id: PointId,
    ) -> (bool, Vec<(usize, PointId)>) {
        let m = GrammarMatch::new(start, len, vec![entry(PointId::Mou)], MatchKind::Text);
        let mut particle = Vec::new();
        let keep = a.keeps(&a.spot(&m), id, &mut particle);
        (keep, particle)
    }

    #[test]
    fn you_ni_after_a_past_verb_is_as() {
        assert!(!keeps("食べたように", 3, 3, PointId::YouNiPurpose).0);
        assert!(keeps("食べるように", 3, 3, PointId::YouNiPurpose).0);
    }

    #[test]
    fn no_way_isnt_there_is_no() {
        assert!(!keeps("仕方がない", 2, 3, PointId::GaAru).0);
        assert!(keeps("仕方がある", 2, 3, PointId::GaAru).0);
        assert!(keeps("本がない", 1, 3, PointId::GaAru).0);
        assert!(!keeps("しかたがない", 0, 2, PointId::ShikaNai).0);
    }

    #[test]
    fn yo_ends_something() {
        assert!(keeps("本よ", 1, 1, PointId::Yo).0);
        assert!(keeps("本よ。", 1, 1, PointId::Yo).0);
        assert!(!keeps("本よく", 1, 1, PointId::Yo).0);
    }

    #[test]
    fn a_point_inside_a_word_as_written_is_dropped() {
        // A point starting at 校 of 学校.
        assert!(!keeps("学校", 1, 1, PointId::NaiTo).0);
        assert!(keeps("本と", 1, 1, PointId::ToConditional).0);
    }

    #[test]
    fn a_noun_before_dake_ni_is_only() {
        assert!(!keeps("本だけに", 1, 3, PointId::DakeNi).0);
        assert!(keeps("本だけに、", 1, 3, PointId::DakeNi).0);
        assert!(keeps("高いだけに", 2, 3, PointId::DakeNi).0);
    }

    #[test]
    fn the_ku_adverb_isnt_an_amounts_or_a_negatives() {
        assert!(keeps("高く走る", 0, 2, PointId::KuAdverb).0);
        assert!(!keeps("高くない。", 0, 2, PointId::KuAdverb).0);
        assert!(!keeps("高くありません", 0, 2, PointId::KuAdverb).0);
        // 近く after a noun is "near".
        assert!(!keeps("学校近く", 2, 2, PointId::KuAdverb).0);
        assert!(!keeps("近くへ行く", 0, 2, PointId::KuAdverb).0);
    }

    #[test]
    fn the_ku_adverb_check_reads_to_the_texts_end() {
        // Fewer than 3 chars left after the く.
        assert!(!keeps("高くない", 0, 2, PointId::KuAdverb).0);
        assert!(!keeps("近くへ", 0, 2, PointId::KuAdverb).0);
        assert!(!keeps("近くに", 0, 2, PointId::KuAdverb).0);
        assert!(keeps("高く", 0, 2, PointId::KuAdverb).0);
    }

    #[test]
    fn number_wa_is_a_topic_before_a_comma_after_dai_or_before_da() {
        assert!(keeps("三十分は食べる", 3, 1, PointId::NumberWa).0);
        assert!(!keeps("三十分は、食べる", 3, 1, PointId::NumberWa).0);
        assert!(!keeps("三十分は本だ", 3, 1, PointId::NumberWa).0);
        assert!(!keeps("第3分は食べる", 3, 1, PointId::NumberWa).0);
    }

    #[test]
    fn aida_of_between_leaves_its_no() {
        // 本と学校の間: the の shows alone.
        let (keep, particle) = keeps("本と学校の間", 4, 2, PointId::Aida);
        assert!(!keep);
        assert_eq!(particle, [(4, PointId::NoParticle)]);
        assert!(keeps("学校の間", 2, 2, PointId::Aida).0);
    }

    #[test]
    fn ga_suru_after_no_sense_noun_leaves_its_ga() {
        let (keep, particle) = keeps("本がする", 1, 3, PointId::GaSuru);
        assert!(!keep);
        assert_eq!(particle, [(1, PointId::GaParticle)]);
        assert!(keeps("音がする", 1, 3, PointId::GaSuru).0);
    }

    #[test]
    fn hitsuyou_before_to_suru_is_to_require() {
        let (keep, particle) = keeps("本が必要とする", 1, 3, PointId::HitsuyouGaAru);
        assert!(!keep);
        assert_eq!(particle, [(1, PointId::GaParticle)]);
        assert!(keeps("本が必要となる", 1, 3, PointId::HitsuyouGaAru).0);
    }

    #[test]
    fn mae_ni_after_no_is_before_an_event() {
        assert!(keeps("食べる前に", 3, 2, PointId::MaeNi).0);
        assert!(keeps("散歩の前に", 3, 2, PointId::MaeNi).0);
        assert!(keeps("時の前に", 2, 2, PointId::MaeNi).0);
        assert!(!keeps("学校の前に", 3, 2, PointId::MaeNi).0);
    }

    #[test]
    fn koto_after_a_verb_nominalizes() {
        assert!(keeps("食べること", 3, 2, PointId::KotoNominalizer).0);
    }

    #[test]
    fn a_point_this_file_has_no_rule_for_stays() {
        assert!(keeps("本", 0, 1, PointId::Mou).0);
    }
}
