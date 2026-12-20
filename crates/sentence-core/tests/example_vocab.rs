//! The vocabulary of `grammar.toml`'s examples against each point's level:
//! a word from a harder JLPT list than the point (N2 vocabulary in an N5
//! example) makes the example harder than the grammar it teaches.
//!
//! ```sh
//! JMDICT_BIN=path/to/jmdict.bin cargo test --release -p sentence-core \
//!     --test example_vocab -- --ignored --nocapture
//! ```
//!
//! Writes `target/example-vocab.txt`: per example, the words above the
//! point's level and the kanji words on no JLPT list. The highlighted
//! pattern itself is skipped.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

#[allow(dead_code)] // Only `load_dicts`.
mod common;

use std::collections::HashMap;
use std::fmt::Write as _;

use grammar_core::types::{Jlpt, Span, plain};
use japanese_utils::{is_kanji, is_katakana};
use jmdict_core::segment::Class;
use sentence_core::Analyzer;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// JMdict id → JLPT level index (0 = N5 … 4 = N1).
fn jlpt_words() -> HashMap<u32, usize> {
    let text = std::fs::read_to_string(format!("{ROOT}/data/jlpt-words.tsv")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let (seq, level) = l.split_once('\t')?;
            let i = Jlpt::ALL.iter().position(|l| l.as_str() == level)?;
            Some((seq.parse().ok()?, i))
        })
        .collect()
}

/// Grammar words, which the lists level oddly (と and さん on N1).
const SKIP: [Class; 6] = [
    Class::Particle,
    Class::Auxiliary,
    Class::Prefix,
    Class::Suffix,
    Class::Conjunction,
    Class::Interjection,
];

/// Words the lists level far above where learners meet them, by base form.
const QUIRKS: &[(&str, usize)] = &[
    ("すぐ", 0),
    ("直ぐ", 0),
    ("日本", 0),
    ("何か", 0),
    ("何も", 0),
    ("すみません", 0),
    ("済みません", 0),
    ("酒", 0),
    ("高", 0), // 高すぎる splits as 高 + すぎる.
    ("ずっと", 1),
    ("実", 1),
    ("混む", 1),
    ("間違う", 1),
    ("まちがう", 1),
    ("まま", 1),
    ("ねん", 0), // Kansai's のだ.
    ("先に", 0),
    ("何分", 0),
    ("ごめん", 0),
    ("個", 0),
    ("田", 0), // 田中 and 山田 split.
    ("何より", 2),
    ("何と", 2),
    ("なんと", 2),
    ("携帯", 2),
    ("主", 2),
];

#[test]
#[ignore = "needs JMDICT_BIN, a full jmdict.bin"]
fn example_vocab() {
    let dict = common::load_dicts().expect("set JMDICT_BIN to a full jmdict.bin");
    let levels = jlpt_words();
    let analyzer = Analyzer::new(&dict);

    let mut out = String::from("# id\tpoint\tkey\tgap\tabove (word level)\tunlisted\tsentence\n");
    // [point level][gap] counts; gap 0 = nothing above the point.
    let mut tally = [[0usize; 5]; 5];
    let mut rows = Vec::new();
    for e in dict.entries() {
        let point = e.jlpt as usize;
        for ex in &e.examples {
            let text = plain(&ex.ja);
            let mut marked = Vec::new();
            let mut at = 0;
            for s in &ex.ja {
                let n = s.text().chars().count();
                if let Span::Highlight { .. } = s {
                    marked.push((at, at + n));
                }
                at += n;
            }
            let b = analyzer.analyze(&text);
            let chars: Vec<char> = text.chars().collect();
            let mut above = Vec::new();
            let mut unlisted = Vec::new();
            let mut gap = 0;
            for w in &b.words {
                let (ws, we) = (w.start, w.start + w.len);
                if marked.iter().any(|&(s, e)| ws < e && s < we) {
                    continue;
                }
                let Some(entry) = w.entry else { continue };
                if SKIP.contains(&w.class) {
                    continue;
                }
                let surface: String = chars[ws..we].iter().collect();
                // Loanwords, which the lists level oddly (ヒント on N1).
                if surface.chars().all(is_katakana) {
                    continue;
                }
                let quirk = QUIRKS.iter().find(|q| q.0 == w.base).map(|q| q.1);
                // A noun may be a verb's stem (作り in 作り始めた).
                let stems = deinflect::deinflect(&format!("{surface}ます"))
                    .into_iter()
                    .flat_map(|d| jmdict_core::lookup(&d.text));
                // The easiest list a homograph is on: the list's choice of
                // entry for すぐ or あの isn't always the one the lattice reads.
                let level = std::iter::once(entry)
                    .chain(jmdict_core::lookup(&w.base))
                    .chain(stems)
                    .filter_map(|e| levels.get(&e.sequence.to_native()).copied())
                    .chain(quirk)
                    .min();
                match level.as_ref() {
                    Some(&l) if l > point => {
                        gap = gap.max(l - point);
                        above.push(format!("{surface}({})", Jlpt::ALL[l]));
                    }
                    Some(_) => {}
                    None if surface.chars().any(is_kanji) => unlisted.push(surface),
                    None => {}
                }
            }
            tally[point][gap] += 1;
            if gap > 0 || !unlisted.is_empty() {
                rows.push((
                    gap,
                    format!(
                        "{}\t{}\t{}\t{gap}\t{}\t{}\t{text}\n",
                        e.id,
                        e.jlpt,
                        ex.key,
                        above.join(" "),
                        unlisted.join(" "),
                    ),
                ));
            }
        }
    }
    // Worst first; file order within a gap.
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    for (_, r) in rows {
        out.push_str(&r);
    }

    eprintln!("examples by point level and gap (levels above the point):");
    eprintln!("       gap0  gap1  gap2  gap3  gap4");
    for (i, row) in tally.iter().enumerate() {
        let mut line = format!("{}  ", Jlpt::ALL[i]);
        for n in row {
            write!(line, "{n:>6}").unwrap();
        }
        eprintln!("{line}");
    }
    let path = format!("{ROOT}/target/example-vocab.txt");
    std::fs::write(&path, out).unwrap();
    eprintln!("report: {path}");
}
