//! Every candidate word at one char: the dictionary forms its prefixes
//! read as, plain, deinflected or as forms only the lattice reads, and
//! the unknown words that cover what no entry does.

use deinflect::{Deinflector, Reason, Reasons};
use jmdict_types::{ArchivedPartOfSpeech as P, ArchivedWordEntry};

use crate::dictionary::{FstWalk, get_entry, get_entry_group};

use super::*;

/// Every candidate word at the start of `run`, the rest of a run of word
/// chars.
pub(super) fn candidates(
    costs: &Costs,
    run: &[char],
    walk: &mut FstWalk,
    deinflector: &mut Deinflector,
) -> Vec<Node> {
    let text: String = run.iter().take(MAX_WORD_CHARS).collect();
    walk.walk(&text);
    let window = Window {
        costs,
        run,
        text,
        walk,
    };
    let mut out = Vec::new();
    // `surface` + る for the conjugated-stem reading, one buffer for all.
    let mut stem_form = String::new();
    // Each prefix of the window, longest first: its length in chars, its
    // last char and that char's byte offset.
    let lens = (1..=window.text.chars().count()).rev();
    for (len, (at, last)) in lens.zip(window.text.char_indices().rev()) {
        let byte_end = at + last.len_utf8();
        let Some(surface) = window.text.get(..byte_end) else {
            continue;
        };
        window.extra_form_nodes(surface, len, &mut out);
        if window.walk.reaches(byte_end) || deinflect::can_deinflect(surface) {
            window.deinflected_nodes(deinflector, surface, len, &mut out);
        }
        // After the plain readings, which win for the same entry (止まれ is
        // 止まる's imperative before the stem of its potential).
        if ends_verb_stem(last) {
            window.stem_nodes(deinflector, &mut stem_form, surface, len, &mut out);
        }
        window.contracted_te_nodes(deinflector, surface, len, &mut out);
        window.adjective_stem_nodes(surface, len, &mut out);
        if surface == "し" {
            window.suru_stem_nodes(&mut out);
        }
    }
    shade_potentials(costs, &mut out);
    shade_kana_nouns(costs, run, &mut out);
    unknown_nodes(costs, run, &mut out);
    out
}

/// The text candidates are read from at one char, and what reads it.
struct Window<'a> {
    costs: &'a Costs,
    /// The run of word chars from the char.
    run: &'a [char],
    /// Its first [`MAX_WORD_CHARS`].
    text: String,
    /// Walked along `text`.
    walk: &'a FstWalk,
}

impl Window<'_> {
    /// The entries spelled `form`, if the dictionary has it.
    fn entries(&self, form: &str) -> Option<impl Iterator<Item = &'static ArchivedWordEntry>> {
        self.walk
            .get(&self.text, form)
            .and_then(|g| group_entries(g, form))
    }

    /// The verb forms the deinflection rules don't read ([`extra_forms`]):
    /// they pay [`Costs::extra_form`], and [`Costs::kana_for_kanji`] more
    /// where a common noun is spelled the same in kana.
    fn extra_form_nodes(&self, surface: &str, len: usize, out: &mut Vec<Node>) {
        // A godan verb's a-row stem stands alone before ざる (書か|ざるを得
        // ない) and Kansai's へん (行か|へん): the stem of its ん negative.
        let stem_alone = self.run.get(len..).is_some_and(|r| {
            [&['ざ', 'る'][..], &['へ', 'ん']]
                .iter()
                .any(|next| r.starts_with(next))
        });
        let mut forms = extra_forms(surface, |n| self.walk.reaches(n));
        if stem_alone {
            forms.extend(
                extra_forms(&format!("{surface}ん"), |_| true)
                    .into_iter()
                    .filter(|f| !f.ichidan),
            );
        }
        // Kansai's な for ない before あかん: 飲まな|あかん, 食べな|あかん.
        // Nothing else reads so: these pay no extra-form cost.
        let free_from = forms.len();
        if let Some(stem) = surface.strip_suffix('な')
            && self
                .run
                .get(len..)
                .is_some_and(|r| r.starts_with(&['あ', 'か', 'ん']))
        {
            forms.extend(extra_forms(&format!("{stem}ん"), |_| true));
        }
        // An ichidan verb's ん before の, な, だ or じ is its る said short
        // (食べんの, 見んな, 食べんじゃない), not its negative.
        let short_ru = surface.ends_with('ん')
            && self
                .run
                .get(len)
                .is_some_and(|c| matches!(c, 'の' | 'な' | 'だ' | 'じ'));
        // Worked out for the first extra form read, if any.
        let mut extra_cost: Option<i32> = None;
        for (i, extra) in forms.into_iter().enumerate() {
            if short_ru && extra.ichidan && extra.reasons == Reasons::of(&[Reason::Negative]) {
                continue;
            }
            let Some(entries) = self.entries(&extra.form) else {
                continue;
            };
            let entries = entries.filter(|e| extra.fits(e));
            let from = out.len();
            push_nodes(
                self.costs,
                out,
                entries,
                surface,
                len,
                &extra.form,
                extra.reasons,
            );
            if out.len() > from && i < free_from {
                let cost = *extra_cost.get_or_insert_with(|| {
                    self.costs.extra_form
                        + if self.kana_noun(surface) {
                            self.costs.kana_for_kanji
                        } else {
                            0
                        }
                });
                add_cost(out, from, cost);
            }
            // A kana ん negative in さん is likelier a name and さん (はら|さん,
            // not 晴らさん).
            if extra.reasons == Reasons::of(&[Reason::Negative])
                && surface.ends_with("さん")
                && surface.chars().all(japanese_utils::is_kana)
            {
                add_cost(out, from, self.costs.san_negative);
            }
        }
    }

    /// Whether a common noun is spelled `surface` in kana (とき as 時, not
    /// 解く's stem): likelier still than its kana costs it.
    fn kana_noun(&self, surface: &str) -> bool {
        surface.chars().all(japanese_utils::is_kana)
            && self
                .walk
                .get(&self.text, surface)
                .and_then(get_entry_group)
                .is_some_and(|indices| {
                    indices.iter().filter_map(|&i| get_entry(i)).any(|e| {
                        classes(e).contains(Class::Noun)
                            && (self.costs.freq(e, surface) == 0
                                || e.kanji_forms
                                    .iter()
                                    .any(|k| self.costs.freq(e, k.text.as_str()) == 0))
                    })
                })
    }

    /// The dictionary forms the deinflection rules read `surface` as, the
    /// everyday words first: equal ways keep this order, and 分かった is
    /// 分かる's, not 分かつ's.
    fn deinflected_nodes(
        &self,
        deinflector: &mut Deinflector,
        surface: &str,
        len: usize,
        out: &mut Vec<Node>,
    ) {
        let from = out.len();
        for (form, reasons) in deinflector.run_with_reasons(surface) {
            let Some(entries) = self.entries(form) else {
                continue;
            };
            push_nodes(self.costs, out, entries, surface, len, form, reasons);
        }
        if let Some(read) = out.get_mut(from..) {
            everyday_first(read);
        }
    }

    /// The stem of a conjugated verb, which conjugates like an ichidan one:
    /// 言われ (言われる, 言う's passive), 食べさせ. Written Japanese ends
    /// clauses on it (…とも言われ、). Only the forms that make such a verb
    /// count, and they pay [`Costs::extra_form`].
    fn stem_nodes(
        &self,
        deinflector: &mut Deinflector,
        stem_form: &mut String,
        surface: &str,
        len: usize,
        out: &mut Vec<Node>,
    ) {
        let masu = Reasons::of(&[Reason::MasuStem]);
        let ichidan_like = Reasons::of(&[Reason::Passive, Reason::Potential, Reason::Causative]);
        stem_form.clear();
        stem_form.push_str(surface);
        stem_form.push('る');
        for (form, reasons) in deinflector.run_with_reasons(stem_form) {
            if form == stem_form || reasons.is_empty() || !ichidan_like.contains_all(reasons) {
                continue;
            }
            let Some(entries) = self.entries(form) else {
                continue;
            };
            let from = out.len();
            push_nodes(
                self.costs,
                out,
                entries,
                surface,
                len,
                form,
                reasons.union(masu),
            );
            add_cost(out, from, self.costs.extra_form);
        }
    }
}

impl Window<'_> {
    /// A godan verb's て-form without its て, which spoken ちゃう, とく hold
    /// (言っ|ちゃった, 読ん|じゃった, 置い|といて). Pays
    /// [`Costs::extra_form`].
    fn contracted_te_nodes(
        &self,
        deinflector: &mut Deinflector,
        surface: &str,
        len: usize,
        out: &mut Vec<Node>,
    ) {
        let te = match surface.chars().next_back() {
            Some('っ' | 'い') if goes_on_with(self.run, len, &CONTRACTED_TE) => 'て',
            Some('ん' | 'い') if goes_on_with(self.run, len, &CONTRACTED_DE) => 'で',
            _ => return,
        };
        let te_form = format!("{surface}{te}");
        let reasons = Reasons::of(&[Reason::TeForm]);
        for (form, r) in deinflector.run_with_reasons(&te_form) {
            if r != reasons {
                continue;
            }
            let Some(entries) = self.entries(form) else {
                continue;
            };
            let from = out.len();
            let entries = entries.filter(|e| verb_kind(e).godan);
            push_nodes(self.costs, out, entries, surface, len, form, reasons);
            add_cost(out, from, self.costs.extra_form);
        }
    }

    /// An い adjective's stem before すぎる or そう (難し|すぎる,
    /// 楽し|そう), which JMdict lists for only a few (高すぎる).
    fn adjective_stem_nodes(&self, surface: &str, len: usize, out: &mut Vec<Node>) {
        if !goes_on_with(self.run, len, &ADJECTIVE_STEM_BEFORE) {
            return;
        }
        let form = format!("{surface}い");
        let Some(entries) = self.entries(&form) else {
            return;
        };
        let entries = entries.filter(|e| {
            e.senses
                .iter()
                .flat_map(|s| s.pos.iter())
                .any(|p| matches!(p, P::Adjective))
        });
        let from = out.len();
        push_nodes(
            self.costs,
            out,
            entries,
            surface,
            len,
            &form,
            Reasons::EMPTY,
        );
        add_cost(out, from, self.costs.adjective_stem);
    }
}

impl Window<'_> {
    /// する's ます-stem し, which goes on to more of the sentence after a
    /// する noun (上京し、, 検討し始めた). Pays [`Costs::extra_form`].
    fn suru_stem_nodes(&self, out: &mut Vec<Node>) {
        // Not through the walk, which only reaches what the text spells.
        let entries = crate::lookup("する")
            .into_iter()
            .filter(|e| e.reading_forms.iter().any(|r| r.text.as_str() == "する"));
        let mut stems = Vec::new();
        let masu = Reasons::of(&[Reason::MasuStem]);
        push_nodes(self.costs, &mut stems, entries, "し", 1, "する", masu);
        // する itself (not 擦る), at a plain extra form's cost: one kana,
        // and usually kana, it pays neither lone_kana nor kana_for_kanji.
        stems.retain(|n| n.class == Class::Verb && n.entry.is_some_and(|e| verb_kind(e).other));
        for n in &mut stems {
            n.cost = self.costs.word + self.costs.extra_form;
        }
        out.extend(stems);
    }
}

/// Puts an everyday verb before another conjugated the same way at the same
/// cost. Different forms keep their order: 待たされた stays as it was
/// between 待つ's and 待たせる's.
fn everyday_first(read: &mut [Node]) {
    let everyday = |n: &Node| n.entry.is_some_and(costs::everyday);
    for i in 0..read.len() {
        let Some(n) = read.get(i).filter(|n| !n.reasons.is_empty()) else {
            continue;
        };
        let same = |o: &Node| (o.reasons, o.class, o.cost) == (n.reasons, n.class, n.cost);
        let better = read.iter().skip(i + 1).position(|o| same(o) && everyday(o));
        if let Some(k) = better
            && !everyday(n)
        {
            read.swap(i, i + 1 + k);
        }
    }
}

/// Whether one of `words` is at char `at` of `run`.
fn goes_on_with(run: &[char], at: usize, words: &[&str]) -> bool {
    let rest = run.get(at..).unwrap_or_default();
    words.iter().any(|w| {
        let mut rest = rest.iter();
        w.chars().all(|c| rest.next() == Some(&c))
    })
}

/// What follows an い adjective's stem, without its い.
const ADJECTIVE_STEM_BEFORE: [&str; 3] = ["すぎ", "過ぎ", "そう"];

/// What follows a て-form whose て spoken ちゃう (てしまう, ては) and とく
/// (ておく) hold.
const CONTRACTED_TE: [&str; 7] = ["ちゃ", "ちま", "とい", "とく", "とけ", "とか", "とこ"];
/// The same after a で-form: じゃう, どく.
const CONTRACTED_DE: [&str; 7] = ["じゃ", "じま", "どい", "どく", "どけ", "どか", "どこ"];

/// Whether a conjugated verb's stem may end on `c`: an e-row kana (言われ,
/// 書け, 食べさせ), or the き of でき (する's potential).
fn ends_verb_stem(c: char) -> bool {
    "えけげせぜてでねへべぺめれき".contains(c)
}

/// Adds `cost` to the nodes from `from` on.
fn add_cost(out: &mut [Node], from: usize, cost: i32) {
    for n in out.get_mut(from..).into_iter().flatten() {
        n.cost += cost;
    }
}

/// A potential shadowed by a verb of its own spelled the same, no more
/// than [`Costs::shadowed_potential`] likelier: it loses to that verb, and
/// only to it (おもえない, kana for 思える, stays 思う's).
fn shade_potentials(costs: &Costs, out: &mut [Node]) {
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
}

/// Adds [`Costs::kana_noun`] to a kana noun usually written in kanji
/// where the same text reads as a plain verb or adjective: よい is 良い,
/// not 宵. A ます-stem doesn't count (とき is 時, not 解き).
fn shade_kana_nouns(costs: &Costs, run: &[char], out: &mut [Node]) {
    for i in 0..out.len() {
        let Some(n) = out.get(i) else { continue };
        let shaded = kana_noun(n, run)
            && n.entry
                .is_some_and(|e| !e.kanji_forms.is_empty() && !usually_kana(e))
            && reads_as(n.len, out, &[Class::Verb, Class::Adjective]);
        if shaded && let Some(n) = out.get_mut(i) {
            n.cost += costs.kana_noun;
        }
    }
}

/// Adds [`Costs::kana_noun`] to a kana noun among `nodes` that also reads
/// as an auxiliary, where they start after a verb's stem: み|たい is
/// たい, not 鯛 (たいを釣った keeps it).
pub(super) fn shade_nouns_after_stem(costs: &Costs, run: &[char], out: &mut [Node]) {
    for i in 0..out.len() {
        let Some(n) = out.get(i) else { continue };
        if kana_noun(n, run)
            && reads_as(n.len, out, &[Class::Auxiliary])
            && let Some(n) = out.get_mut(i)
        {
            n.cost += costs.kana_noun;
        }
    }
}

/// Whether `n` is a plain noun spelled in kana.
fn kana_noun(n: &Node, run: &[char]) -> bool {
    n.class == Class::Noun
        && n.reasons.is_empty()
        && run
            .get(..n.len)
            .is_some_and(|t| t.iter().all(|&c| japanese_utils::is_kana(c)))
}

/// Whether some plain reading of `out` spanning `len` is one of `classes`.
fn reads_as(len: usize, out: &[Node], classes: &[Class]) -> bool {
    out.iter().any(|o| {
        o.len == len && o.entry.is_some() && o.reasons.is_empty() && classes.contains(&o.class)
    })
}

/// Text no word covers still has to be read: one char, a whole katakana
/// run as one unknown word, or 2 to 4 kanji before an honorific as a name
/// (田中さん).
fn unknown_nodes(costs: &Costs, run: &[char], out: &mut Vec<Node>) {
    let katakana = run
        .iter()
        .take_while(|&&c| japanese_utils::is_katakana(c))
        .count();
    if katakana > 1 && !out.iter().any(|n| n.len == katakana) {
        out.push(unknown(run, katakana, costs.unknown_katakana));
    }
    const HONORIFICS: [&str; 8] = ["さん", "さま", "くん", "ちゃん", "様", "君", "氏", "先生"];
    for len in 2..=4 {
        if !run
            .get(..len)
            .is_some_and(|r| r.iter().all(|&c| japanese_utils::is_kanji(c)))
        {
            break;
        }
        // Past two kanji, not when a common word of two or more opens it
        // (午後|田中さん); one kanji can't tell 夜|加藤 from 加奈子.
        let common_head = len > 2
            && out
                .iter()
                .any(|n| (2..len).contains(&n.len) && n.entry.is_some() && n.cost <= costs.word);
        if goes_on_with(run, len, &HONORIFICS) && !common_head && !out.iter().any(|n| n.len == len)
        {
            out.push(unknown(run, len, costs.unknown_name));
        }
    }
    out.push(unknown(run, 1, costs.unknown_char));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    /// A verb node of `len` chars costing `cost`, for `e` if given.
    fn verb(len: usize, cost: i32, reasons: &[Reason], e: Option<&str>) -> Node {
        Node {
            class: Class::Verb,
            reasons: Reasons::of(reasons),
            entry: e.map(test_entry),
            ..unknown(&['本'], len, cost)
        }
    }

    fn read(s: &str) -> Vec<Node> {
        crate::tests::ensure_test_dict();
        let mut walk = FstWalk::default();
        let mut deinflector = Deinflector::default();
        candidates(&Costs::default(), &chars(s), &mut walk, &mut deinflector)
    }

    #[test]
    fn a_verb_stem_ends_on_an_e_row_kana_or_ki() {
        assert!("れけべせき".chars().all(ends_verb_stem));
        assert!(!"るかいん".chars().any(ends_verb_stem));
    }

    #[test]
    fn verbs_conjugated_otherwise_keep_their_order() {
        let mut nodes = vec![
            verb(2, 10, &[Reason::Passive], Some("食べる")),
            verb(2, 10, &[Reason::Past], Some("食べる")),
            verb(3, 10, &[Reason::Past], None),
        ];
        let lens = |n: &[Node]| n.iter().map(|n| (n.len, n.reasons)).collect::<Vec<_>>();
        let before = lens(&nodes);
        everyday_first(&mut nodes);
        assert_eq!(lens(&nodes), before);
    }

    #[test]
    fn a_cost_is_added_from_an_index_on() {
        let mut nodes = vec![verb(1, 10, &[], None), verb(2, 20, &[], None)];
        add_cost(&mut nodes, 1, 5);
        assert_eq!((nodes[0].cost, nodes[1].cost), (10, 25));
        add_cost(&mut nodes, 9, 5);
        assert_eq!(nodes[1].cost, 25);
    }

    #[test]
    fn a_potential_shadowed_by_its_own_verb_loses() {
        let costs = Costs::default();
        let can = [Reason::Potential];
        // Within shadowed_potential of the verb: just past it.
        let mut nodes = vec![
            verb(3, 100, &can, None),
            verb(3, 150, &[], Some("切り抜ける")),
        ];
        shade_potentials(&costs, &mut nodes);
        assert_eq!(nodes[0].cost, 151);
        // Likelier by more, or no verb of its own: it stays.
        let far = 100 + costs.shadowed_potential;
        let mut nodes = vec![
            verb(3, 100, &can, None),
            verb(3, far, &[], Some("切り抜ける")),
        ];
        shade_potentials(&costs, &mut nodes);
        assert_eq!(nodes[0].cost, 100);
        let mut nodes = vec![
            verb(3, 100, &can, None),
            verb(2, 120, &[], Some("切り抜ける")),
        ];
        shade_potentials(&costs, &mut nodes);
        assert_eq!(nodes[0].cost, 100);
    }

    #[test]
    fn text_no_word_covers_is_a_char_a_katakana_run_or_a_name() {
        let costs = Costs::default();
        let unknowns = |s: &str, out: &mut Vec<Node>| {
            unknown_nodes(&costs, &chars(s), out);
            out.iter().map(|n| (n.len, n.cost)).collect::<Vec<_>>()
        };
        assert_eq!(
            unknowns("カタカナ", &mut Vec::new()),
            [(4, costs.unknown_katakana), (1, costs.unknown_char)]
        );
        assert_eq!(
            unknowns("田中さん", &mut Vec::new()),
            [(2, costs.unknown_name), (1, costs.unknown_char)]
        );
        // A word of that length already there.
        let mut out = vec![verb(2, 0, &[], None)];
        assert_eq!(unknowns("田中さん", &mut out).len(), 2);
        assert_eq!(unknowns("本", &mut Vec::new()), [(1, costs.unknown_char)]);
    }

    #[test]
    fn the_candidates_hold_deinflected_and_extra_forms() {
        let costs = Costs::default();
        let found = read("飲んだ");
        assert!(
            found
                .iter()
                .any(|n| n.len == 3 && n.base == "飲む" && n.reasons.contains(Reason::Past))
        );
        // 知り, the ます-stem, pays extra_form.
        let found = read("知り");
        let stem = found
            .iter()
            .find(|n| n.base == "知る" && n.len == 2)
            .unwrap();
        assert!(stem.cost >= costs.word + costs.extra_form);
        assert!(found.iter().any(|n| n.entry.is_none() && n.len == 1));
    }

    #[test]
    fn a_contraction_holds_the_te_of_a_godan_verb() {
        let te = Reasons::of(&[Reason::TeForm]);
        let has = |s: &str, len: usize, base: &str| {
            read(s)
                .iter()
                .any(|n| n.len == len && n.base == base && n.reasons == te)
        };
        assert!(has("言っちゃった", 2, "言う"));
        assert!(has("飲んじゃう", 2, "飲む"));
        assert!(has("書いといて", 2, "書く"));
        // Not without the contraction, nor an ichidan verb.
        assert!(!has("言った", 2, "言う"));
        assert!(!has("食べちゃう", 2, "食べる"));
    }

    #[test]
    fn kansai_negatives_read_their_verb() {
        let negative = Reasons::of(&[Reason::Negative]);
        let has = |s: &str, len: usize, base: &str| {
            read(s)
                .iter()
                .any(|n| n.len == len && n.base == base && n.reasons == negative)
        };
        // The a-row stem alone before へん, as before ざる.
        assert!(has("飲まへん", 2, "飲む"));
        assert!(!has("飲まない", 2, "飲む"));
        // な for ない before あかん, godan and ichidan.
        assert!(has("飲まなあかん", 3, "飲む"));
        assert!(has("食べなあかん", 3, "食べる"));
        assert!(!has("飲まなかった", 3, "飲む"));
    }
}
