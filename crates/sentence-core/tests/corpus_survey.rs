//! The breakdown over a large unmarked corpus, for what to look at: no
//! reference split, so it ranks signs of trouble instead of scoring.
//!
//! ```sh
//! CORPUS=path/to/sentences.txt JMDICT_BIN=path/to/jmdict.bin cargo test --release \
//!     -p sentence-core --test corpus_survey -- --ignored --nocapture
//! ```
//!
//! `CORPUS_SAMPLE` sets how many lines (default 100,000), picked by the hash
//! of the line, so duplicates count once and the sample is the same every
//! run. `CORPUS_REPORT` names the report (default `target/corpus-survey.txt`).
//! The report quotes the corpus: keep it out of the repo.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::cast_precision_loss
)]

#[allow(dead_code)] // Only `load_dicts`.
mod common;

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use jmdict_core::segment::Word;
use jmdict_types::Class;
use sentence_core::Analyzer;

/// The longest text the server's breakdown takes, in chars.
const MAX_CHARS: usize = 256;
/// Examples kept per key.
const EXAMPLES: usize = 3;
/// Rows per section of the report.
const ROWS: usize = 80;

/// A count with its first sentences.
#[derive(Default)]
struct Tally {
    count: usize,
    examples: Vec<String>,
}

impl Tally {
    fn add(&mut self, example: &str) {
        self.count += 1;
        if self.examples.len() < EXAMPLES {
            self.examples.push(example.to_owned());
        }
    }

    fn merge(&mut self, other: Tally) {
        self.count += other.count;
        let room = EXAMPLES.saturating_sub(self.examples.len());
        self.examples.extend(other.examples.into_iter().take(room));
    }
}

#[derive(Default)]
struct Survey {
    sentences: usize,
    total: Duration,
    panics: Vec<(String, String)>,
    slowest: Vec<(Duration, String)>,
    unknown: HashMap<String, Tally>,
    stray: HashMap<String, Tally>,
    /// Sentences each point is found in.
    grammar: HashMap<String, Tally>,
}

impl Survey {
    fn merge(&mut self, other: Survey) {
        self.sentences += other.sentences;
        self.total += other.total;
        self.panics.extend(other.panics);
        self.slowest.extend(other.slowest);
        for (mine, theirs) in [
            (&mut self.unknown, other.unknown),
            (&mut self.stray, other.stray),
            (&mut self.grammar, other.grammar),
        ] {
            for (k, t) in theirs {
                mine.entry(k).or_default().merge(t);
            }
        }
    }

    fn keep_slowest(&mut self) {
        self.slowest.sort_by_key(|a| std::cmp::Reverse(a.0));
        self.slowest.truncate(ROWS);
    }
}

fn surface(chars: &[char], w: &Word) -> String {
    chars[w.start..w.start + w.len].iter().collect()
}

/// Japanese text no word covers, but katakana (names, loanwords).
fn unknown_key(chars: &[char], w: &Word) -> Option<String> {
    let s = surface(chars, w);
    (w.entry.is_none()
        && s.chars().any(japanese_utils::is_japanese)
        && !s
            .chars()
            .all(|c| japanese_utils::is_katakana(c) || c == 'ー'))
    .then_some(s)
}

/// One hiragana read as a content word: often a cut in the wrong place.
fn stray_key(chars: &[char], w: &Word) -> Option<String> {
    let s = surface(chars, w);
    let content = !matches!(
        w.class,
        Class::Particle | Class::Auxiliary | Class::Interjection
    );
    (w.len == 1 && content && s.chars().all(japanese_utils::is_hiragana))
        .then(|| format!("{s} as {} ({:?})", w.base, w.class))
}

fn survey(analyzer: &Analyzer<'_>, lines: &[&str]) -> Survey {
    let mut out = Survey::default();
    for &line in lines {
        let t = Instant::now();
        let b = match catch_unwind(AssertUnwindSafe(|| analyzer.analyze(line))) {
            Ok(b) => b,
            Err(e) => {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                out.panics.push((line.to_owned(), msg));
                continue;
            }
        };
        let took = t.elapsed();
        out.sentences += 1;
        out.total += took;
        out.slowest.push((took, line.to_owned()));
        if out.slowest.len() > 4 * ROWS {
            out.keep_slowest();
        }
        let chars: Vec<char> = line.chars().collect();
        for w in &b.words {
            if let Some(k) = unknown_key(&chars, w) {
                out.unknown.entry(k).or_default().add(line);
            }
            if let Some(k) = stray_key(&chars, w) {
                out.stray.entry(k).or_default().add(line);
            }
        }
        let ids: HashSet<&str> = b
            .grammar
            .iter()
            .flat_map(|m| m.entries.iter().map(|e| e.id.as_str()))
            .collect();
        for id in ids {
            out.grammar.entry(id.to_owned()).or_default().add(line);
        }
    }
    out.keep_slowest();
    out
}

/// About `want` distinct lines of `text`, each kept when its hash falls on
/// the step: the same lines every run, a duplicate kept once.
fn sample(text: &str, want: usize) -> Vec<&str> {
    let lines = text.lines().map(str::trim).filter(|l| {
        let n = l.chars().count();
        n > 1 && n <= MAX_CHARS && l.chars().any(japanese_utils::is_japanese)
    });
    let step = (text.lines().count() / want.max(1)).max(1) as u64;
    let mut seen = HashSet::new();
    lines
        .filter(|l| {
            let mut h = DefaultHasher::new();
            l.hash(&mut h);
            h.finish().is_multiple_of(step)
        })
        .filter(|l| seen.insert(*l))
        .collect()
}

fn section(
    out: &mut String,
    title: &str,
    tallies: &HashMap<String, Tally>,
    per: usize,
    rows: usize,
) {
    let mut sorted: Vec<_> = tallies.iter().collect();
    sorted.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(a.0.cmp(b.0)));
    writeln!(out, "\n== {title} ({} kinds)", sorted.len()).unwrap();
    for (k, t) in sorted.into_iter().take(rows) {
        let rate = t.count as f64 * 1000.0 / per.max(1) as f64;
        writeln!(out, "{:>7} {rate:>7.2}‰  {k}", t.count).unwrap();
        for e in &t.examples {
            writeln!(out, "                  | {e}").unwrap();
        }
    }
}

#[test]
#[ignore = "needs CORPUS and JMDICT_BIN, a full jmdict.bin"]
fn corpus_survey() {
    let dict = common::load_dicts().expect("set JMDICT_BIN to a full jmdict.bin");
    let path = std::env::var("CORPUS").expect("set CORPUS to a text file, a sentence per line");
    let want = std::env::var("CORPUS_SAMPLE")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(100_000);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("can't read {path}: {e}"));
    let lines = sample(&text, want);
    eprintln!("{} lines sampled", lines.len());

    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = lines.len().div_ceil(threads).max(1);
    let started = Instant::now();
    let mut all = Survey::default();
    std::thread::scope(|s| {
        let handles: Vec<_> = lines
            .chunks(chunk)
            .map(|c| s.spawn(|| survey(&Analyzer::new(&dict), c)))
            .collect();
        for h in handles {
            all.merge(h.join().expect("a survey thread panicked"));
        }
    });
    all.keep_slowest();

    let mut out = String::new();
    let n = all.sentences;
    let mean = all.total.as_secs_f64() * 1000.0 / n.max(1) as f64;
    writeln!(
        out,
        "{n} sentences in {:.1}s on {threads} threads; {mean:.2} ms per sentence; {} panics",
        started.elapsed().as_secs_f64(),
        all.panics.len()
    )
    .unwrap();
    writeln!(out, "\n== panics").unwrap();
    for (line, msg) in &all.panics {
        writeln!(out, "{msg}\n    | {line}").unwrap();
    }
    writeln!(out, "\n== slowest").unwrap();
    for (d, line) in &all.slowest {
        writeln!(out, "{:>8.2} ms  {line}", d.as_secs_f64() * 1000.0).unwrap();
    }
    section(
        &mut out,
        "text no word covers (not katakana)",
        &all.unknown,
        n,
        ROWS,
    );
    section(
        &mut out,
        "one hiragana as a content word",
        &all.stray,
        n,
        ROWS,
    );
    // Every point: a rare one found often is noise.
    section(
        &mut out,
        "grammar points, sentences found in",
        &all.grammar,
        n,
        usize::MAX,
    );

    let report = std::env::var("CORPUS_REPORT").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/corpus-survey.txt"
        )
        .to_owned()
    });
    std::fs::write(&report, &out).unwrap_or_else(|e| panic!("can't write {report}: {e}"));
    eprintln!("{}", out.lines().next().unwrap_or_default());
    eprintln!("report in {report}");
}
