mod reason;
mod rules;
mod suffix_trie;

pub use reason::{Reason, Reasons};
use rules::RULES;

/// Every form `texts` may be conjugated from, once each and without `texts`
/// themselves: what a search looks up besides the words as typed.
pub fn base_forms(texts: &[String]) -> Vec<String> {
    let mut seen: std::collections::HashSet<String> = texts.iter().cloned().collect();
    texts
        .iter()
        .flat_map(|t| deinflect(t))
        .filter(|d| seen.insert(d.text.clone()))
        .map(|d| d.text)
        .collect()
}

/// Result of deinflecting a word.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Deinflected {
    /// Candidate dictionary form (e.g. "食べる").
    pub text: String,
}

/// A [`Deinflected`] form with the rules that reach it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeinflectedWithReasons {
    /// Candidate dictionary form (e.g. "食べる").
    pub text: String,
    /// Every step of every path from the input to `text`: 食べさせられた →
    /// 食べる is causative, passive and past. Empty for the input itself.
    pub reasons: Reasons,
}

/// Return every plausible dictionary form of `text` by repeatedly applying
/// deinflection rules. The original form is always included first.
/// Results are deduplicated and ordered from least to most transformed.
///
/// Allocates its result; a caller deinflecting many words in a row should
/// keep a [`Deinflector`] instead.
pub fn deinflect(text: &str) -> Vec<Deinflected> {
    Deinflector::default()
        .run(text)
        .map(|t| Deinflected { text: t.to_owned() })
        .collect()
}

/// [`deinflect`], with the reasons of each form. Most callers only need the
/// forms: this one is for asking which form a word is in (is 食べさせた a
/// causative?).
pub fn deinflect_with_reasons(text: &str) -> Vec<DeinflectedWithReasons> {
    Deinflector::default()
        .run_with_reasons(text)
        .map(|(t, reasons)| DeinflectedWithReasons {
            text: t.to_owned(),
            reasons,
        })
        .collect()
}

/// Whether some rule applies to `text`. When none does, [`deinflect`] gives
/// back only `text` itself: a caller that already knows `text` isn't a word
/// can skip deinflecting it.
pub fn can_deinflect(text: &str) -> bool {
    suffix_trie::rules_trie().any_match(text)
}

/// Reusable deinflection buffers: [`Deinflector::run`] gives the same forms
/// as [`deinflect`], in the same order, but keeps its memory between calls.
///
/// Every candidate is written into one shared string, and the list of their
/// ranges is also the breadth-first queue: a candidate's own rules are tried
/// when the walk through the list reaches it. A word has a few dozen
/// candidates at most, so a duplicate is found by comparing against them
/// rather than hashing.
#[derive(Debug, Default)]
pub struct Deinflector {
    /// Every candidate, end to end.
    buf: String,
    /// Each candidate, in the order found.
    forms: Vec<Form>,
    /// The reasons of each of `forms`, kept by [`Deinflector::run_with_reasons`]
    /// only.
    reasons: Vec<Reasons>,
    /// The rules matching the candidate being expanded.
    matched: Vec<u16>,
}

/// Rules are applied at most this many times in a row.
const MAX_DEPTH: u8 = 3;

/// A candidate of [`Deinflector`]: where it is in its buffer, and how many
/// rules made it.
#[derive(Debug, Clone, Copy)]
struct Form {
    /// Byte range in the buffer.
    start: u32,
    end: u32,
    depth: u8,
}

impl Form {
    fn text(self, buf: &str) -> &str {
        slice(buf, self.start, self.end)
    }
}

impl Deinflector {
    /// The forms of `text`, itself first, then each new form in the order
    /// found (least transformed first).
    pub fn run(&mut self, text: &str) -> impl Iterator<Item = &str> + '_ {
        self.walk::<false>(text, None);
        self.forms.iter().map(|f| f.text(&self.buf))
    }

    /// The forms of [`Deinflector::run`] reached without ever applying a
    /// rule for `reason`: with [`Reason::SuruStem`], 以上にしろ gives
    /// 以上にする but not 以上に. A form another path reaches is kept.
    pub fn run_without(&mut self, text: &str, reason: Reason) -> impl Iterator<Item = &str> + '_ {
        self.walk::<false>(text, Some(reason));
        self.forms.iter().map(|f| f.text(&self.buf))
    }

    /// The forms of [`Deinflector::run`], in the same order, each with its
    /// reasons.
    pub fn run_with_reasons(&mut self, text: &str) -> impl Iterator<Item = (&str, Reasons)> + '_ {
        self.walk::<true>(text, None);
        self.merge_paths();
        self.forms
            .iter()
            .zip(&self.reasons)
            .map(|(f, &r)| (f.text(&self.buf), r))
    }

    /// The breadth-first search. Without `REASONS`, a form found again is
    /// dropped. With it, a form found again by a path that adds reasons is
    /// kept and expanded as well (its own forms carry those reasons too);
    /// [`Deinflector::merge_paths`] then folds the copies into the first.
    /// Rules for `skip` are never applied.
    fn walk<const REASONS: bool>(&mut self, text: &str, skip: Option<Reason>) {
        self.buf.clear();
        self.forms.clear();
        self.reasons.clear();
        // Don't produce single-kana candidates from multi-char input (avoids
        // garbage like "い" matching half a word).
        let min_chars = if text.chars().count() > 2 { 2 } else { 1 };
        self.buf.push_str(text);
        self.forms.push(Form {
            start: 0,
            end: text.len() as u32,
            depth: 0,
        });
        if REASONS {
            self.reasons.push(Reasons::EMPTY);
        }

        let trie = suffix_trie::rules_trie();
        let mut next = 0;
        while let Some(&Form { start, end, depth }) = self.forms.get(next) {
            let parent = next;
            next += 1;
            if depth >= MAX_DEPTH {
                continue;
            }
            let candidate = slice(&self.buf, start, end);
            trie.matches(candidate, &mut self.matched);
            for &r in &self.matched {
                let Some(rule) = RULES.get(usize::from(r)) else {
                    continue;
                };
                if skip.is_some_and(|reason| rule.reasons.contains(reason)) {
                    continue;
                }
                // An adjective's く (高く → 高い) only as written: a rule's
                // く is a godan verb's (かける → かく, not 書く → かい).
                if depth > 0 && rule.reasons.contains(Reason::Adverbial) {
                    continue;
                }
                let Some(stem) = slice(&self.buf, start, end).strip_suffix(rule.suffix_in) else {
                    continue;
                };
                if rule
                    .after
                    .is_some_and(|after| !stem.chars().next_back().is_some_and(after))
                {
                    continue;
                }
                let stem_len = stem.len();
                // Write the new form at the end of the buffer, and take it
                // back off if it's too short or already known.
                let new_start = self.buf.len();
                let stem_start = start as usize;
                self.buf
                    .extend_from_within(stem_start..stem_start + stem_len);
                self.buf.push_str(rule.suffix_out);
                let new_end = self.buf.len() as u32;
                let new = slice(&self.buf, new_start as u32, new_end);
                let reasons = if REASONS {
                    self.reasons
                        .get(parent)
                        .copied()
                        .unwrap_or_default()
                        .union(rule.reasons)
                } else {
                    Reasons::EMPTY
                };
                // A potential goes on as an ichidan verb and a volitional not
                // at all, neither with っ: これって isn't こる's (これる →
                // これて) but これ + って, nor ここって こく's.
                let before_tsu = (rule.reasons.contains(Reason::Potential)
                    || rule.reasons.contains(Reason::Volitional))
                    && text.chars().nth(new.chars().count()) == Some('っ');
                let known = self.forms.iter().enumerate().any(|(i, f)| {
                    f.text(&self.buf) == new
                        && (!REASONS
                            || self.reasons.get(i).is_some_and(|r| r.contains_all(reasons)))
                });
                if known || before_tsu || new.chars().count() < min_chars {
                    self.buf.truncate(new_start);
                    continue;
                }
                self.forms.push(Form {
                    start: new_start as u32,
                    end: new_end,
                    depth: depth + 1,
                });
                if REASONS {
                    self.reasons.push(reasons);
                }
            }
        }
    }

    /// Folds each form found again into its first copy, joining their
    /// reasons, so every text is listed once and in [`Deinflector::run`]'s
    /// order: a copy is always found after the first, and its own forms
    /// after the first's.
    fn merge_paths(&mut self) {
        let mut kept = 0;
        for i in 0..self.forms.len() {
            let (Some(&form), Some(&reasons)) = (self.forms.get(i), self.reasons.get(i)) else {
                continue;
            };
            let text = form.text(&self.buf);
            let first = self
                .forms
                .get(..kept)
                .unwrap_or_default()
                .iter()
                .position(|f| f.text(&self.buf) == text);
            match first {
                Some(j) => {
                    if let Some(r) = self.reasons.get_mut(j) {
                        *r = r.union(reasons);
                    }
                }
                None => {
                    if let Some(f) = self.forms.get_mut(kept) {
                        *f = form;
                    }
                    if let Some(r) = self.reasons.get_mut(kept) {
                        *r = reasons;
                    }
                    kept += 1;
                }
            }
        }
        self.forms.truncate(kept);
        self.reasons.truncate(kept);
    }
}

/// The most chars off the end of `text` that its [`Deinflector`] forms
/// replace: every form starts with the rest of `text`. 0 when no rule
/// applies, and `text` is its only form. A caller looking forms up in a
/// dictionary can skip a text whose kept start no key shares.
pub fn stripped_chars(text: &str) -> usize {
    let reach = chain_reach();
    let mut most = 0;
    suffix_trie::rules_trie().each_match(text, |r| {
        most = most.max(reach.get(usize::from(r)).copied().unwrap_or(usize::MAX));
    });
    most
}

/// For each rule, the most input chars a chain of rules starting with it
/// takes off. The rules' `after`, `skip` and the adverbial exception are
/// left out: they only stop chains, so each stays a bound.
fn chain_reach() -> &'static [usize] {
    static REACH: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    REACH.get_or_init(|| {
        RULES
            .iter()
            .map(|first| {
                // Each chain as the input chars it took off and what it
                // wrote in their place.
                let mut chains =
                    vec![(first.suffix_in.chars().count(), first.suffix_out.to_owned())];
                let mut most = chains.iter().map(|c| c.0).max().unwrap_or(0);
                for _ in 1..MAX_DEPTH {
                    let mut next: Vec<(usize, String)> = Vec::new();
                    for (taken, written) in &chains {
                        for r in RULES {
                            let chain = if let Some(kept) = written.strip_suffix(r.suffix_in) {
                                (*taken, format!("{kept}{}", r.suffix_out))
                            } else if let Some(more) = r.suffix_in.strip_suffix(written.as_str()) {
                                (taken + more.chars().count(), r.suffix_out.to_owned())
                            } else {
                                continue;
                            };
                            if !next.contains(&chain) {
                                next.push(chain);
                            }
                        }
                    }
                    most = next.iter().map(|c| c.0).fold(most, usize::max);
                    chains = next;
                }
                most
            })
            .collect()
    })
}

/// `buf[start..end]`, or "" for a range that isn't one (never, by
/// construction).
fn slice(buf: &str, start: u32, end: u32) -> &str {
    buf.get(start as usize..end as usize).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forms(text: &str) -> Vec<String> {
        deinflect(text).into_iter().map(|d| d.text).collect()
    }

    #[test]
    fn every_form_keeps_all_but_the_stripped_end() {
        assert_eq!(stripped_chars("本"), 0);
        assert!(
            stripped_chars("行きませんでした") >= 7,
            "ませんでした takes 7"
        );
        for w in [
            "食べさせられなかった",
            "書かれてました",
            "行きませんでした",
            "させられたくなかったら",
            "見られていませんでした",
            "読まされちゃった",
            "高くない",
            "して",
            "来い",
        ] {
            let chars: Vec<char> = w.chars().collect();
            let n = stripped_chars(w);
            let kept: String = chars[..chars.len().saturating_sub(n)].iter().collect();
            for f in forms(w) {
                assert!(f.starts_with(&kept), "{w} → {f}: not starting with {kept}");
            }
        }
    }

    #[test]
    fn a_verb_ending_in_teru_isnt_spoken_teiru() {
        // す and あ end no て-form: すてる and あてる are verbs.
        for w in ["すてる", "あてる", "すてた"] {
            let f = forms(w);
            assert!(
                !f.contains(&"する".to_owned()) && !f.contains(&"ある".to_owned()),
                "{w}: {f:?}"
            );
        }
        // A polite spoken form of a passive still reaches the verb.
        assert!(forms("書かれてました").contains(&"書く".to_owned()));
    }

    #[test]
    fn the_classical_imperative_yo_follows_an_ichidan_stem() {
        assert!(forms("見よ").contains(&"見る".to_owned()));
        assert!(forms("食べよ").contains(&"食べる".to_owned()));
        // ですよ is です + よ, not でする's.
        assert!(!forms("ですよ").contains(&"でする".to_owned()));
    }

    #[test]
    fn spoken_teiru_reads_back_to_the_verb() {
        for (text, verb) in [
            ("走ってる", "走る"),
            ("見てた", "見る"),
            ("泳いでる", "泳ぐ"),
            ("読んでます", "読む"),
            ("通ってる", "通る"),
        ] {
            assert!(
                forms(text).iter().any(|f| f == verb),
                "{text}: {:?}",
                forms(text)
            );
        }
    }

    #[test]
    fn a_run_without_a_reason_never_applies_its_rules() {
        let mut d = Deinflector::default();
        let all: Vec<String> = d.run("勉強しろ").map(str::to_owned).collect();
        assert!(all.iter().any(|f| f == "勉強"), "{all:?}");
        let without: Vec<String> = d
            .run_without("勉強しろ", Reason::SuruStem)
            .map(str::to_owned)
            .collect();
        assert!(without.iter().any(|f| f == "勉強する"), "{without:?}");
        assert!(!without.iter().any(|f| f == "勉強"), "{without:?}");
    }

    #[test]
    fn ichidan_negative() {
        assert!(forms("食べない").contains(&"食べる".to_owned()));
    }

    #[test]
    fn ichidan_past() {
        assert!(forms("食べた").contains(&"食べる".to_owned()));
    }

    #[test]
    fn ichidan_te_form() {
        assert!(forms("食べて").contains(&"食べる".to_owned()));
    }

    #[test]
    fn ichidan_passive() {
        assert!(forms("食べられる").contains(&"食べる".to_owned()));
    }

    #[test]
    fn ichidan_negative_past() {
        assert!(forms("食べなかった").contains(&"食べる".to_owned()));
    }

    #[test]
    fn ichidan_chained_passive_negative() {
        // 食べられなかった → 食べられる → 食べる  (two steps)
        assert!(forms("食べられなかった").contains(&"食べる".to_owned()));
    }

    #[test]
    fn godan_ku_negative() {
        assert!(forms("書かない").contains(&"書く".to_owned()));
    }

    #[test]
    fn godan_ku_past() {
        assert!(forms("書いた").contains(&"書く".to_owned()));
    }

    #[test]
    fn godan_mu_progressive() {
        assert!(forms("飲んでいる").contains(&"飲む".to_owned()));
    }

    #[test]
    fn western_toru_is_te_iru() {
        for (said, base) in [
            ("知っとった", "知る"),
            ("待っとって", "待つ"),
            ("何しとる", "何する"),
            ("読んどる", "読む"),
            ("書いとった", "書く"),
            ("食べとります", "食べる"),
            ("知っとらん", "知る"),
        ] {
            let got = deinflect_with_reasons(said);
            assert!(
                got.iter()
                    .any(|d| d.text == base && d.reasons.contains(Reason::Progressive)),
                "{said}: {got:?}"
            );
        }
        assert!(!forms("受けとった").contains(&"受ける".to_owned()));
    }

    #[test]
    fn godan_ru_polite() {
        assert!(forms("帰ります").contains(&"帰る".to_owned()));
    }

    #[test]
    fn godan_and_kuru_polite_past_negative() {
        for (polite, base) in [
            ("思いませんでした", "思う"),
            ("書きませんでした", "書く"),
            ("飲みませんでした", "飲む"),
            ("帰りませんでした", "帰る"),
            ("きませんでした", "くる"),
        ] {
            let got = deinflect_with_reasons(polite);
            let reasons = Reasons::of(&[Reason::Polite, Reason::Negative, Reason::Past]);
            assert!(
                got.iter().any(|d| d.text == base && d.reasons == reasons),
                "{polite}: {got:?}"
            );
        }
    }

    #[test]
    fn adjective_negative() {
        assert!(forms("高くない").contains(&"高い".to_owned()));
    }

    #[test]
    fn adjective_past() {
        assert!(forms("高かった").contains(&"高い".to_owned()));
    }

    #[test]
    fn adjective_presumptive() {
        assert!(reasons("高かろう", "高い").contains(Reason::Presumptive));
        assert!(reasons("なかろう", "ない").contains(Reason::Presumptive));
        let r = reasons("高くなかろう", "高い");
        assert!(r.contains(Reason::Negative) && r.contains(Reason::Presumptive));
    }

    #[test]
    fn aru_verbs_take_i() {
        assert!(reasons("なさいました", "なさる").contains(Reason::Polite));
        assert!(reasons("おっしゃいます", "おっしゃる").contains(Reason::Polite));
        assert!(reasons("仰いました", "仰る").contains(Reason::Polite));
        // Not after any stem: しまいます is しまう's, not 締まる's.
        assert!(!forms("しまいます").contains(&"しまる".to_owned()));
    }

    #[test]
    fn kansai_u_onbin() {
        assert!(reasons("買うた", "買う").contains(Reason::Past));
        assert!(reasons("言うて", "言う").contains(Reason::TeForm));
        assert!(reasons("もろた", "もらう").contains(Reason::Past));
        assert!(reasons("わろて", "わらう").contains(Reason::TeForm));
    }

    #[test]
    fn suru_verb() {
        assert!(forms("勉強した").contains(&"勉強する".to_owned()));
    }

    #[test]
    fn suru_noun_past_chains_to_stem() {
        // 流出した → 流出する (した→する) → 流出 (する→"")
        let f = forms("流出した");
        assert!(f.contains(&"流出する".to_owned()));
        assert!(f.contains(&"流出".to_owned()));
    }

    #[test]
    fn suru_noun_present_strips_to_stem() {
        assert!(forms("流出する").contains(&"流出".to_owned()));
    }

    #[test]
    fn iku_irregular_te_ta_forms_come_first() {
        // The caller takes the first candidate that hits the dictionary, and
        // 行る (via った→る) is a real headword, so 行く must be tried before it.
        for surface in ["行った", "行って", "行っている", "行っていた"] {
            assert_eq!(
                deinflect(surface)[1].text,
                "行く",
                "{surface} should deinflect to 行く before anything else"
            );
        }
    }

    #[test]
    fn literary_negative_zu() {
        for (surface, base) in [
            ("足りず", "足りる"),
            ("食べず", "食べる"),
            ("行かず", "行く"),
            ("分からず", "分かる"),
            ("言わず", "言う"),
            ("飲まず", "飲む"),
            ("こず", "くる"),
            ("来ず", "来る"),
            ("勉強せず", "勉強する"),
        ] {
            assert!(
                forms(surface).contains(&base.to_owned()),
                "{surface} should deinflect to {base}"
            );
        }
    }

    #[test]
    fn without_doing_zuni_chains_through_zu() {
        assert!(forms("食べずに").contains(&"食べる".to_owned()));
        assert!(forms("言わずに").contains(&"言う".to_owned()));
    }

    /// The reasons `text` reaches `base` with.
    fn reasons(text: &str, base: &str) -> Reasons {
        deinflect_with_reasons(text)
            .into_iter()
            .find(|d| d.text == base)
            .unwrap_or_else(|| panic!("{text} should deinflect to {base}"))
            .reasons
    }

    #[test]
    fn spoken_nakya_is_nakereba() {
        let unless = Reasons::of(&[Reason::Negative, Reason::Conditional]);
        assert_eq!(reasons("行かなきゃ", "行く"), unless);
        assert_eq!(reasons("食べなきゃ", "食べる"), unless);
        assert_eq!(
            reasons("飲まなきゃ", "飲む"),
            reasons("飲まなければ", "飲む")
        );
    }

    #[test]
    fn a_potential_or_volitional_takes_no_tsu() {
        for text in ["これって", "走れって", "ここって", "どこって"] {
            for f in deinflect_with_reasons(text) {
                let bad =
                    f.reasons.contains(Reason::Potential) || f.reasons.contains(Reason::Volitional);
                assert!(!bad, "{text}: {f:?}");
            }
        }
        assert!(reasons("走れて", "走る").contains(Reason::Potential));
        assert!(reasons("走ろう", "走る").contains(Reason::Volitional));
    }

    #[test]
    fn volitional() {
        for (surface, base) in [
            ("食べよう", "食べる"),
            ("行こう", "行く"),
            ("泳ごう", "泳ぐ"),
            ("話そう", "話す"),
            ("待とう", "待つ"),
            ("死のう", "死ぬ"),
            ("遊ぼう", "遊ぶ"),
            ("飲もう", "飲む"),
            ("帰ろう", "帰る"),
            ("買おう", "買う"),
            ("勉強しよう", "勉強する"),
            ("こよう", "くる"),
            ("来よう", "来る"),
            ("食べましょう", "食べる"),
            ("行きましょう", "行く"),
            ("しましょう", "する"),
        ] {
            assert!(
                reasons(surface, base).contains(Reason::Volitional),
                "{surface} → {base} should be volitional"
            );
        }
        assert!(reasons("行きましょう", "行く").contains(Reason::Polite));
    }

    #[test]
    fn iku_takes_tara_and_tari() {
        assert_eq!(reasons("行ったら", "行く"), Reasons::of(&[Reason::Tara]));
        assert_eq!(reasons("行ったり", "行く"), Reasons::of(&[Reason::Tari]));
    }

    #[test]
    fn every_verb_takes_tara_and_tari() {
        for (surface, base) in [
            ("言ったら", "言う"),
            ("待ったら", "待つ"),
            ("帰ったら", "帰る"),
            ("読んだら", "読む"),
            ("遊んだら", "遊ぶ"),
            ("死んだら", "死ぬ"),
            ("書いたら", "書く"),
            ("泳いだら", "泳ぐ"),
            ("話したら", "話す"),
            ("勉強したら", "勉強する"),
            ("きたら", "くる"),
        ] {
            assert_eq!(
                reasons(surface, base),
                Reasons::of(&[Reason::Tara]),
                "{surface}"
            );
        }
        assert_eq!(reasons("読んだり", "読む"), Reasons::of(&[Reason::Tari]));
        assert_eq!(reasons("したり", "する"), Reasons::of(&[Reason::Tari]));
    }

    #[test]
    fn masen_reads_a_masu_word() {
        assert_eq!(
            reasons("ございません", "ございます"),
            Reasons::of(&[Reason::Negative])
        );
        assert_eq!(
            reasons("ございませんでした", "ございます"),
            Reasons::of(&[Reason::Negative, Reason::Past])
        );
        assert_eq!(
            reasons("食べません", "食べる"),
            Reasons::of(&[Reason::Polite, Reason::Negative])
        );
    }

    #[test]
    fn short_causative_passive_imperatives_and_nasai() {
        for (surface, base, want) in [
            (
                "待たされた",
                "待つ",
                Reasons::of(&[Reason::Causative, Reason::Passive, Reason::Past]),
            ),
            (
                "歌わされる",
                "歌う",
                Reasons::of(&[Reason::Causative, Reason::Passive]),
            ),
            ("来い", "来る", Reasons::of(&[Reason::Imperative])),
            ("こい", "くる", Reasons::of(&[Reason::Imperative])),
            ("勉強しろ", "勉強する", Reasons::of(&[Reason::Imperative])),
            ("せよ", "する", Reasons::of(&[Reason::Imperative])),
            ("食べなさい", "食べる", Reasons::of(&[Reason::Nasai])),
            ("読み返しなさい", "読み返す", Reasons::of(&[Reason::Nasai])),
            ("勉強しなさい", "勉強する", Reasons::of(&[Reason::Nasai])),
            ("忘れていった", "忘れていく", Reasons::of(&[Reason::Past])),
            ("飛んでいって", "飛んでいく", Reasons::of(&[Reason::TeForm])),
        ] {
            assert!(
                reasons(surface, base).contains_all(want),
                "{surface} → {base}"
            );
        }
    }

    #[test]
    fn reasons_join_along_the_chain() {
        let r = reasons("食べさせられなかった", "食べる");
        for want in [
            Reason::Causative,
            Reason::Passive,
            Reason::Negative,
            Reason::Past,
        ] {
            assert!(r.contains(want), "{want:?} missing from {r:?}");
        }
        assert!(!r.contains(Reason::Polite));
        assert_eq!(
            reasons("書かせた", "書く"),
            Reasons::of(&[Reason::Causative, Reason::Past])
        );
        assert_eq!(reasons("書ける", "書く"), Reasons::of(&[Reason::Potential]));
        assert_eq!(
            reasons("勉強できる", "勉強する"),
            Reasons::of(&[Reason::Potential])
        );
        assert_eq!(reasons("書け", "書く"), Reasons::of(&[Reason::Imperative]));
        assert!(reasons("取られる", "取る").contains(Reason::Passive));
        assert_eq!(reasons("食べる", "食べる"), Reasons::EMPTY);
    }

    #[test]
    fn a_form_reached_twice_keeps_the_reasons_of_both_paths() {
        // させられる → る is causative-passive; られる → る then させる → る
        // also reaches 食べる, through the passive/potential られる.
        let r = reasons("食べさせられる", "食べる");
        assert!(r.contains_all(Reasons::of(&[
            Reason::Causative,
            Reason::Passive,
            Reason::Potential
        ])));
    }

    #[test]
    fn with_reasons_gives_the_forms_of_run_in_the_same_order() {
        let mut words: Vec<String> = [
            "食べさせられなかった",
            "食べさせられる",
            "行きましょう",
            "hello",
            "",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for r in RULES {
            words.push(r.suffix_in.to_string());
            words.push(format!("食べ{}", r.suffix_in));
            words.push(format!("書{}", r.suffix_in));
        }
        let mut d = Deinflector::default();
        for w in &words {
            let plain: Vec<String> = d.run(w).map(str::to_owned).collect();
            let with: Vec<String> = d.run_with_reasons(w).map(|(t, _)| t.to_owned()).collect();
            assert_eq!(with, plain, "forms of {w:?}");
        }
    }

    #[test]
    fn an_adjectives_ku_only_as_written() {
        assert!(forms("高く").contains(&"高い".to_owned()));
        assert!(forms("食べたく").contains(&"食べる".to_owned()));
        let kakeru = forms("かける");
        assert!(kakeru.contains(&"かく".to_owned()));
        assert!(!kakeru.contains(&"かい".to_owned()), "{kakeru:?}");
        assert!(!forms("だけます").contains(&"だい".to_owned()));
    }

    #[test]
    fn kuru_verb() {
        assert!(forms("来なかった").contains(&"来る".to_owned()));
    }

    /// The breadth-first search as it was before [`Deinflector`]: a queue of
    /// owned strings, a hash set, and every rule tested. Kept to check the
    /// faster one against.
    fn reference(text: &str) -> Vec<String> {
        use std::collections::{HashSet, VecDeque};
        let mut queue: VecDeque<(String, u8)> = VecDeque::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut results = Vec::new();
        let input_char_count = text.chars().count();
        queue.push_back((text.to_owned(), 0));
        while let Some((candidate, depth)) = queue.pop_front() {
            if !seen.insert(candidate.clone()) {
                continue;
            }
            results.push(candidate.clone());
            if depth >= 3 {
                continue;
            }
            for rule in RULES {
                if depth > 0 && rule.reasons.contains(Reason::Adverbial) {
                    continue;
                }
                let Some(stem) = candidate.strip_suffix(rule.suffix_in) else {
                    continue;
                };
                if rule
                    .after
                    .is_some_and(|after| !stem.chars().next_back().is_some_and(after))
                {
                    continue;
                }
                let new_text = format!("{}{}", stem, rule.suffix_out);
                let n = new_text.chars().count();
                if (rule.reasons.contains(Reason::Potential)
                    || rule.reasons.contains(Reason::Volitional))
                    && text.chars().nth(n) == Some('っ')
                {
                    continue;
                }
                if n < 1 || (input_char_count > 2 && n < 2) || seen.contains(&new_text) {
                    continue;
                }
                queue.push_back((new_text, depth + 1));
            }
        }
        results
    }

    #[test]
    fn same_forms_in_the_same_order_as_the_reference() {
        let mut words: Vec<String> = [
            "食べさせられなかった",
            "書いていなかった",
            "飲んでいなかった",
            "勉強しました",
            "来なかった",
            "行かなければならない",
            "これって",
            "美しくなかった",
            "静かでした",
            "テスト",
            "hello",
            "",
            "た",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        // Every rule's own suffix, alone and after a stem, reaches every
        // rule and the chains it starts.
        for r in RULES {
            words.push(r.suffix_in.to_string());
            words.push(format!("食べ{}", r.suffix_in));
            words.push(format!("書{}", r.suffix_in));
        }
        // One deinflector for every word: reuse must not leak between runs.
        let mut d = Deinflector::default();
        for w in &words {
            let fast: Vec<String> = d.run(w).map(str::to_owned).collect();
            assert_eq!(fast, reference(w), "forms of {w:?}");
        }
    }
}
