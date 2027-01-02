//! Points found where they make no sense: one rule per kind.

mod around;
mod endings;
mod keep;
mod reread;
mod takes_ni;

use crate::*;
use around::{Around, nothing_after, question};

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
    /// - ほど〜ない over ば〜ほど's ほど (急げば急ぐほど), the particle に of
    ///   an adverb (自由に);
    /// - ように "so that" after a past verb (言ったように "as"), あまり〜ない
    ///   with no negative after it ("too much"), かも, 何も or あれ inside a
    ///   longer word (あたかも, 何もかも, あれば);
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
    /// - と見える, と並んで and とは after an adverb that takes と are its と
    ///   (はっきりと見える "see clearly", not "it seems");
    /// - と right after a closing quote mark quotes (「…」と彼は言う).
    pub(crate) fn drop_strays(&self, text: &Text<'_>, grammar: &mut Vec<GrammarMatch>) {
        let around = Around::new(text, self.dict, grammar);
        grammar.retain(|m| !around.crosses_adverb(m));
        let mut added = around.quote_marks(grammar);
        // The particle a dropped point opened (が of がした), to show alone.
        let mut particle: Vec<(usize, PointId)> = Vec::new();
        for m in grammar.iter_mut() {
            // An adverb's と (はっきりと言う) neither quotes nor joins.
            if let Some(e) = m
                .entries
                .iter()
                .find(|e| e.id == PointId::ToAdverb)
                .cloned()
            {
                m.entries = vec![e];
                continue;
            }
            // Where a と quotes (ケンと呼ぶ), it isn't "and" or "with" too.
            if m.entries.iter().any(|e| e.quote) {
                m.entries.retain(|e| e.quote);
            }
            let spot = around.spot(m);
            if around.reread(m, &spot, &mut added) {
                continue;
            }
            m.entries
                .retain(|e| around.keeps(&spot, e.id, &mut particle));
        }
        grammar.retain(|m| !m.entries.is_empty());
        around.hidden_endings(grammar, &mut added);
        particle.extend(split_demo(text, grammar));
        particle.extend(bare_no(text, grammar));
        particle.extend(bare_ni(text, grammar));
        particle.extend(split_tomo(text, grammar));
        particle.extend(asking_te(text, grammar));
        if let Some(e) = around.entry(PointId::Tachi) {
            particle.extend(plural_ending(text, grammar, &e));
        }
        if let Some(e) = around.entry(PointId::Demo) {
            added.extend(
                any_demo(text, grammar)
                    .map(|at| GrammarMatch::new(at, 2, vec![e.clone()], MatchKind::Text)),
            );
        }
        grammar.extend(added);
        self.show_particles(grammar, particle);
        for (at, len, id) in bare_na(text, grammar) {
            // いい人|なの|でしょう: the な joins the の that explains.
            if let Some(m) = grammar
                .iter_mut()
                .find(|m| id == PointId::NDesu && m.start == at + 1 && m.len == 1 && m.has(id))
            {
                m.move_to(at, 2);
            } else if let Some(e) = around.entry(id) {
                grammar.push(GrammarMatch::new(at, len, vec![e], MatchKind::Text));
            }
        }
    }
}

impl Analyzer<'_> {
    /// Shows each of `particles`, a place and its point, that no match of
    /// `grammar` covers.
    pub(crate) fn show_particles(
        &self,
        grammar: &mut Vec<GrammarMatch>,
        particles: Vec<(usize, PointId)>,
    ) {
        for (at, id) in particles {
            if !grammar.iter().any(|m| m.start <= at && at < m.end())
                && let Some(e) = self.dict.by_id(id)
            {
                grammar.push(GrammarMatch::new(at, 1, vec![e.clone()], MatchKind::Text));
            }
        }
    }
}

/// What a な no point holds is, as the start and length of its point:
/// - before の or ん, the のだ of an explanation (きれいなんだろう,
///   本当なのだろうか), or a な adjective's where the の makes a noun
///   (頑固なのは);
/// - ような written その様な, or after どの;
/// - a な adjective's before a noun, though the dictionary has it as a noun
///   (高齢な両親), or before a comma (いやな、古い家);
/// - ending the sentence, なあ after a clause that can't be forbidden
///   (気に入らんな, ようにな) or a set phrase (ありがとうな).
fn bare_na(text: &Text<'_>, grammar: &[GrammarMatch]) -> Vec<(usize, usize, PointId)> {
    const THANKS: [&str; 5] = ["ありがとう", "ごめん", "すまん", "よろしく", "悪い"];
    let held = |at: usize| grammar.iter().find(|m| m.start <= at && at < m.end());
    let read = |w: &Word| {
        let (at, end) = (w.start, w.end());
        let prev = text.word_ending(at)?;
        let before = text.word(prev);
        if text.starts_at(end, "ん") {
            return Some((at, 1, PointId::NDesu));
        }
        if text.starts_at(end, "の") {
            let noun = held(end).is_some_and(|m| m.has(PointId::NoNominalizer));
            let id = if noun {
                PointId::NaAdjective
            } else {
                PointId::NDesu
            };
            return Some((at, 1, id));
        }
        if ends_here(text, end, false) {
            let marvels = THANKS.contains(&before)
                || before.ends_with("だろ")
                || before.ends_with("ように")
                || (prev.reasons.contains(Reason::Negative) && before.ends_with('ん'));
            return marvels.then_some((at, 1, PointId::Naa));
        }
        for (you, n) in [("よう", 2), ("様", 1)] {
            if before.ends_with(you) && prev.class == Class::NaAdjective {
                return Some((at - n, n + 1, PointId::NoYouNa));
            }
        }
        let na_adjective = prev
            .entry
            .is_some_and(|e| segment::classes(e).contains(Class::NaAdjective));
        let noun_next = text
            .word_starting(end)
            .is_some_and(|n| matches!(n.class, Class::Noun | Class::Unknown));
        // 今|なお "still", read as 今|な|お….
        let links = (prev.class == Class::Noun && noun_next && before != "今")
            || (na_adjective && text.chars.get(end) == Some(&'、'));
        links.then_some((at, 1, PointId::NaAdjective))
    };
    text.words
        .iter()
        .filter(|w| text.word(w) == "な" && held(w.start).is_none())
        .filter_map(read)
        .collect()
}

/// Where a question word's でも is "any" (誰でも, いつでも, 誰とでも), even
/// inside a word the dictionary lists whole, and no point holds it. Not
/// 何でもない "it's nothing", 誰でもない "it's nobody".
fn any_demo<'a>(
    text: &'a Text<'_>,
    grammar: &'a [GrammarMatch],
) -> impl Iterator<Item = usize> + 'a {
    (1..text.len()).filter(move |&at| {
        let after = |end: usize| {
            [1, 2, 3].into_iter().find_map(|n| {
                let from = end.checked_sub(n)?;
                let word = text.slice(from, end)?;
                (text.word_start(from) && question(word)).then_some(word)
            })
        };
        let held = |m: &GrammarMatch| m.start < at + 2 && at < m.end();
        text.starts_at(at, "でも")
            && match (after(at), text.slice(at - 1, at)) {
                (Some(_), _) => !nothing_after(text, at + 2),
                (None, Some("に" | "と" | "へ")) => after(at - 1).is_some(),
                _ => false,
            }
            && !grammar.iter().any(held)
    })
}

/// The と and も of a とも that no point holds, where it quotes: after a
/// closing quote mark (「…」とも述べた), or before a verb of saying or seeing
/// as (前哨戦とも見なされる, 前哨戦とも見られる; not ちらりとも見ない, nor 彼とも話す
/// "with him too").
/// Before なる, only the も: the と is なる's (受け皿会社ともなった). Not
/// "both" (２人とも言った, 両者とも), nor 遅くとも, 行こうとも.
fn split_tomo(text: &Text<'_>, grammar: &[GrammarMatch]) -> Vec<(usize, PointId)> {
    const SAID: [&str; 16] = [
        "言う",
        "いう",
        "述べる",
        "語る",
        "報告",
        "供述",
        "説明",
        "指摘",
        "発表",
        "評す",
        "評する",
        "呼ぶ",
        "見なす",
        "みなす",
        "考える",
        "思う",
    ];
    let mut particle = Vec::new();
    for w in text.words.iter().filter(|w| text.word(w) == "とも") {
        let held = grammar
            .iter()
            .any(|m| m.start < w.end() && w.start < m.end() && !m.has(PointId::ToQuote));
        // 両者とも, and 両容疑者とも, split as 両|容疑者.
        let both = amount_before(text, w.start)
            || text
                .chars
                .iter()
                .take(w.start)
                .rev()
                .take_while(|c| !"、。".contains(**c))
                .any(|&c| c == '両');
        let quoted = text.before_is(w.start, "」") || text.before_is(w.start, "』");
        if held || (both && !quoted) {
            continue;
        }
        let next = text.word_starting(w.end());
        let says = next.is_some_and(|n| {
            SAID.contains(&n.base.as_str())
                || (n.base == "見る" && n.reasons.contains(Reason::Passive))
        });
        if quoted || says {
            particle.push((w.start, PointId::ToQuote));
        }
        if quoted || says || next.is_some_and(|n| n.base == "なる") {
            particle.push((w.start + 1, PointId::MoParticle));
        }
    }
    particle
}

/// Where a に after a noun is held by no point, one having been ruled out
/// (私の前に, 今週末に) or none reading it (一時間に６キロ, お母さんに
/// よろしく): the particle.
fn bare_ni(text: &Text<'_>, grammar: &[GrammarMatch]) -> Vec<(usize, PointId)> {
    text.words
        .iter()
        .filter(|w| {
            text.word(w) == "に"
                && text.word_ending(w.start).is_some_and(|p| {
                    p.reasons.is_empty()
                        && !text.word(p).ends_with("よう")
                        && matches!(
                            p.class,
                            Class::Noun | Class::Suffix | Class::Unknown | Class::Adverb
                        )
                })
                && !grammar
                    .iter()
                    .any(|m| m.start <= w.start && w.start < m.end())
        })
        .map(|w| (w.start, PointId::NiParticle))
        .collect()
}

/// The ら or 達 of a word JMdict lists whole as more than one person (彼ら,
/// 僕ら, 私達), by its gloss: not 友達 "friend", nor これら, things.
fn plural_ending(
    text: &Text<'_>,
    grammar: &[GrammarMatch],
    tachi: &GrammarEntry,
) -> Vec<(usize, PointId)> {
    text.words
        .iter()
        .filter(|w| {
            let last = w.end() - 1;
            w.len >= 2
                && text.word(w).ends_with(['ら', '達'])
                && w.entry.is_some_and(|entry| said_inside(tachi, entry))
                && !grammar.iter().any(|m| m.start <= last && last < m.end())
        })
        .map(|w| (w.end() - 1, PointId::Tachi))
        .collect()
}

/// The て of a plain verb that ends a sentence asks for it: 教えて。,
/// 電話して！ Not one that gives a reason or trails off: ごめん、遅れて。,
/// 遅れちゃって。, と思って。, 見たりして。.
fn asking_te(text: &Text<'_>, grammar: &[GrammarMatch]) -> Vec<(usize, PointId)> {
    let plain = Reasons::of(&[Reason::TeForm, Reason::SuruStem, Reason::Causative]);
    let excuse = ["ごめん", "すまん", "すみません"]
        .iter()
        .any(|sorry| text.starts_at(0, sorry));
    text.words
        .iter()
        .filter(|w| {
            let word = text.word(w);
            let asks = w.reasons.contains(Reason::TeForm)
                && plain.contains_all(w.reasons)
                && matches!(w.class, Class::Verb | Class::Noun)
                && word.ends_with(['て', 'で'])
                && !["思う", "ちゃう", "じゃう", "やがる", "いる"].contains(&w.base.as_str());
            let trails = text
                .word_ending(w.start)
                .is_some_and(|p| p.reasons.contains(Reason::Tari) || text.word(p) == "ばかり");
            asks && !excuse
                && !trails
                && text
                    .chars
                    .get(w.end())
                    .is_none_or(|c| "。！!」』".contains(*c))
                && !grammar
                    .iter()
                    .any(|m| m.start < w.end() && w.end() <= m.end())
        })
        .map(|w| (w.end() - 1, PointId::TeKudasai))
        .collect()
}

/// Where a の no point holds is, by the words around it:
/// - after a clause, the のだ of an explanation before a guess or なら
///   (知らないのかもしれない, 行ったのでしょう), or the の that makes a noun
///   of it before a particle (行くのと同じ, 泣かせておくのも);
/// - between two nouns, one the dictionary has as an adverb, a な adjective
///   or a stem (ちょっとの間, 最高の一日, 捕らわれの身), or after a digit or
///   a quote (２、３の質問).
fn bare_no(text: &Text<'_>, grammar: &[GrammarMatch]) -> Vec<(usize, PointId)> {
    const GUESSES: [&str; 10] = [
        "かもしれ",
        "かも知れ",
        "でしょう",
        "だろう",
        "なら",
        "では",
        "じゃ",
        "かしら",
        "かな",
        "に違いな",
    ];
    let read = |w: &Word| {
        let next = text.word_starting(w.end());
        let Some(prev) = text.word_ending(w.start) else {
            let c = text.chars.get(w.start.checked_sub(1)?)?;
            return (next.is_some() && ("」』".contains(*c) || japanese_utils::is_numeral(*c)))
                .then_some(PointId::NoParticle);
        };
        let noun_made = [Reason::MasuStem, Reason::Nominalization, Reason::Adverbial]
            .iter()
            .any(|&r| prev.reasons == Reasons::of(&[r]));
        if !noun_made && head_before(text, w.start).is(After::Predicate) {
            let after = |t: &str| text.starts_at(w.end(), t);
            // 行くのでは遅い: "if one goes", not のではない.
            let topic = next.is_some_and(|n| {
                text.word(n) == "では"
                    && text.chars.get(n.end()).is_some_and(|&c| {
                        japanese_utils::is_japanese(c) && !"なあとっ。、？！」』".contains(c)
                    })
            });
            return if topic {
                Some(PointId::NoNominalizer)
            } else if GUESSES.iter().any(|g| after(g)) {
                Some(PointId::NDesu)
            } else {
                next.is_some_and(|n| ["と", "も", "とは", "って"].contains(&text.word(n)))
                    .then_some(PointId::NoNominalizer)
            };
        }
        // そんなの, こういうの: "one", no noun before it.
        (prev.class != Class::Prenominal
            && next.is_some_and(|n| !matches!(n.class, Class::Particle | Class::Auxiliary)))
        .then_some(PointId::NoParticle)
    };
    text.words
        .iter()
        .filter(|w| {
            text.word(w) == "の"
                && !grammar
                    .iter()
                    .any(|m| m.start <= w.start && w.start < m.end())
        })
        .filter_map(|w| Some((w.start, read(w)?)))
        .collect()
}

/// でも the breakdown reads as で + も (地域でも被害が, see the text
/// matcher's "demo") and no point holds: its two particles. Not after a
/// question word: 誰でも, どちらでも are "any".
fn split_demo(text: &Text<'_>, grammar: &[GrammarMatch]) -> Vec<(usize, PointId)> {
    let mut particle = Vec::new();
    for w in text.words {
        let after_question = text
            .word_ending(w.start)
            .is_some_and(|v| question(text.word(v)));
        if w.class == Class::Particle
            && text.word(w) == "でも"
            && !after_question
            && !grammar
                .iter()
                .any(|m| m.start <= w.start && w.start < m.end())
        {
            particle.push((w.start, PointId::DeParticle));
            particle.push((w.start + 1, PointId::MoParticle));
        }
    }
    particle
}
