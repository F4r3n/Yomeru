//! How well the breakdown finds the grammar of sentences it wasn't written
//! for: `data/grammar-real.txt`, Tatoeba sentences (held-out corpus tenth,
//! none an example of `grammar.toml`) with every grammar point a learner
//! would want shown, marked by hand. `grammar_breakdown` only knows each
//! example's one marked point, in forms the entry lists; this measures
//! recall on forms as they come and noise against a full gold set.
//!
//! ```sh
//! JMDICT_BIN=path/to/jmdict.bin cargo test --release -p sentence-core \
//!     --test grammar_real -- --ignored --nocapture
//! ```
//!
//! The file, one block per sentence:
//!
//! ```text
//! # 272962
//! 先生は私たちを順番に指名した。
//! は wa
//! を wo-particle
//! た@2 past-tense
//! ```
//!
//! A `#` line that isn't a sentence id is a comment. Each point is its
//! text in the sentence (`@n`: the nth time it occurs)
//! and the ids that name it, `/` between homographs any of which is right.
//! A match counts as right if it shares an id with a point it overlaps;
//! every other match is noise.

#![allow(
    clippy::unwrap_used,
    clippy::print_stderr,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    clippy::expect_used,
    clippy::print_stdout
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use grammar_core::GrammarDict;
use sentence_core::{Analyzer, GrammarMatch};

#[allow(dead_code)] // each test uses its part
mod common;

const GOLD: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/grammar-real.txt");

struct Point {
    start: usize,
    len: usize,
    ids: Vec<String>,
}

struct Sentence {
    id: String,
    text: String,
    points: Vec<Point>,
}

/// Char position of the `nth` (from 1) occurrence of `needle` in `hay`.
fn find_nth(hay: &[char], needle: &[char], nth: usize) -> Option<usize> {
    (0..=hay.len().checked_sub(needle.len())?)
        .filter(|&i| hay[i..i + needle.len()] == *needle)
        .nth(nth.checked_sub(1)?)
}

fn parse(text: &str) -> Vec<Sentence> {
    let mut out: Vec<Sentence> = Vec::new();
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    while let Some(l) = lines.next() {
        if let Some(rest) = l.strip_prefix('#') {
            // `# 272962` opens a sentence; any other `#` line is a comment.
            let id = rest.trim();
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let text = lines.next().unwrap_or_else(|| panic!("{id}: no sentence"));
            out.push(Sentence {
                id: id.to_owned(),
                text: text.to_owned(),
                points: Vec::new(),
            });
            continue;
        }
        let s = out
            .last_mut()
            .unwrap_or_else(|| panic!("a point before a sentence: {l}"));
        let (surface, ids) = l
            .split_once(' ')
            .unwrap_or_else(|| panic!("{}: no id in {l}", s.id));
        let (surface, nth) = match surface.split_once('@') {
            Some((t, n)) => (t, n.parse().unwrap()),
            None => (surface, 1),
        };
        let chars: Vec<char> = s.text.chars().collect();
        let needle: Vec<char> = surface.chars().collect();
        let start = find_nth(&chars, &needle, nth)
            .unwrap_or_else(|| panic!("{}: {surface}@{nth} not in {}", s.id, s.text));
        s.points.push(Point {
            start,
            len: needle.len(),
            ids: ids.split('/').map(str::to_owned).collect(),
        });
    }
    out
}

fn shares(m: &GrammarMatch, p: &Point) -> bool {
    m.start < p.start + p.len
        && p.start < m.start + m.len
        && m.entries
            .iter()
            .any(|e| p.ids.iter().any(|i| i == e.id.as_str()))
}

fn analyzer_dict() -> GrammarDict {
    common::load_dicts().expect("set JMDICT_BIN to a full jmdict.bin")
}

/// Recall and noise on `data/grammar-real.txt` (or `GRAMMAR_REAL_FILE`).
/// `GRAMMAR_REAL_REPORT=path` writes each missed point and each noise
/// match.
///
/// `GRAMMAR_REAL_SETS=real,news,news2` scores `data/grammar-<set>.txt` of
/// each instead, all at once, its lines after the set's name; a `{}` in
/// `GRAMMAR_REAL_REPORT` is the set's name.
#[test]
#[ignore = "needs JMDICT_BIN (a `full` build); a report: run with --ignored --nocapture"]
fn grammar_on_real_sentences() {
    let dict = analyzer_dict();
    let write = |set: &str, report: &str| {
        if let Ok(path) = std::env::var("GRAMMAR_REAL_REPORT") {
            std::fs::write(path.replace("{}", set), report).unwrap();
        }
    };
    let Ok(sets) = std::env::var("GRAMMAR_REAL_SETS") else {
        // GRAMMAR_REAL_FILE: another file in the same format, to score a part.
        let file = std::env::var("GRAMMAR_REAL_FILE").unwrap_or_else(|_| GOLD.to_owned());
        let (summary, report) = score(&dict, &file);
        eprint!("{summary}");
        write("real", &report);
        return;
    };
    let sets: Vec<&str> = sets.split(',').collect();
    let scores = common::on_all_cores(&sets, |set| {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data");
        score(&dict, &format!("{data}/grammar-{set}.txt"))
    });
    for (set, (summary, report)) in sets.iter().zip(&scores) {
        for line in summary.lines() {
            eprintln!("{set}: {line}");
        }
        write(set, report);
    }
}

/// The scores on the gold sentences of `file`, and the report of each
/// missed point and noise match.
fn score(dict: &GrammarDict, file: &str) -> (String, String) {
    let analyzer = Analyzer::new(dict);
    let ids: Vec<String> = dict.entries().map(|e| e.id.to_string()).collect();
    let gold = parse(&std::fs::read_to_string(file).unwrap());
    for s in &gold {
        for p in &s.points {
            for id in &p.ids {
                assert!(ids.contains(id), "{}: no grammar point {id}", s.id);
            }
        }
    }
    let (mut points, mut exact, mut found, mut matches, mut right) = (0, 0, 0, 0, 0);
    let mut missed_by_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut noise_by_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut report = String::new();
    let cut = |s: &str, a: usize, n: usize| -> String { s.chars().skip(a).take(n).collect() };
    for s in &gold {
        let b = analyzer.analyze(&s.text);
        for p in &s.points {
            points += 1;
            if b.grammar
                .iter()
                .any(|m| (m.start, m.len) == (p.start, p.len) && shares(m, p))
            {
                exact += 1;
            }
            if b.grammar.iter().any(|m| shares(m, p)) {
                found += 1;
            } else {
                *missed_by_id.entry(p.ids.join("/")).or_default() += 1;
                let _ = writeln!(
                    report,
                    "missed\t{}\t{}\t{}\t{}",
                    s.id,
                    cut(&s.text, p.start, p.len),
                    p.ids.join("/"),
                    s.text
                );
            }
        }
        for m in &b.grammar {
            matches += 1;
            if s.points.iter().any(|p| shares(m, p)) {
                right += 1;
            } else {
                let names: Vec<&str> = m.entries.iter().map(|e| e.id.as_str()).collect();
                *noise_by_id.entry(names.join("/")).or_default() += 1;
                let _ = writeln!(
                    report,
                    "noise\t{}\t{}\t{}\t{}",
                    s.id,
                    cut(&s.text, m.start, m.len),
                    names.join("/"),
                    s.text
                );
            }
        }
    }
    let mut summary = String::new();
    let pct = |a: usize, b: usize| a as f64 * 100.0 / b.max(1) as f64;
    let _ = writeln!(
        summary,
        "{} sentences, {points} points: found {:.1}% (exact span {:.1}%), missed {}",
        gold.len(),
        pct(found, points),
        pct(exact, points),
        points - found
    );
    let _ = writeln!(
        summary,
        "{matches} matches: right {:.1}%, noise {} ({:.2} per sentence)",
        pct(right, matches),
        matches - right,
        (matches - right) as f64 / gold.len().max(1) as f64
    );
    let top = |m: &BTreeMap<String, usize>| {
        let mut v: Vec<_> = m.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        v.iter()
            .take(12)
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(summary, "most missed: {}", top(&missed_by_id));
    let _ = writeln!(summary, "most noise:  {}", top(&noise_by_id));
    (summary, report)
}

/// Every match on each sentence of `GRAMMAR_REAL_INPUT` (`id\tsentence`
/// lines), as `id\tstart\tlen\ttext\tids\tpatterns`, for marking the gold
/// set by hand.
#[test]
#[ignore = "tool: GRAMMAR_REAL_INPUT=… JMDICT_BIN=… cargo test … grammar_real_candidates -- --ignored --nocapture"]
fn grammar_real_candidates() {
    let dict = analyzer_dict();
    let analyzer = Analyzer::new(&dict);
    let input = std::fs::read_to_string(std::env::var("GRAMMAR_REAL_INPUT").unwrap()).unwrap();
    let mut out = String::new();
    for line in input.lines() {
        let Some((id, text)) = line.split_once('\t') else {
            continue;
        };
        let b = analyzer.analyze(text);
        let words: Vec<String> = b
            .words
            .iter()
            .map(|w| text.chars().skip(w.start).take(w.len).collect())
            .collect();
        let _ = writeln!(out, "{id}\twords\t{}", words.join("|"));
        for m in &b.grammar {
            let ids: Vec<&str> = m.entries.iter().map(|e| e.id.as_str()).collect();
            let pats: Vec<&str> = m.entries.iter().map(|e| e.pattern.as_str()).collect();
            let _ = writeln!(
                out,
                "{id}\t{}\t{}\t{}\t{}\t{}",
                m.start,
                m.len,
                text.chars().skip(m.start).take(m.len).collect::<String>(),
                ids.join("/"),
                pats.join("/")
            );
        }
    }
    print!("{out}");
}
