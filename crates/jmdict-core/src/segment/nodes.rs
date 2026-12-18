//! The candidate words at each char: the lattice's nodes.

use deinflect::{Reason, Reasons};
use jmdict_types::{
    ArchivedMisc, ArchivedPartOfSpeech, ArchivedPartOfSpeech as P, ArchivedWordEntry,
};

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
        let mut seen: Vec<Class> = Vec::new();
        // Not for a field's term (the Noh シテ of 仕手): the word isn't kana
        // in everyday writing for it.
        let usually_kana = e.senses.iter().any(|s| {
            s.fields.is_empty()
                && s.misc
                    .iter()
                    .any(|m| matches!(m, ArchivedMisc::UsuallyKana))
        });
        let kana_for_kanji =
            kana && !e.kanji_forms.is_empty() && !usually_kana && form_is_reading(e, form);
        let spelled = e.kanji_forms.iter().any(|k| k.text.as_str() == form)
            || e.reading_forms.iter().any(|r| r.text.as_str() == form);
        let freq = costs.freq(e, form);
        let entry_classes = classes(e);
        let expression = entry_classes.contains(Class::Expression);
        // A phrase JMdict lists whole, kanji and particle (と言う, 雨が降る,
        // 時には): the breakdown would rather show its words, and the
        // grammar layer names the pattern. Kana ones (じゃない, ほうがいい)
        // stay whole.
        // A conjunction too: と言った "and yet" is と|言った to a learner.
        let phrase = (expression || entry_classes.contains(Class::Conjunction))
            && surface.chars().any(japanese_utils::is_kanji)
            && !phrase_particles(surface).is_empty();
        let kanji_expression = surface.starts_with(japanese_utils::is_kanji)
            && expression
            && entry_classes.contains(Class::Verb);
        let base_cost = costs.word + if spelled { 0 } else { costs.kana_mismatch };
        for (rank, s) in e.senses.iter().enumerate() {
            // `vs` (merged with する's own `vs-i`) tags a noun taking する:
            // 破滅 is no verb, so はめった isn't it conjugated as one. Its
            // する forms come through the SuruStem rule.
            let pos = s.pos.iter().filter(|p| {
                !matches!(p, P::VerbSuru) || form.ends_with("する") || form.ends_with("ずる")
            });
            for class in pos.filter_map(ArchivedPartOfSpeech::class) {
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
                    freq * costs.function_freq_percent / 100
                } else {
                    freq
                };
                out.push(Node {
                    len,
                    cost: base_cost
                        + paid_freq
                        + costs.later_sense * (rank.min(3) as i32)
                        + if lone { costs.lone_kana } else { 0 }
                        // Function words are written in kana anyway: the
                        // particle の has 乃 and 之 too.
                        + if kana_for_kanji && content(class) {
                            costs.kana_for_kanji
                        } else {
                            0
                        }
                        + if kana_for_kanji && !reasons.is_empty() && content(class) {
                            costs.conjugated_kana
                        } else {
                            0
                        }
                        + if class == Class::Expression { costs.expression } else { 0 }
                        + if phrase { costs.phrase } else { 0 },
                    class,
                    entry: Some(e),
                    base: form.to_owned(),
                    reasons,
                    particle_head: particle_head && content(class) && freq > 0,
                    kana_head: particle_head
                        && content(class)
                        && class != Class::Expression
                        && kana_for_kanji,
                    kanji_expression,
                    phrase,
                    freq: paid_freq,
                });
            }
        }
    }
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

/// Every candidate word at the start of `run`, the rest of a run of word
/// chars.
pub(super) fn candidates(
    costs: &Costs,
    run: &[char],
    walk: &mut FstWalk,
    deinflector: &mut deinflect::Deinflector,
) -> Vec<Node> {
    let window: String = run.iter().take(MAX_WORD_CHARS).collect();
    // Byte offset past each prefix of the window, by its length in chars.
    let ends: Vec<usize> = window
        .char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    walk.walk(&window);
    let mut out = Vec::new();
    // `surface` + る for the conjugated-stem reading, one buffer for all.
    let mut stem_form = String::new();
    for (i, &byte_end) in ends.iter().enumerate().rev() {
        let len = i + 1;
        let Some(surface) = window.get(..byte_end) else {
            continue;
        };
        // A godan verb's a-row stem stands alone before ざる (書か|ざるを得
        // ない): the stem of its ん negative.
        let before_zaru = run.get(len..).is_some_and(|r| r.starts_with(&['ざ', 'る']));
        // A common noun spelled the same in kana (とき as 時, not 解く's
        // stem) is likelier still than its kana costs it.
        let kana_noun = || {
            surface.chars().all(japanese_utils::is_kana)
                && walk
                    .get(&window, surface)
                    .and_then(get_entry_group)
                    .is_some_and(|indices| {
                        indices.iter().filter_map(|&i| get_entry(i)).any(|e| {
                            classes(e).contains(Class::Noun)
                                && (costs.freq(e, surface) == 0
                                    || e.kanji_forms
                                        .iter()
                                        .any(|k| costs.freq(e, k.text.as_str()) == 0))
                        })
                    })
        };
        // Worked out for the first extra form read, if any.
        let mut kana_noun_cost: Option<i32> = None;
        let mut forms = extra_forms(surface, |n| walk.reaches(n));
        if before_zaru {
            forms.extend(
                extra_forms(&format!("{surface}ん"), |_| true)
                    .into_iter()
                    .filter(|f| !f.ichidan),
            );
        }
        // An ichidan verb's ん before の, な, だ or じ is its る said short
        // (食べんの, 見んな, 食べんじゃない), not its negative.
        let short_ru = surface.ends_with('ん')
            && run
                .get(len)
                .is_some_and(|c| matches!(c, 'の' | 'な' | 'だ' | 'じ'));
        for extra in forms {
            if short_ru && extra.ichidan && extra.reasons == Reasons::of(&[Reason::Negative]) {
                continue;
            }
            let Some(entries) = walk
                .get(&window, &extra.form)
                .and_then(|g| group_entries(g, &extra.form))
            else {
                continue;
            };
            let entries = entries.filter(|e| extra.fits(e));
            let from = out.len();
            push_nodes(
                costs,
                &mut out,
                entries,
                surface,
                len,
                &extra.form,
                extra.reasons,
            );
            if out.len() > from {
                let extra = *kana_noun_cost.get_or_insert_with(|| {
                    costs.extra_form + if kana_noun() { costs.kana_for_kanji } else { 0 }
                });
                for n in out.get_mut(from..).into_iter().flatten() {
                    n.cost += extra;
                }
            }
        }
        if walk.reaches(byte_end) || deinflect::can_deinflect(surface) {
            for (form, reasons) in deinflector.run_with_reasons(surface) {
                let Some(entries) = walk.get(&window, form).and_then(|g| group_entries(g, form))
                else {
                    continue;
                };
                push_nodes(costs, &mut out, entries, surface, len, form, reasons);
            }
        }
        // The stem of a conjugated verb, which conjugates like an ichidan
        // one: 言われ (言われる, 言う's passive), 食べさせ. Written Japanese
        // ends clauses on it (…とも言われ、).
        // After the plain readings, which win for the same entry (止まれ is
        // 止まる's imperative before the stem of its potential), and only
        // the forms that make such a verb.
        // Such a stem ends on an e-row kana (言われ, 書け, 食べさせ), or is
        // でき (する's potential): skip the deinflection for any other.
        if !surface.chars().next_back().is_some_and(|c| {
            matches!(
                c,
                'え' | 'け'
                    | 'げ'
                    | 'せ'
                    | 'ぜ'
                    | 'て'
                    | 'で'
                    | 'ね'
                    | 'へ'
                    | 'べ'
                    | 'ぺ'
                    | 'め'
                    | 'れ'
                    | 'き'
            )
        }) {
            continue;
        }
        let masu = Reasons::of(&[Reason::MasuStem]);
        let ichidan_like = Reasons::of(&[Reason::Passive, Reason::Potential, Reason::Causative]);
        stem_form.clear();
        stem_form.push_str(surface);
        stem_form.push('る');
        for (form, reasons) in deinflector.run_with_reasons(&stem_form) {
            if form == stem_form || reasons.is_empty() || !ichidan_like.contains_all(reasons) {
                continue;
            }
            let Some(entries) = walk.get(&window, form).and_then(|g| group_entries(g, form)) else {
                continue;
            };
            let from = out.len();
            push_nodes(
                costs,
                &mut out,
                entries,
                surface,
                len,
                form,
                reasons.union(masu),
            );
            for n in out.get_mut(from..).into_iter().flatten() {
                n.cost += costs.extra_form;
            }
        }
    }
    // A potential shadowed by a verb of its own spelled the same, no more
    // than `shadowed_potential` likelier: it loses to that verb, and only
    // to it (おもえない, kana for 思える, stays 思う's).
    // Only potentials change here, and only other readings are read: by
    // index, so `out` is read while one of its nodes changes.
    for i in 0..out.len() {
        let Some(n) = out.get(i) else { continue };
        if n.class != Class::Verb || !n.reasons.contains(Reason::Potential) {
            continue;
        }
        let (len, cost) = (n.len, n.cost);
        let own = out
            .iter()
            .filter(|o| {
                o.len == len
                    && o.class == Class::Verb
                    && o.entry.is_some()
                    && !o.reasons.contains(Reason::Potential)
            })
            .map(|o| o.cost)
            .min();
        if let Some(own) = own
            && own >= cost
            && own - cost < costs.shadowed_potential
            && let Some(n) = out.get_mut(i)
        {
            n.cost = own + 1;
        }
    }
    // Text no word covers still has to be read: one char, or a whole
    // katakana run as one unknown word.
    let katakana = run
        .iter()
        .take_while(|&&c| japanese_utils::is_katakana(c))
        .count();
    if katakana > 1 && !out.iter().any(|n| n.len == katakana) {
        out.push(unknown(run, katakana, costs.unknown_katakana));
    }
    // 2 to 4 kanji no word covers before an honorific: a name (田中さん).
    const HONORIFICS: [&str; 8] = ["さん", "さま", "くん", "ちゃん", "様", "君", "氏", "先生"];
    for len in 2..=4 {
        if !run
            .get(..len)
            .is_some_and(|r| r.iter().all(|&c| japanese_utils::is_kanji(c)))
        {
            break;
        }
        let rest: String = run.iter().skip(len).take(3).collect();
        // Past two kanji, not when a common word of two or more opens it
        // (午後|田中さん); one kanji can't tell 夜|加藤 from 加奈子.
        let common_head = len > 2
            && out
                .iter()
                .any(|n| (2..len).contains(&n.len) && n.entry.is_some() && n.cost <= costs.word);
        if HONORIFICS.iter().any(|h| rest.starts_with(h))
            && !common_head
            && !out.iter().any(|n| n.len == len)
        {
            out.push(unknown(run, len, costs.unknown_name));
        }
    }
    out.push(unknown(run, 1, costs.unknown_char));
    out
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
        let run_len = rest.iter().take_while(|&&c| wordy(c)).count();
        let run = rest.get(..run_len).unwrap_or_default();
        let mut here = candidates(costs, run, &mut walk, &mut deinflector);
        mid_imperative(costs, &mut here, rest);
        nodes.push(here);
    }
    nodes
}
