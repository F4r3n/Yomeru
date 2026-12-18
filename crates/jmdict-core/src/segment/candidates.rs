//! Every candidate word at one char: the dictionary forms its prefixes
//! read as, plain, deinflected or as forms only the lattice reads, and
//! the unknown words that cover what no entry does.

use deinflect::{Deinflector, Reason, Reasons};
use jmdict_types::ArchivedWordEntry;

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
    // Byte offset past each prefix of the window, by its length in chars.
    let ends: Vec<usize> = window
        .text
        .char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    for (i, &byte_end) in ends.iter().enumerate().rev() {
        let len = i + 1;
        let Some(surface) = window.text.get(..byte_end) else {
            continue;
        };
        window.extra_form_nodes(surface, len, &mut out);
        if window.walk.reaches(byte_end) || deinflect::can_deinflect(surface) {
            window.deinflected_nodes(deinflector, surface, len, &mut out);
        }
        // After the plain readings, which win for the same entry (止まれ is
        // 止まる's imperative before the stem of its potential).
        if surface.chars().next_back().is_some_and(ends_verb_stem) {
            window.stem_nodes(deinflector, &mut stem_form, surface, len, &mut out);
        }
    }
    shade_potentials(costs, &mut out);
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
        // ない): the stem of its ん negative.
        let before_zaru = self
            .run
            .get(len..)
            .is_some_and(|r| r.starts_with(&['ざ', 'る']));
        let mut forms = extra_forms(surface, |n| self.walk.reaches(n));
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
            && self
                .run
                .get(len)
                .is_some_and(|c| matches!(c, 'の' | 'な' | 'だ' | 'じ'));
        // Worked out for the first extra form read, if any.
        let mut extra_cost: Option<i32> = None;
        for extra in forms {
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
            if out.len() > from {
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

    /// The dictionary forms the deinflection rules read `surface` as.
    fn deinflected_nodes(
        &self,
        deinflector: &mut Deinflector,
        surface: &str,
        len: usize,
        out: &mut Vec<Node>,
    ) {
        for (form, reasons) in deinflector.run_with_reasons(surface) {
            let Some(entries) = self.entries(form) else {
                continue;
            };
            push_nodes(self.costs, out, entries, surface, len, form, reasons);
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
}
