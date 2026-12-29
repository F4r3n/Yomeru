//! Whether a learner who taps a word gets its dictionary entry: ours against
//! other analyzers' (MeCab, Sudachi), on UD Japanese corpora labelled apart
//! from the Tanaka corpus. A report, run by
//! `.claude/skills/sentence-split/compare-analyzers.sh`.
//!
//! Where words split is a convention, so it isn't scored. For each content
//! word of the corpus (noun, verb, adjective, adverb, pronoun, that JMdict
//! has), the word an analyzer reads over it is:
//! - `word`: it starts there, and its dictionary form is the word's;
//! - `longer`: a longer word or expression JMdict lists, made of whole
//!   corpus words (その後 over 後), counted apart;
//! - wrong otherwise: `cut` (it starts or ends inside a corpus word),
//!   `joined` (over several, listed nowhere), `other` (another word) or
//!   `nothing`.
//!
//! `entry` is whether the entry shown is the right one (居る, not 要る, for
//! いる). We choose one ourselves; the others' is the first JMdict gives for
//! their normalized or dictionary form in their part of speech, words
//! usually written that way and common ones before the others.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    clippy::print_stderr
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use jmdict_core::segment::{Class, classes};
use jmdict_types::{ArchivedMisc, ArchivedWordEntry};
use sentence_core::Analyzer;
use sentence_testkit::{cut, joined, load_dicts, on_all_cores};

type Entry = &'static ArchivedWordEntry;

/// A corpus word (UniDic's short unit).
struct Unit {
    start: usize,
    end: usize,
    /// Its dictionary form in standard spelling (居る), and as written (いる).
    lemma: String,
    written: String,
    /// Not a particle, auxiliary or the like.
    content: bool,
    /// Scored.
    target: bool,
}

struct Sentence {
    text: String,
    units: Vec<Unit>,
}

/// A word an analyzer read.
struct Word {
    start: usize,
    end: usize,
    /// Its dictionary form, spelled as in the text.
    base: String,
    entry: Option<Entry>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Read {
    Word,
    Longer,
    Cut,
    Joined,
    Other,
    Nothing,
}

fn has_form(e: Entry, form: &str) -> bool {
    e.kanji_forms.iter().any(|k| k.text.as_str() == form)
        || e.reading_forms.iter().any(|r| r.text.as_str() == form)
}

/// The first `N` columns of a line.
fn columns<const N: usize>(line: &str) -> [&str; N] {
    let mut columns = line.split('\t');
    std::array::from_fn(|_| {
        columns
            .next()
            .unwrap_or_else(|| panic!("short line: {line}"))
    })
}

fn parse(conllu: &str) -> Vec<Sentence> {
    conllu
        .split("\n\n")
        .filter_map(|block| {
            let text = block.lines().find_map(|l| l.strip_prefix("# text = "))?;
            Some(Sentence {
                text: text.to_owned(),
                units: units(text, block),
            })
        })
        .collect()
}

/// The words of `text`, from its CoNLL-U `block`.
fn units(text: &str, block: &str) -> Vec<Unit> {
    let mut rest = text;
    let mut at = 0;
    let mut out = Vec::new();
    for l in block.lines().filter(|l| !l.starts_with('#')) {
        let [number, form, lemma, upos, xpos, _, _, relation, _, misc] = columns(l);
        if number.contains(['-', '.']) {
            continue;
        }
        let (gap, after) = rest
            .split_once(form)
            .unwrap_or_else(|| panic!("{form} not in {text}"));
        let start = at + gap.chars().count();
        at = start + form.chars().count();
        rest = after;
        let written = misc
            .split('|')
            .find_map(|f| f.strip_prefix("UnidicInfo="))
            .and_then(|f| f.split(',').nth(3))
            .unwrap_or(lemma);
        // Loanwords carry their origin: ガン-gun.
        let lemma = lemma.split('-').next().unwrap_or_default();
        let content = !matches!(upos, "ADP" | "AUX" | "SCONJ" | "PART" | "PUNCT" | "SYM")
            && relation != "fixed";
        let target = content
            // Not an affix.
            && !xpos.starts_with('接')
            && matches!(upos, "NOUN" | "VERB" | "ADJ" | "ADV" | "PRON")
            && lemma != "為る"
            && form.chars().all(japanese_utils::is_japanese)
            && !jmdict_core::lookup(lemma).is_empty();
        out.push(Unit {
            start,
            end: at,
            lemma: lemma.to_owned(),
            written: written.to_owned(),
            content,
            target,
        });
    }
    out
}

/// How `w` reads the unit `t` of `s`.
fn read(s: &Sentence, t: &Unit, w: Option<&Word>) -> Read {
    let Some(w) = w else {
        return Read::Nothing;
    };
    let listed = lookup(&w.base);
    if w.start == t.start
        && (w.base == t.written
            || w.base == t.lemma
            || listed.iter().any(|e| has_form(e, &t.lemma)))
    {
        return Read::Word;
    }
    let edge = |p: usize| s.units.iter().any(|u| u.start == p || u.end == p);
    if !edge(w.start) || !edge(w.end) || w.end < t.end || w.start > t.start {
        return Read::Cut;
    }
    // Longer: its dictionary form spells the text into a second corpus word
    // (本当に, となる of となった). 射る over い|た spells only the first.
    let base = narrow(&w.base);
    let spells = s
        .units
        .iter()
        .filter(|u| w.start < u.start && u.end <= w.end)
        .any(|u| base.starts_with(&narrow(cut(&s.text, w.start, u.start + 1 - w.start))));
    let whole = s
        .units
        .iter()
        .filter(|u| u.content && w.start <= u.start && u.end <= w.end);
    if spells && !listed.is_empty() {
        Read::Longer
    } else if whole.count() > 1 {
        Read::Joined
    } else {
        Read::Other
    }
}

/// Full-width ASCII as ASCII: the text's 1月 is JMdict's １月.
fn narrow(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// JMdict's entries for `form`, whatever the width of its digits.
fn lookup(form: &str) -> Vec<Entry> {
    let found = jmdict_core::lookup(form);
    if !found.is_empty() {
        return found;
    }
    let wide: String = form
        .chars()
        .map(|c| match c {
            '!'..='~' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect();
    jmdict_core::lookup(&wide)
}

/// Whether `e` is the entry of `t`: it has the standard spelling, or the
/// spelling written if kanji tell which word it is (挙げる, which UniDic
/// files under 上げる).
fn is_entry(e: Entry, t: &Unit) -> bool {
    has_form(e, &t.lemma)
        || (t.written.chars().any(japanese_utils::is_kanji) && has_form(e, &t.written))
        // Two entries for one word.
        || (t.lemma == "良い" && e.headword() == "いい")
}

/// Whether `e` is usually written like `base`: in kana only if it has no
/// kanji or JMdict says so (こと isn't 琴).
fn spelled_so(e: &Entry, base: &str) -> bool {
    base.chars().any(japanese_utils::is_kanji)
        || e.kanji_forms.is_empty()
        || e.senses.iter().any(|s| {
            s.misc
                .iter()
                .any(|m| matches!(m, ArchivedMisc::UsuallyKana))
        })
}

/// Whether JMdict tags `e` as a common word.
fn common(e: &Entry) -> bool {
    e.kanji_forms.iter().any(|k| !k.priorities.is_empty())
        || e.reading_forms.iter().any(|r| !r.priorities.is_empty())
}

/// The entry an app built on another analyzer would show for a word: the
/// likeliest of `normalized`'s spelled `base`, else of `base`'s.
fn likeliest(base: &str, normalized: &str, class: Option<Class>) -> Option<Entry> {
    let rank = |e: &Entry| {
        let fits = class.is_none_or(|c| classes(e).contains(c));
        (!fits, !spelled_so(e, base), !common(e))
    };
    lookup(normalized)
        .into_iter()
        .filter(|e| has_form(e, base))
        .min_by_key(rank)
        .or_else(|| lookup(base).into_iter().min_by_key(rank))
}

/// The words of a file `analyzers.py` wrote, by sentence.
fn load(path: &str, sentences: usize) -> Vec<Vec<Word>> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("can't read {path}: {e}"));
    let mut out = Vec::new();
    out.resize_with(sentences, Vec::new);
    for l in text.lines() {
        let [n, start, len, base, normalized, pos] = columns(l);
        let number = |s: &str| s.parse::<usize>().unwrap();
        let class = match pos {
            "動詞" => Some(Class::Verb),
            "形容詞" => Some(Class::Adjective),
            "形状詞" => Some(Class::NaAdjective),
            "副詞" => Some(Class::Adverb),
            "名詞" | "代名詞" => Some(Class::Noun),
            _ => None,
        };
        out[number(n)].push(Word {
            start: number(start),
            end: number(start) + number(len),
            base: base.to_owned(),
            entry: likeliest(base, normalized, class),
        });
    }
    out
}

fn shown(s: &Sentence, w: Option<&Word>) -> String {
    let Some(w) = w else {
        return "nothing".to_owned();
    };
    let text = cut(&s.text, w.start, w.end - w.start);
    let Some(e) = w.entry else {
        return format!("{text} = no entry");
    };
    let glosses = e
        .senses
        .iter()
        .take(2)
        .flat_map(|s| s.glosses.iter().take(2).map(|g| g.text.as_str()));
    format!("{text} = {}: {}", e.headword(), joined(glosses, "; "))
}

#[test]
#[ignore = "a report: run compare-analyzers.sh"]
fn against_other_analyzers() {
    let dict = load_dicts().expect("set JMDICT_BIN to a full jmdict.bin");
    let gold = std::env::var("UD_CONLLU").expect("set UD_CONLLU");
    let gold = parse(&std::fs::read_to_string(gold).unwrap());
    let dir = std::env::var("ANALYZERS_DIR").expect("set ANALYZERS_DIR");
    if let Ok(path) = std::env::var("SENTENCES_OUT") {
        std::fs::write(path, joined(gold.iter().map(|s| &s.text), "\n") + "\n").unwrap();
        return;
    }
    let ours = on_all_cores(&gold, |s| {
        let words = Analyzer::new(&dict).analyze(&s.text).words;
        words
            .into_iter()
            .map(|w| Word {
                start: w.start,
                end: w.start + w.len,
                base: w.base.to_string(),
                entry: w.entry,
            })
            .collect::<Vec<_>>()
    });
    let all = [
        ("ours", ours),
        ("mecab", load(&format!("{dir}/mecab.tsv"), gold.len())),
        ("sudachi", load(&format!("{dir}/sudachi.tsv"), gold.len())),
    ];
    let targets: usize = gold
        .iter()
        .map(|s| s.units.iter().filter(|u| u.target).count())
        .sum();
    eprintln!("{} sentences, {targets} content words", gold.len());
    let mut report = String::new();
    let mut tallies = vec![BTreeMap::<Read, usize>::new(); all.len()];
    let mut entries = vec![0; all.len()];
    for (n, s) in gold.iter().enumerate() {
        for t in s.units.iter().filter(|u| u.target) {
            let _ = write!(report, "{}\t{}\t{}", s.text, t.start, t.lemma);
            for (k, (_, words)) in all.iter().enumerate() {
                let w = words[n]
                    .iter()
                    .find(|w| w.start <= t.start && t.start < w.end);
                let r = read(s, t, w);
                *tallies[k].entry(r).or_default() += 1;
                let right = match r {
                    Read::Word => w.and_then(|w| w.entry).is_some_and(|e| is_entry(e, t)),
                    Read::Longer => true,
                    _ => false,
                };
                entries[k] += usize::from(right);
                let _ = write!(report, "\t{r:?}\t{}\t{}", u8::from(right), shown(s, w));
            }
            report.push('\n');
        }
    }
    eprintln!(
        "{:<9}{:>7}{:>8}{:>8} |{:>7}{:>8}{:>7}{:>9} |{:>13}",
        "", "word", "longer", "right", "cut", "joined", "other", "nothing", "right entry"
    );
    for (k, (name, _)) in all.iter().enumerate() {
        let pct = |n: usize| n as f64 * 100.0 / targets.max(1) as f64;
        let of = |r: Read| pct(tallies[k].get(&r).copied().unwrap_or(0));
        eprintln!(
            "{name:<9}{:>6.1}%{:>7.1}%{:>7.1}% |{:>6.1}%{:>7.1}%{:>6.1}%{:>8.1}% |{:>12.1}%",
            of(Read::Word),
            of(Read::Longer),
            of(Read::Word) + of(Read::Longer),
            of(Read::Cut),
            of(Read::Joined),
            of(Read::Other),
            of(Read::Nothing),
            pct(entries[k]),
        );
    }
    std::fs::write(format!("{dir}/report.tsv"), report).unwrap();
}
