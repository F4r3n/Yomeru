//! The grammar entry model: one point of `data/grammar.toml`, Yomeru's own
//! grammar dictionary, as the UIs render it.

use serde::{Deserialize, Serialize};

use crate::PointId;

/// A JLPT level, easiest first; written "N5"…"N1".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Jlpt {
    N5,
    N4,
    N3,
    N2,
    N1,
}

impl Jlpt {
    /// Every level, easiest first; `level as usize` indexes it.
    pub const ALL: [Jlpt; 5] = [Self::N5, Self::N4, Self::N3, Self::N2, Self::N1];

    /// The level as written: "N5"…"N1".
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::N5 => "N5",
            Self::N4 => "N4",
            Self::N3 => "N3",
            Self::N2 => "N2",
            Self::N1 => "N1",
        }
    }
}

/// Speech outside standard Japanese, which the Grammar page lists apart
/// from the levels; written "kansai" or "slang".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variety {
    /// Kansai dialect: や, へん, ねん.
    Kansai,
    /// Slang and rough speech: やがる, むず.
    Slang,
}

impl Variety {
    pub const ALL: [Variety; 2] = [Self::Kansai, Self::Slang];

    /// The badge's text: "Kansai", "Slang".
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Kansai => "Kansai",
            Self::Slang => "Slang",
        }
    }
}

impl std::fmt::Display for Variety {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::fmt::Display for Jlpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A point as the Grammar page's list of a level shows it: what picks it,
/// not what teaches it (no explanation or examples).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarSummary {
    pub id: PointId,
    /// What its review cards key on.
    pub seq: u32,
    pub pattern: String,
    /// [`GrammarEntry::title`]. Defaulted: an older server doesn't send it.
    #[serde(default)]
    pub title: String,
    /// The pattern in kana; empty when it has no kanji.
    pub reading: String,
    /// The other spellings, for the list's search box (ばいい finds
    /// たらいい). Defaulted: an older server doesn't send them.
    #[serde(default)]
    pub forms: Vec<String>,
    pub meaning: String,
    /// The place in the level's study order ([`GrammarEntry::rank`]).
    pub rank: u32,
    pub jlpt: Jlpt,
    /// Kansai or slang: listed apart from the levels.
    pub variety: Option<Variety>,
}

impl GrammarSummary {
    /// What to call the point on screen.
    pub fn name(&self) -> &str {
        name(&self.title, &self.pattern)
    }

    /// The badge: the variety, else the level.
    pub fn badge(&self) -> &'static str {
        self.variety.map_or(self.jlpt.as_str(), Variety::as_str)
    }
}

impl From<&GrammarEntry> for GrammarSummary {
    fn from(e: &GrammarEntry) -> Self {
        Self {
            id: e.id,
            seq: e.seq,
            pattern: e.pattern.clone(),
            title: e.title.clone(),
            reading: e.reading.clone(),
            forms: e.forms.clone(),
            meaning: e.meaning.clone(),
            rank: e.rank,
            jlpt: e.jlpt,
            variety: e.variety,
        }
    }
}

/// One grammar point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarEntry {
    /// ASCII slug ("te-mo-ii"): the readable key, for links and lookups.
    pub id: PointId,
    /// The entry's number, issued once from `grammar.toml`'s `next_seq` and
    /// never reused: review cards key on it.
    pub seq: u32,
    /// The headword as learners look it up, e.g. "てもいい".
    pub pattern: String,
    /// What the point is called on screen when the pattern alone doesn't say
    /// it (く／に for く, which is also 静かに's に); empty for most. Never
    /// searched for in a text: show [`Self::name`], match on [`Self::keys`].
    #[serde(default)]
    pub title: String,
    /// The pattern in kana ("まえに" for 前に), shown under it; empty when
    /// the pattern has no kanji.
    pub reading: String,
    /// For a generic pattern (疑問詞＋か／も), a few of the words it stands
    /// for (誰か, 何か), shown under it; empty otherwise.
    pub covers: Vec<String>,
    /// Other spellings and variants a lookup also finds.
    pub forms: Vec<String>,
    /// Bunpro's level for the point; for a [`Variety`] point, the level
    /// of the standard form it stands for (ねん: のだ's), its study order.
    pub jlpt: Jlpt,
    /// Kansai dialect or slang: the Grammar page lists it apart, and its
    /// badge says so instead of the level.
    #[serde(default)]
    pub variety: Option<Variety>,
    /// The point's place in its level's study order (Bunpro's), smallest
    /// first; points of one rank go by `seq`.
    pub rank: u32,
    /// One line, for the popup and the card's back.
    pub meaning: String,
    /// How it attaches, one line per construction, e.g. "Verb［て］ + もいい".
    pub formation: Vec<String>,
    /// What it does and when to use it, a short paragraph.
    pub explanation: String,
    /// Nuances, pitfalls, look-alikes, one fact each; may be empty. One
    /// note shows as a paragraph, several as a list.
    pub notes: Vec<String>,
    /// Patterns worth comparing, with the headword to show and search.
    pub related: Vec<Related>,
    /// Ids of the entries sharing a spelling with this one; a lookup shows
    /// them together.
    pub homographs: Vec<PointId>,
    pub examples: Vec<Example>,
    /// False keeps the entry out of the hover popup: search only.
    pub hover: bool,
    /// How a production answer is checked for this point.
    pub check: AnswerCheck,
    /// Deinflection reasons ([`deinflect::Reason::name`]) a word carries
    /// when it shows this point: `adverbial` for the く adverb (速く). For
    /// the sentence breakdown only; the answer check reads `check`.
    #[serde(default)]
    pub reads: Vec<String>,
    /// What the point attaches to ([`After`]): the sentence
    /// breakdown finds it only after one of them (に行く after a ます-stem
    /// or a する noun, not 学校に行く). Empty: after anything.
    #[serde(default)]
    pub after: Vec<After>,
    /// The point ends a sentence (the の of 行くの？): the breakdown finds
    /// it only before the end, punctuation or a sentence-ending particle
    /// (よ, ね), not before the は of 行くのは.
    #[serde(default)]
    pub ends: bool,
    /// The point never ends a sentence (the にしろ of 雨にしろ、…): the
    /// breakdown skips it where [`Self::ends`] points are found, and
    /// にしろ at the end reads as にする's command.
    #[serde(default)]
    pub continues: bool,
    /// The point's final に or と is never before する or なる (以上に,
    /// "more than"; ないと, "must"): there it is にする's, になる's or
    /// とする's, and 以上にしろ reads as 以上 + にする, いないとして as a
    /// quote + とする.
    #[serde(default)]
    pub no_suru: bool,
    /// The point's final と is never before a verb of saying or thinking
    /// (言う, 思う): there it quotes (いいと言う), and the conditional と
    /// isn't found.
    #[serde(default)]
    pub no_quote: bool,
    /// The point is the と of a quote: found only right before a verb of
    /// saying, thinking or naming (言った, 答える, 呼ぶ), where the other
    /// と points aren't.
    #[serde(default)]
    pub quote: bool,
    /// The point ends a clause and is never before a particle (の結果、…):
    /// before が, を, は… it is the noun of its spelling (試験の結果が出た).
    #[serde(default)]
    pub no_particle: bool,
    /// The point also ends a word the dictionary lists whole (新型, 痛み,
    /// 三回目): the breakdown finds it inside a word, ending it, when its
    /// [`Self::after`] (which it needs) fits the rest of the word.
    #[serde(default)]
    pub suffix: bool,
    /// The point also opens a word the dictionary lists whole (各国,
    /// 真っ暗): the breakdown finds it at a word's start, ending inside
    /// it, when the rest is a word or an adjective's stem.
    #[serde(default)]
    pub prefix: bool,
    /// Inside a word the dictionary lists whole (食べかける, 出かける),
    /// the breakdown finds the point only when a gloss of the word's
    /// first sense holds one of these (`start *ing`: `*` stands for a word):
    /// 食べかける "to start eating" is かける "half-done", 出かける "to go
    /// out" isn't. Empty: anywhere.
    #[serde(default)]
    pub inside_glosses: Vec<String>,
    /// What the clause after the point can't be; `None` for a point that
    /// takes any.
    #[serde(default)]
    pub second_half: Option<SecondHalf>,
    /// Sentences that misuse the point, which the answer check must see.
    #[serde(default)]
    pub wrong: Vec<String>,
}

/// The rule of a point that joins two clauses on the second: what it can't
/// ask or want (駅に着くと、… can't lead to a request), and whose act it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondHalf {
    pub not: Vec<Mood>,
    /// Both clauses are about the same person (ながら).
    pub same_subject: bool,
    /// The point to use there instead.
    pub instead: Option<Related>,
}

impl GrammarEntry {
    /// The badge: the variety, else the level.
    pub fn badge(&self) -> &'static str {
        self.variety.map_or(self.jlpt.as_str(), Variety::as_str)
    }
}

/// The kinds of word `after` can name, written in kebab case in
/// `grammar.toml` (`after = ["masu-stem"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum After {
    /// A verb in its dictionary form: 走る, 電話する.
    VerbPlain,
    /// A verb's ます-stem: 食べ, 遊び.
    MasuStem,
    /// A noun that takes する: 散歩, 勉強.
    SuruNoun,
    /// A number, with or without its counter: 三十分, 100, 五つ.
    Amount,
    /// A noun or この, その…: 東京, この.
    NounOrDemonstrative,
    /// A noun or a particle: 私, 由利さん, から.
    NounOrParticle,
    /// A verb, adjective or ending, conjugated or not: 行くの, 高いの,
    /// 行ったのか; a form starting with な also after a noun or
    /// な-adjective: 休みなの.
    Predicate,
    /// What がる follows: 寒, 欲し, 嫌, 行きた.
    AdjectiveStem,
    /// A verb's て-form: 見て of 見て回る.
    TeForm,
    /// Nothing: the start of a sentence or a clause, after punctuation
    /// (the では of では、始めましょう, not of 交渉では).
    ClauseStart,
    /// A particle or この, その…: the の of 夏休みの間, その; not a noun
    /// right before it (賢島間 is a section of a line).
    ParticleOrDemonstrative,
    /// An adverb that takes と: ゆっくり, 堂々, バタン.
    ToAdverb,
}

/// What a sentence's main clause asks or wants, when it isn't a plain
/// statement: what some points can't lead to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mood {
    /// 電話してください, 電話して.
    Request,
    /// 行け, 行きなさい.
    Command,
    /// 行こう, 行きましょう.
    Invitation,
    /// 行きたい, 来てほしい.
    Wish,
    /// 行くつもりだ, 行こうと思う.
    Intention,
}

/// How an answer breaks its point's [`SecondHalf`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Misuse {
    /// The second clause asks or wants this.
    LeadsTo(Mood),
    /// Each clause has its own subject: 私が歌いながら、彼が踊った.
    TwoSubjects,
}

impl Mood {
    /// As in "it can't lead to a request".
    pub fn phrase(self) -> &'static str {
        match self {
            Self::Request => "a request",
            Self::Command => "a command",
            Self::Invitation => "\u{201c}let\u{2019}s\u{201d}",
            Self::Wish => "a wish",
            Self::Intention => "a plan",
        }
    }
}

/// How a production review checks that the typed answer uses the point.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnswerCheck {
    /// The pattern or one of its `forms` appears in the answer, conjugated
    /// or not: てから, ちゃだめ.
    #[default]
    Forms,
    /// A verb of the answer is in one of these forms: 食べさせた for the
    /// causative. For the points that are a conjugation, not a fixed string.
    Inflection { forms: Vec<Inflection> },
    /// No automatic check: the user compares with the reference and rates.
    /// For what neither finds reliably (the く adverb, the て join).
    SelfGraded,
}

/// A verb form an [`AnswerCheck::Inflection`] asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Inflection {
    Passive,
    Potential,
    Causative,
    CausativePassive,
    Volitional,
    Imperative,
    /// The plain past (食べた); the breakdown shows it on plain verbs only.
    Past,
    /// The plain negative (食べない); on plain verbs only, and not in the
    /// negative past, which is the past's.
    Negative,
}

impl Inflection {
    pub const ALL: [Inflection; 8] = [
        Self::Passive,
        Self::Potential,
        Self::Causative,
        Self::CausativePassive,
        Self::Volitional,
        Self::Imperative,
        Self::Past,
        Self::Negative,
    ];

    /// The deinflection reasons a verb in this form carries, all of them.
    pub fn reasons(self) -> deinflect::Reasons {
        use deinflect::{Reason, Reasons};
        match self {
            Self::Passive => Reasons::of(&[Reason::Passive]),
            Self::Potential => Reasons::of(&[Reason::Potential]),
            Self::Causative => Reasons::of(&[Reason::Causative]),
            Self::CausativePassive => Reasons::of(&[Reason::Causative, Reason::Passive]),
            Self::Volitional => Reasons::of(&[Reason::Volitional]),
            Self::Imperative => Reasons::of(&[Reason::Imperative]),
            Self::Past => Reasons::of(&[Reason::Past]),
            Self::Negative => Reasons::of(&[Reason::Negative]),
        }
    }

    /// The name `grammar.toml` uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passive => "passive",
            Self::Potential => "potential",
            Self::Causative => "causative",
            Self::CausativePassive => "causative-passive",
            Self::Volitional => "volitional",
            Self::Imperative => "imperative",
            Self::Past => "past",
            Self::Negative => "negative",
        }
    }
}

/// `title`, or `pattern` without one.
fn name<'a>(title: &'a str, pattern: &'a str) -> &'a str {
    if title.is_empty() { pattern } else { title }
}

/// A related point: its id, its pattern to search and its title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Related {
    pub id: PointId,
    pub pattern: String,
    /// [`GrammarEntry::title`].
    #[serde(default)]
    pub title: String,
}

impl Related {
    /// What to call the point on screen.
    pub fn name(&self) -> &str {
        name(&self.title, &self.pattern)
    }
}

impl From<&GrammarEntry> for Related {
    fn from(e: &GrammarEntry) -> Self {
        Self {
            id: e.id,
            pattern: e.pattern.clone(),
            title: e.title.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Example {
    /// The sentence, the pattern highlighted.
    pub ja: Rich,
    pub en: String,
    /// Tatoeba sentence ids, `<ja>_<en>`; empty for our own sentences.
    pub tatoeba: String,
    /// The example's key within its entry, which reports and verdicts point
    /// at: the `tatoeba` pair, or `y<n>` for our own sentences.
    pub key: String,
    /// Other correct answers to the English, plain text: production
    /// reviews compare an answer with the closest of `ja` and these.
    #[serde(default)]
    pub also: Vec<String>,
    /// What the audio speaks instead of `ja`, to fix a misreading (kana:
    /// "いちにち"); empty speaks `ja`.
    #[serde(default)]
    pub say: String,
    /// The word right before the mark that the point changes the form of,
    /// in its dictionary form (飲む for 飲み{すぎた}); empty when it changes
    /// none. The mark comes after one of its stems ([`crate::stem_before`]).
    #[serde(default)]
    pub word: String,
    /// The audio file of `say`, or else of `ja` ([`crate::audio::file_name`]).
    #[serde(default)]
    pub audio: String,
}

/// Text with the pattern marked: a run of spans.
pub type Rich = Vec<Span>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Span {
    Text {
        text: String,
    },
    /// The grammar point itself within an example.
    Highlight {
        text: String,
    },
}

impl Span {
    pub fn text(&self) -> &str {
        match self {
            Span::Text { text } | Span::Highlight { text } => text,
        }
    }
}

/// The plain text of a rich run.
pub fn plain(rich: &[Span]) -> String {
    rich.iter().map(Span::text).collect()
}

/// A formation line without its trailing example: "Noun + に行く   (買い物に行く)"
/// gives "Noun + に行く". Brackets that are part of the structure stay.
pub fn bare_formation(line: &str) -> &str {
    match line.split_once("   (") {
        Some((head, _)) if line.ends_with(')') => head,
        _ => line,
    }
}

/// `text` in runs, each with whether it is struck out: the notation marks a
/// dropped letter with U+0336 after it (［い̶］), which fonts draw badly, so
/// clients strike the run themselves. The marks are left out.
pub fn struck_runs(text: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{0336}' {
            continue;
        }
        let struck = chars.peek() == Some(&'\u{0336}');
        match out.last_mut() {
            Some((run, s)) if *s == struck => run.push(c),
            _ => out.push((c.to_string(), struck)),
        }
    }
    out
}

/// How to make a form a formation line names, in short lines written like
/// one ("る-verb: る → て   (食べる → 食べて)").
pub type FormRule = &'static [&'static [&'static str]];

const TE: &[&str] = &[
    "る-verb: る → て   (食べる → 食べて)",
    "う-verb: う, つ, る → って   (買う → 買って)",
    "む, ぶ, ぬ → んで   (飲む → 飲んで)",
    "く → いて, ぐ → いで   (書く → 書いて)",
    "す → して   (話す → 話して)",
    "する → して, 来る → 来て (きて), 行く → 行って",
];
const TA: &[&str] = &[
    "る-verb: る → た   (食べる → 食べた)",
    "う-verb: う, つ, る → った   (買う → 買った)",
    "む, ぶ, ぬ → んだ   (飲む → 飲んだ)",
    "く → いた, ぐ → いだ   (書く → 書いた)",
    "す → した   (話す → 話した)",
    "する → した, 来る → 来た (きた), 行く → 行った",
];
const NAI: &[&str] = &[
    "る-verb: る → ない   (食べる → 食べない)",
    "う-verb: last sound u → a, + ない   (書く → 書かない)",
    "う → わ   (買う → 買わない)",
    "する → しない, 来る → 来ない (こない), ある → ない",
];
const STEM: &[&str] = &[
    "る-verb: drop る   (食べる → 食べ)",
    "う-verb: last sound u → i   (行く → 行き)",
    "する → し, 来る → 来 (き)",
];

/// The rule for `form`, the bracketed part of "Verb［form］" with its struck
/// marks. `None` for a form with nothing to make (［る］).
fn verb_form_rule(form: &str) -> Option<FormRule> {
    Some(match form {
        "て" => &[TE],
        "ている" => &[TE, &["then + いる   (食べて → 食べている)"]],
        "た" => &[TA],
        "たら" => &[TA, &["then + ら   (食べた → 食べたら)"]],
        "stem" => &[STEM],
        "たい" => &[STEM, &["then + たい   (行き → 行きたい)"]],
        "ない" => &[NAI],
        "な\u{0336}い\u{0336}" => &[NAI, &["then drop ない   (書かない → 書か)"]],
        "なくて" => &[NAI, &["then い → くて   (書かない → 書かなくて)"]],
        "なかった" => &[NAI, &["then い → かった   (書かない → 書かなかった)"]],
        "ば" => &[&[
            "Every verb: last sound u → e, + ば   (行く → 行けば, 食べる → 食べれば)",
            "する → すれば, 来る → 来れば (くれば)",
        ]],
        "volitional" | "よう" => &[&[
            "る-verb: る → よう   (食べる → 食べよう)",
            "う-verb: last sound u → o, + う   (行く → 行こう)",
            "する → しよう, 来る → 来よう (こよう)",
        ]],
        "できる" => &[&[
            "る-verb: る → られる   (食べる → 食べられる)",
            "う-verb: last sound u → e, + る   (書く → 書ける)",
            "する → できる, 来る → 来られる (こられる)",
        ]],
        "passive" => &[&[
            "る-verb: る → られる   (食べる → 食べられる)",
            "う-verb: last sound u → a, + れる   (書く → 書かれる)",
            "う → わ   (言う → 言われる)",
            "する → される, 来る → 来られる (こられる)",
        ]],
        "causative" => &[&[
            "る-verb: る → させる   (食べる → 食べさせる)",
            "う-verb: last sound u → a, + せる   (行く → 行かせる)",
            "う → わ   (言う → 言わせる)",
            "する → させる, 来る → 来させる (こさせる)",
        ]],
        _ => return None,
    })
}

/// [`verb_form_rule`] for "［い］Adjective［form］".
fn adjective_form_rule(form: &str) -> Option<FormRule> {
    Some(match form {
        "く" => &[&["い → く   (高い → 高く)", "いい → よく"]],
        "くて" => &[&["い → くて   (高い → 高くて)", "いい → よくて"]],
        "ない" => &[&["い → くない   (高い → 高くない)", "いい → よくない"]],
        "かった" => &[&["い → かった   (高い → 高かった)", "いい → よかった"]],
        "ければ" => &[&["い → ければ   (高い → 高ければ)", "いい → よければ"]],
        _ => return None,
    })
}

/// A formation line in runs, each with the rule of the form it names:
/// "Verb［て］ + いる" gives "Verb［て］" with て's, then " + いる". The runs
/// joined are `line`; the struck marks stay in them.
pub fn form_runs(line: &str) -> Vec<(&str, Option<FormRule>)> {
    type RuleOf = fn(&str) -> Option<FormRule>;
    const WORDS: [(&str, RuleOf); 2] = [
        ("Verb［", verb_form_rule),
        ("［い］Adjective［", adjective_form_rule),
    ];
    let mut out = Vec::new();
    // `line` from the end of the last form, and how far in it the search is.
    let (mut rest, mut from) = (line, 0);
    while let Some((start, word, rule_of)) = WORDS
        .iter()
        .filter_map(|&(word, rule_of)| Some((from + rest.get(from..)?.find(word)?, word, rule_of)))
        .min_by_key(|&(start, ..)| start)
    {
        from = start + word.len();
        let Some((form, _)) = rest.get(from..).and_then(|r| r.split_once('］')) else {
            break;
        };
        let end = from + form.len() + '］'.len_utf8();
        let Some(rule) = rule_of(form) else {
            continue;
        };
        let (Some(before), Some(named), Some(after)) =
            (rest.get(..start), rest.get(start..end), rest.get(end..))
        else {
            break;
        };
        if !before.is_empty() {
            out.push((before, None));
        }
        out.push((named, Some(rule)));
        (rest, from) = (after, 0);
    }
    if !rest.is_empty() {
        out.push((rest, None));
    }
    out
}

/// Splits `ja` at its `{…}` mark: "この本を借り{てもいい}ですか。".
/// `None` unless there is exactly one well-formed mark.
pub fn parse_marked(ja: &str) -> Option<Rich> {
    let (before, rest) = ja.split_once('{')?;
    let (mark, after) = rest.split_once('}')?;
    if mark.is_empty() || [before, mark, after].iter().any(|s| s.contains(['{', '}'])) {
        return None;
    }
    let text = |s: &str| Span::Text { text: s.to_owned() };
    let mut out = Vec::with_capacity(3);
    if !before.is_empty() {
        out.push(text(before));
    }
    out.push(Span::Highlight {
        text: mark.to_owned(),
    });
    if !after.is_empty() {
        out.push(text(after));
    }
    Some(out)
}

impl GrammarEntry {
    /// [`Self::reads`] as reasons, all together.
    pub fn read_reasons(&self) -> deinflect::Reasons {
        self.reads
            .iter()
            .filter_map(|n| deinflect::Reason::from_name(n))
            .fold(deinflect::Reasons::EMPTY, |acc, r| {
                acc.union(deinflect::Reasons::of(&[r]))
            })
    }

    /// What to call the point on screen.
    pub fn name(&self) -> &str {
        name(&self.title, &self.pattern)
    }

    /// Every spelling the entry is found by: the pattern, then its forms.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.pattern.as_str()).chain(self.forms.iter().map(String::as_str))
    }
}

#[cfg(test)]
mod tests {
    use super::{bare_formation, form_runs, struck_runs};

    /// The runs, each with the last line of its rule.
    fn runs(line: &str) -> Vec<(&str, Option<&str>)> {
        form_runs(line)
            .into_iter()
            .map(|(run, rule)| (run, rule.map(|r| *r.last().unwrap().last().unwrap())))
            .collect()
    }

    #[test]
    fn a_named_form_comes_with_its_rule() {
        let ta = "する → した, 来る → 来た (きた), 行く → 行った";
        assert_eq!(
            runs("Verb［た］ + り、Verb［た］ + りする   (食べたり)"),
            [
                ("Verb［た］", Some(ta)),
                (" + り、", None),
                ("Verb［た］", Some(ta)),
                (" + りする   (食べたり)", None),
            ]
        );
        // The struck marks change the rule, and stay for `struck_runs`.
        assert_eq!(
            runs("Verb［な\u{0336}い\u{0336}］ + ずに"),
            [
                (
                    "Verb［な\u{0336}い\u{0336}］",
                    Some("then drop ない   (書かない → 書か)")
                ),
                (" + ずに", None)
            ]
        );
        // The dictionary form needs no rule; the form after it has its own.
        assert_eq!(
            runs("Verb［る］ / ［い］Adjective［く］ + ない"),
            [
                ("Verb［る］ / ", None),
                ("［い］Adjective［く］", Some("いい → よく")),
                (" + ない", None)
            ]
        );
        assert_eq!(runs("Verb［て"), [("Verb［て", None)]);
        assert!(runs("").is_empty());
    }

    #[test]
    fn struck_letters_come_out_as_runs() {
        let runs = |s: &str| struck_runs(s);
        assert_eq!(
            runs("Verb［な̶い̶］ + ずに"),
            [
                ("Verb［".to_owned(), false),
                ("ない".to_owned(), true),
                ("］ + ずに".to_owned(), false)
            ]
        );
        assert_eq!(runs("高い"), [("高い".to_owned(), false)]);
        assert!(runs("").is_empty());
    }

    #[test]
    fn bare_formation_drops_the_example_only() {
        assert_eq!(
            bare_formation("Noun + に行く   (買い物に行く)"),
            "Noun + に行く"
        );
        assert_eq!(bare_formation("Verb［stem］ + たい"), "Verb［stem］ + たい");
        assert_eq!(
            bare_formation("Verb［て］ + (next phrase)"),
            "Verb［て］ + (next phrase)"
        );
        assert_eq!(
            bare_formation("Noun A + や + Noun B (+ など)"),
            "Noun A + や + Noun B (+ など)"
        );
    }
}
