//! The candidate words at each char: the lattice's nodes.

use deinflect::{Reason, Reasons};
use jmdict_types::{ArchivedPartOfSpeech, ArchivedPartOfSpeech as P, ArchivedWordEntry};

use crate::dictionary::{FstWalk, get_entry, get_entry_group};
use crate::lookup::spelling_place;

use super::*;

/// One candidate word of the lattice.
pub(super) struct Node {
    pub(super) len: usize,
    pub(super) cost: i32,
    pub(super) class: Class,
    pub(super) entry: Option<&'static ArchivedWordEntry>,
    pub(super) base: String,
    pub(super) reasons: Reasons,
    /// A kana content word whose first kana is a particle's (はどう).
    pub(super) particle_head: bool,
    /// The same for a word written in kana that takes kanji, whatever its
    /// frequency: after a noun or な adjective, に and で are its own
    /// (になった is the expression になる, or に|なった; not 担う).
    pub(super) kana_head: bool,
    /// A verb expression that opens on a kanji word (拠点とする, 姿を消す):
    /// after a noun it joins it as that word would, so it pays
    /// [`Costs::noun_noun`] too, and 貿易|拠点として isn't cheaper than
    /// 貿易|拠点|として. Not one that stays a noun (年ぶり, after digits).
    pub(super) kanji_expression: bool,
    /// See [`Word::phrase`].
    pub(super) phrase: bool,
    /// The frequency cost the node pays (0 for text no word covers): a
    /// feature of [`learned`].
    pub(super) freq: i32,
}

/// The entries spelled `form`, in JMdict order but for the ones it is a
/// common headword of first ([`spelling_place`]): of two equally likely
/// nodes the first is read, and 本 is ほん's headword, もと's second
/// spelling.
pub(super) fn group_entries(
    group: u64,
    form: &str,
) -> Option<impl Iterator<Item = &'static ArchivedWordEntry>> {
    let indices = get_entry_group(group)?;
    // Only a kanji spelling has an order to set ([`spelling_place`]).
    let sort = indices.len() >= 2 && form.chars().any(japanese_utils::is_kanji);
    let one = (!sort).then(|| indices.iter().filter_map(|&i| get_entry(i)));
    let many = sort.then(|| {
        let mut entries: Vec<_> = indices.iter().filter_map(|&i| get_entry(i)).collect();
        entries.sort_by_key(|e| spelling_place(e, form));
        entries
    });
    Some(one.into_iter().flatten().chain(many.into_iter().flatten()))
}

/// The candidates for one dictionary form of `surface`, one per class its
/// senses have.
pub(super) fn push_nodes(
    costs: &Costs,
    out: &mut Vec<Node>,
    entries: impl IntoIterator<Item = &'static ArchivedWordEntry>,
    surface: &str,
    len: usize,
    form: &str,
    reasons: Reasons,
) {
    let kana = surface.chars().all(japanese_utils::is_kana);
    let lone_kana = kana && len == 1;
    let particle_head = kana
        && len >= 2
        && surface.starts_with(['は', 'が', 'を', 'に', 'で', 'と', 'も', 'へ', 'の']);
    for e in entries {
        // A form already read for this entry by a less conjugated path.
        if out
            .iter()
            .any(|n| n.len == len && n.entry.is_some_and(|x| std::ptr::eq(x, e)))
        {
            continue;
        }
        let read = EntryReading::new(costs, e, surface, form, kana);
        let mut seen: Vec<Class> = Vec::new();
        for (rank, class) in sense_classes(e, form) {
            if seen.contains(&class)
                || (!reasons.is_empty() && !conjugates(class, e, reasons, form, surface))
            {
                continue;
            }
            seen.push(class);
            let lone = lone_kana
                && !matches!(
                    class,
                    Class::Particle | Class::Auxiliary | Class::Suffix | Class::Prefix
                );
            let function = len == 1 && matches!(class, Class::Particle | Class::Auxiliary);
            let paid_freq = if function {
                read.freq * costs.function_freq_percent / 100
            } else {
                read.freq
            };
            out.push(Node {
                len,
                cost: read.cost(costs, class, rank, paid_freq, lone, !reasons.is_empty()),
                class,
                entry: Some(e),
                base: form.to_owned(),
                reasons,
                particle_head: particle_head && content(class) && read.freq > 0,
                kana_head: particle_head
                    && content(class)
                    && class != Class::Expression
                    && read.kana_for_kanji,
                kanji_expression: read.kanji_expression,
                phrase: read.phrase,
                freq: paid_freq,
            });
        }
    }
}

/// Each class `e`'s senses have, with the sense's rank. `vs` (merged with
/// する's own `vs-i`) tags a noun taking する: 破滅 is no verb, so はめった
/// isn't it conjugated as one; its する forms come through the SuruStem
/// rule.
fn sense_classes<'e>(
    e: &'e ArchivedWordEntry,
    form: &'e str,
) -> impl Iterator<Item = (usize, Class)> + 'e {
    e.senses.iter().enumerate().flat_map(move |(rank, s)| {
        s.pos
            .iter()
            .filter(move |p| {
                !matches!(p, P::VerbSuru) || form.ends_with("する") || form.ends_with("ずる")
            })
            .filter_map(ArchivedPartOfSpeech::class)
            .map(move |class| (rank, class))
    })
}

/// What a node reads off its entry and spelling, the same for each class
/// it takes.
struct EntryReading {
    /// Kana text read as a word usually written in kanji: は as 歯.
    kana_for_kanji: bool,
    /// `form` is one of the entry's spellings, not found by folded kana.
    spelled: bool,
    /// The frequency cost of `form`.
    freq: i32,
    /// See [`Node::phrase`].
    phrase: bool,
    /// See [`Node::kanji_expression`].
    kanji_expression: bool,
    /// Every sense is archaic: で候, not です.
    archaic: bool,
    /// A kanji word and a katakana one listed whole (新型インフルエンザ):
    /// see [`mixed_compound`].
    mixed_compound: bool,
}

impl EntryReading {
    fn new(costs: &Costs, e: &ArchivedWordEntry, surface: &str, form: &str, kana: bool) -> Self {
        let entry_classes = classes(e);
        let expression = entry_classes.contains(Class::Expression);
        Self {
            kana_for_kanji: kana
                && !e.kanji_forms.is_empty()
                && !usually_kana(e)
                && form_is_reading(e, form),
            spelled: spelled(e, form),
            freq: costs.freq(e, form),
            // A phrase JMdict lists whole, kanji and particle (と言う, 雨が降る,
            // 時には): the breakdown would rather show its words, and the
            // grammar layer names the pattern. Kana ones (じゃない, ほうがいい)
            // stay whole.
            // A conjunction too: と言った "and yet" is と|言った to a learner.
            phrase: (expression || entry_classes.contains(Class::Conjunction))
                && surface.chars().any(japanese_utils::is_kanji)
                && !phrase_particles(surface).is_empty(),
            kanji_expression: surface.starts_with(japanese_utils::is_kanji)
                && expression
                && entry_classes.contains(Class::Verb),
            mixed_compound: entry_classes.contains(Class::Noun) && mixed_compound(surface),
            archaic: e.senses.iter().all(|s| {
                s.misc
                    .iter()
                    .any(|m| matches!(m, jmdict_types::ArchivedMisc::Archaic))
            }),
        }
    }

    /// The cost of reading the entry as `class`, from its sense of `rank`,
    /// paying `paid_freq` for its frequency; `lone` for a lone kana that
    /// isn't a function word, `conjugated` for a form of it.
    fn cost(
        &self,
        costs: &Costs,
        class: Class,
        rank: usize,
        paid_freq: i32,
        lone: bool,
        conjugated: bool,
    ) -> i32 {
        // Function words are written in kana anyway: the particle の has
        // 乃 and 之 too.
        let kana_for_kanji = self.kana_for_kanji && content(class);
        costs.word
            + paid_freq
            + costs.later_sense * (rank.min(3) as i32)
            + pay(!self.spelled, costs.kana_mismatch)
            + pay(lone, costs.lone_kana)
            + pay(kana_for_kanji, costs.kana_for_kanji)
            + pay(self.archaic, costs.archaic)
            + pay(self.mixed_compound, costs.mixed_compound)
            + pay(kana_for_kanji && conjugated, costs.conjugated_kana)
            + pay(class == Class::Expression, costs.expression)
            + pay(self.phrase, costs.phrase)
    }
}

/// `cost` when `yes`, else nothing.
fn pay(yes: bool, cost: i32) -> i32 {
    if yes { cost } else { 0 }
}

/// A word with a meaning of its own, as opposed to a function word.
pub(super) fn content(class: Class) -> bool {
    matches!(
        class,
        Class::Noun
            | Class::NaAdjective
            | Class::Verb
            | Class::Adjective
            | Class::Adverb
            | Class::Prefix
            | Class::Suffix
            | Class::Expression
    )
}

/// Adds [`Costs::mid_imperative`] to the imperatives among `nodes` that
/// don't end their sentence: `rest` is the text from where they start.
/// An imperative ends it, or comes before と, って, よ, な, ね, ぞ (止まれと,
/// 来いよ); 実行され、 is 実行 + される's stem, not さる's imperative.
pub(super) fn mid_imperative(costs: &Costs, nodes: &mut [Node], rest: &[char]) {
    for n in nodes {
        if !n.reasons.contains(Reason::Imperative) {
            continue;
        }
        let ends = rest
            .get(n.len)
            .is_none_or(|c| "。！？!?」』）)\n…".contains(*c) || "とっよなねぞや".contains(*c));
        if !ends {
            n.cost += costs.mid_imperative;
        }
    }
}

/// The verbs a て form leans on, in kana: right after it, they are those
/// verbs, not kana for another word (して|み|たい is みる's stem, not 未).
const TE_HELPERS: [&str; 10] = [
    "みる",
    "おく",
    "しまう",
    "いる",
    "おる",
    "ある",
    "あげる",
    "くれる",
    "もらう",
    "やる",
];

/// Reads `nodes`, which start right after a て or で, as what follows a
/// て form: a helper verb ([`TE_HELPERS`]) costs a plain word (its stem a
/// plain extra form), and みたい "like" pays [`Costs::mitai_after_te`] (して
/// |みたい is みる + たい).
fn after_te(costs: &Costs, nodes: &mut [Node]) {
    for n in nodes {
        if n.base == "みたい" && n.reasons.is_empty() {
            n.cost += costs.mitai_after_te;
        } else if TE_HELPERS.contains(&n.base.as_str())
            && matches!(n.class, Class::Verb | Class::Auxiliary)
        {
            let stem = n.reasons.contains(Reason::MasuStem);
            n.cost = n
                .cost
                .min(costs.word + if stem { costs.extra_form } else { 0 });
        }
    }
}

/// Reads `nodes`, which start right after `before`, a と or に, as what
/// goes with it: なる's stem costs a plain word (秋晴れと|なり, not 形
/// "shape"), and after に, たいして is にたいして's, so 大して "not very"
/// pays for its kana again (not after と: 昔と|たいして変わらない).
fn after_to_ni(costs: &Costs, before: char, nodes: &mut [Node]) {
    for n in nodes {
        if before == 'に' && n.base == "たいして" && n.class == Class::Adverb {
            n.cost += costs.kana_for_kanji;
        }
        if ["なる", "成る"].contains(&n.base.as_str())
            && n.class == Class::Verb
            && n.reasons == Reasons::of(&[Reason::MasuStem])
        {
            n.cost = n.cost.min(costs.word);
        }
    }
}

/// The first `len` chars of `run` as a word no entry covers.
pub(super) fn unknown(run: &[char], len: usize, cost: i32) -> Node {
    Node {
        len,
        cost,
        class: Class::Unknown,
        entry: None,
        base: run.iter().take(len).collect(),
        reasons: Reasons::EMPTY,
        particle_head: false,
        kana_head: false,
        kanji_expression: false,
        phrase: false,
        freq: 0,
    }
}

/// The candidates at each char of `chars`; none where no word can start.
pub(super) fn lattice_nodes(chars: &[char], costs: &Costs) -> Vec<Vec<Node>> {
    let mut walk = FstWalk::default();
    let mut deinflector = deinflect::Deinflector::default();
    let mut nodes: Vec<Vec<Node>> = Vec::with_capacity(chars.len());
    for (at, &c) in chars.iter().enumerate() {
        let rest = chars.get(at..).unwrap_or_default();
        if !wordy(c) {
            nodes.push(Vec::new());
            continue;
        }
        let run = word_run(rest);
        let mut here = candidates(costs, run, &mut walk, &mut deinflector);
        here.retain(|n| !runs_on(rest, n.len));
        if let Some(&before) = at.checked_sub(1).and_then(|p| chars.get(p)) {
            verb_stems(&mut here, before, rest);
            if "てで".contains(before) {
                kure_asks(&mut here, rest);
            }
            if reports_a_past(before, rest) {
                here.retain(|n| n.len != 3);
            }
        }
        here.retain(|n| !(n.reasons.contains(Reason::Past) && wants_to(rest, n.len)));
        if carries_out(chars.get(..at).unwrap_or_default(), rest) {
            here.retain(|n| n.base != "行く");
        }
        mid_imperative(costs, &mut here, rest);
        if at > 0 && chars.get(at - 1).is_some_and(|c| matches!(c, 'て' | 'で')) {
            after_te(costs, &mut here);
        }
        if let Some(&before @ ('と' | 'に')) = at.checked_sub(1).and_then(|i| chars.get(i)) {
            after_to_ni(costs, before, &mut here);
        }
        // After a verb's stem (み|たい, 食べ|ない): an i- or e-row kana.
        if at > 0
            && chars
                .get(at - 1)
                .is_some_and(|c| "いきぎしじちにびみりえけげせぜてでねべめれ".contains(*c))
        {
            super::candidates::shade_nouns_after_stem(costs, run, &mut here);
        }
        nodes.push(here);
    }
    nodes
}

/// Whether the first `len` chars of `rest`, read as one word, run into
/// what follows a word that ends inside them:
/// - もっと|って言われた, やっと|って感じ: not 持っとって, やっとって, which
///   aren't said;
/// - 雨だ|そうで, 雨だ|そうだ: not 出す's だそう (but 声をだそうではないか);
/// - 行くの|では|遅い: not the のでは that asks.
fn runs_on(rest: &[char], len: usize) -> bool {
    let (Some(word), Some(next)) = (rest.get(..len), rest.get(len..)) else {
        return false;
    };
    match word {
        ['も' | 'や', 'っ', 'と', 'っ', 'て'] => matches!(
            next,
            ['言' | '思', ..] | ['い', 'う' | 'っ' | 'わ', ..] | ['感', 'じ', ..]
        ),
        // The expression "isn't it?" ends its clause or goes on to ない:
        // 行く|の|では|遅い.
        ['の', 'で', 'は'] => next
            .first()
            .is_some_and(|&c| wordy(c) && !matches!(c, 'な' | 'あ' | 'と' | 'っ')),
        ['だ', 'そ', 'う'] => {
            matches!(next, ['だ' | 'で', ..]) && !matches!(next, ['で', 'は', ..])
        }
        _ => false,
    }
}

/// The くれ of 聞いて|くれ is くれる's command, spelled as its ます-stem;
/// the stem itself links to what a comma sets off (教えて|くれ、…).
fn kure_asks(here: &mut [Node], rest: &[char]) {
    let comma = rest.get(2).is_some_and(|c| "、,，".contains(*c));
    if !rest.starts_with(&['く', 'れ']) || comma {
        return;
    }
    let stem = Reasons::of(&[Reason::MasuStem]);
    for n in here {
        if n.len == 2 && n.base == "くれる" && n.reasons == stem {
            n.reasons = Reasons::of(&[Reason::Imperative]);
        }
    }
}

/// Whether the たって that opens `rest` after a て is た and って, a quote:
/// 間違ってた|って|言う, not たって "even if" (生きてたって無駄だ).
fn reports_a_past(before: char, rest: &[char]) -> bool {
    const REPORTS: [&str; 6] = ["言", "思", "聞", "認", "こと", "どうして"];
    "てで".contains(before)
        && rest.strip_prefix(&['た', 'っ', 'て']).is_some_and(|next| {
            REPORTS
                .iter()
                .any(|r| r.chars().eq(next.iter().copied().take(r.chars().count())))
        })
}

/// Whether the た that ends the first `len` chars of `rest` opens たがる:
/// 見|たがっている, not 見た and がる.
fn wants_to(rest: &[char], len: usize) -> bool {
    rest.get(..len).is_some_and(|w| w.ends_with(&['た']))
        && matches!(
            rest.get(len..),
            Some(['が', 'る', ..] | ['が', 'っ', 'て' | 'た', ..] | ['が', 'ら', 'な' | 'れ', ..])
        )
}

/// Whether the 行っ that opens `rest` is 行う "to carry out", not 行く: it
/// has an object (調査を|行った), and not a way to go along (道を|行った,
/// 先を|行って, 部屋の中を|行ったり|来たり).
///
/// UD Japanese GSD has 行う in all 46; Tanaka 行く in 20 of 54, 19 of them a
/// way.
fn carries_out(before: &[char], rest: &[char]) -> bool {
    const BACK_AND_FORTH: [&str; 3] = ["行ったり来", "行ったりき", "行ったり戻"];
    const WAYS: [&str; 14] = [
        "廊下",
        "階段",
        "先端",
        "道",
        "路",
        "街",
        "坂",
        "橋",
        "先",
        "中",
        "通り",
        "距離",
        "コース",
        "ホーム",
    ];
    let Some((object, ['を'])) = before.split_last_chunk::<1>() else {
        return false;
    };
    rest.starts_with(&['行', 'っ'])
        && !BACK_AND_FORTH
            .iter()
            .any(|b| b.chars().eq(rest.iter().copied().take(5)))
        && !WAYS.iter().any(|way| {
            let mut way = way.chars().rev();
            let mut object = object.iter().rev();
            way.all(|c| object.next() == Some(&c))
        })
}

/// Drops the noun readings of a verb's stem that links two clauses:
/// - 支援を|受け、 and 店に|入り、: not the nouns 受け "popularity" and 入り
///   "entrance";
/// - 機会が|あり、 and メニューも|あり|定期的: not 蟻 "ant" nor 在り, which
///   ありが, ありの may be.
fn verb_stems(here: &mut Vec<Node>, before: char, rest: &[char]) {
    let is_stem =
        |n: &Node| n.class == Class::Verb && n.reasons == Reasons::of(&[Reason::MasuStem]);
    let links = |len: usize| {
        let next = rest.get(len);
        let ari = rest.starts_with(&['あ', 'り'])
            && len == 2
            && "がもにはで".contains(before)
            && next.is_none_or(|&c| !"がをはのにもとで".contains(c));
        ari || ("をに".contains(before) && next.is_some_and(|&c| "、,，".contains(c)))
    };
    // One length at most: a comma ends the word.
    let Some(len) = here
        .iter()
        .find(|n| is_stem(n) && links(n.len))
        .map(|n| n.len)
    else {
        return;
    };
    here.retain(|n| {
        n.len != len
            || is_stem(n)
            // 在り is a verb of its own to JMdict, listed in あり.
            || !(matches!(n.class, Class::Noun | Class::NaAdjective | Class::Interjection)
                || (n.class == Class::Verb && n.reasons.is_empty()))
    });
}

/// Whether `surface` is a kanji word then a katakana one, each a word of
/// its own (新型|インフルエンザ, 小型|トラック): the learner reads them
/// apart, and 型 is a grammar point.
fn mixed_compound(surface: &str) -> bool {
    let chars: Vec<char> = surface.chars().collect();
    let Some(cut) = chars.windows(2).position(
        |w| matches!(w, [a, b] if japanese_utils::is_kanji(*a) && japanese_utils::is_katakana(*b)),
    ) else {
        return false;
    };
    let (head, tail) = chars.split_at(cut + 1);
    let word = |cs: &[char]| !crate::lookup(&cs.iter().collect::<String>()).is_empty();
    head.iter().all(|&c| japanese_utils::is_kanji(c))
        && tail.iter().all(|&c| japanese_utils::is_katakana(c))
        && word(head)
        && word(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_te_a_kana_helper_is_that_verb() {
        crate::tests::ensure_test_dict();
        let costs = Costs::default();
        let chars: Vec<char> = "食べてみたい".chars().collect();
        let nodes = lattice_nodes(&chars, &costs);
        // み is みる's stem at a plain extra form's cost.
        let mi = nodes[3]
            .iter()
            .find(|n| n.len == 1 && n.base == "みる")
            .unwrap();
        assert_eq!(mi.cost, costs.word + costs.extra_form);
        // After that stem, たい the noun pays kana_noun; opening a
        // sentence (たいを釣った) it doesn't.
        let fish = |nodes: &[Vec<Node>], at: usize| {
            nodes[at]
                .iter()
                .find(|n| n.len == 2 && n.class == Class::Noun)
                .unwrap()
                .cost
        };
        let alone = lattice_nodes(&['た', 'い'], &costs);
        assert_eq!(fish(&nodes, 4) - fish(&alone, 0), costs.kana_noun);
    }

    #[test]
    fn a_word_doesnt_run_into_what_reports_it() {
        let quoted = |s: &str, len: usize| runs_on(&s.chars().collect::<Vec<_>>(), len);
        assert!(quoted("もっとって言われた", 5));
        assert!(quoted("やっとって感じだ", 5));
        assert!(!quoted("やっとってください", 5));
        assert!(!quoted("もっとって言われた", 3));
        assert!(quoted("だそうで、", 3) && quoted("だそうです", 3));
        assert!(!quoted("だそうではないか", 3) && !quoted("だそうと", 3));
    }

    #[test]
    fn a_ta_goes_with_what_follows_it() {
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert!(reports_a_past('て', &chars("たって言うの")));
        assert!(!reports_a_past('て', &chars("たって無駄だ")));
        assert!(!reports_a_past('べ', &chars("たって言う")));
        assert!(wants_to(&chars("見たがっている"), 2) && wants_to(&chars("出たがらない"), 2));
        // 見たが、, 見た|がっかり: the past.
        assert!(!wants_to(&chars("見たが、"), 2) && !wants_to(&chars("見たがっかりだ"), 2));
    }

    #[test]
    fn kure_after_te_is_a_command() {
        let reasons = |rest: &str| {
            let mut here = vec![Node {
                class: Class::Verb,
                base: "くれる".into(),
                reasons: Reasons::of(&[Reason::MasuStem]),
                ..unknown(&['く', 'れ'], 2, 0)
            }];
            kure_asks(&mut here, &rest.chars().collect::<Vec<_>>());
            here[0].reasons
        };
        assert_eq!(reasons("くれ。"), Reasons::of(&[Reason::Imperative]));
        assert_eq!(reasons("くれ、それで"), Reasons::of(&[Reason::MasuStem]));
    }

    #[test]
    fn with_an_object_itta_is_okonau() {
        let okonau = |s: &str| {
            let chars: Vec<char> = s.chars().collect();
            let at = chars.iter().position(|&c| c == '行').unwrap();
            carries_out(&chars[..at], &chars[at..])
        };
        assert!(okonau("調査を行った") && okonau("デモを行っている"));
        assert!(!okonau("左の道を行った") && !okonau("ホームを行ったり"));
        assert!(!okonau("ずっと先を行っていた") && !okonau("廊下を行ったり来たり"));
        // Nor without its object, or where the kana tell: 行く, 行う.
        assert!(!okonau("学校に行った") && !okonau("行った"));
        assert!(!okonau("調査を行う"));
    }

    #[test]
    fn a_stem_that_links_clauses_is_the_verb() {
        let node = |class, reasons: &[Reason]| Node {
            class,
            reasons: Reasons::of(reasons),
            ..unknown(&['受', 'け'], 2, 0)
        };
        let noun = || node(Class::Noun, &[]);
        let stem = || node(Class::Verb, &[Reason::MasuStem]);
        // How many of the readings are left, the stem last.
        let left = |before: char, rest: &str, mut here: Vec<Node>| {
            verb_stems(&mut here, before, &rest.chars().collect::<Vec<_>>());
            here.len()
        };
        assert_eq!(left('を', "受け、また", vec![noun(), stem()]), 1);
        // 受けがいい, and a noun no verb spells.
        assert_eq!(left('の', "受け、また", vec![noun(), stem()]), 2);
        assert_eq!(left('を', "受けと", vec![noun(), stem()]), 2);
        assert_eq!(left('に', "受け、また", vec![noun()]), 1);
        assert_eq!(left('が', "あり、また", vec![noun(), stem()]), 1);
        assert_eq!(left('も', "あり定期的", vec![noun(), stem()]), 1);
        // 在り, a verb JMdict lists in that form.
        assert_eq!(
            left('が', "あり、また", vec![node(Class::Verb, &[]), stem()]),
            1
        );
        // 巣にありがいる: an ant.
        assert_eq!(left('に', "ありがいる", vec![noun(), stem()]), 2);
    }

    #[test]
    fn taishite_is_the_adverb_but_after_ni() {
        crate::tests::ensure_test_dict();
        let costs = Costs::default();
        let cost = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            let at = chars.len() - 4;
            let nodes = lattice_nodes(&chars, &costs);
            nodes[at]
                .iter()
                .find(|n| n.len == 4 && n.class == Class::Adverb)
                .unwrap()
                .cost
        };
        assert_eq!(cost("たいして"), cost("とたいして"));
        assert_eq!(cost("にたいして"), cost("たいして") + costs.kana_for_kanji);
    }

    #[test]
    fn a_suru_nouns_vs_isnt_a_verb_of_its_own() {
        let ruin = test_entry("破滅");
        let classes: Vec<Class> = sense_classes(ruin, "破滅").map(|(_, c)| c).collect();
        assert_eq!(classes, [Class::Noun]);
    }

    #[test]
    fn kana_for_a_kanji_word_pays_for_it() {
        let costs = Costs::default();
        let book = test_entry("本");
        let kana = EntryReading::new(&costs, book, "ほん", "ほん", true);
        let kanji = EntryReading::new(&costs, book, "本", "本", false);
        assert!(kana.kana_for_kanji && !kanji.kana_for_kanji);
        assert!(kana.spelled && kanji.spelled && !kanji.phrase);
        let cost = |r: &EntryReading, class| r.cost(&costs, class, 0, 0, false, false);
        assert_eq!(cost(&kanji, Class::Noun), costs.word);
        assert_eq!(cost(&kana, Class::Noun), costs.word + costs.kana_for_kanji);
        // A function word is written in kana anyway.
        assert_eq!(cost(&kana, Class::Particle), costs.word);
        // A later sense, and a lone kana.
        assert_eq!(
            kanji.cost(&costs, Class::Noun, 5, 0, true, false),
            costs.word + 3 * costs.later_sense + costs.lone_kana
        );
    }

    #[test]
    fn an_entry_is_read_once_per_length() {
        let costs = Costs::default();
        let book = test_entry("本");
        let mut out = Vec::new();
        push_nodes(&costs, &mut out, [book], "本", 1, "本", Reasons::EMPTY);
        push_nodes(&costs, &mut out, [book], "本", 1, "本", Reasons::EMPTY);
        assert_eq!(out.len(), 1);
        assert_eq!(
            (out[0].class, out[0].cost),
            (Class::Noun, costs.word + costs.no_freq)
        );
    }

    #[test]
    fn an_imperative_mid_sentence_pays() {
        let costs = Costs::default();
        let rest: Vec<char> = "止まれ本".chars().collect();
        let node = |len| Node {
            reasons: Reasons::of(&[Reason::Imperative]),
            ..unknown(&rest, len, 0)
        };
        let mut nodes = [node(3), node(4)];
        mid_imperative(&costs, &mut nodes, &rest);
        assert_eq!((nodes[0].cost, nodes[1].cost), (costs.mid_imperative, 0));
        assert_eq!((pay(true, 7), pay(false, 7)), (7, 0));
    }
}
