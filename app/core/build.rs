//! Turns `data/kanji-groups.tsv`, `data/jlpt-words.tsv` and
//! `data/word-particles.tsv` into static tables for `kanji_groups`,
//! `word_groups` and `word_patterns`. A malformed line fails the build,
//! naming the file and line, instead of being skipped at runtime.

// A build script reports a broken input by panicking: cargo shows the message.
#![allow(clippy::panic, clippy::expect_used)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// KANJIDIC's grade numbers and the `Grade` variants they become, in
/// `Grade::ALL` order.
const GRADES: [(&str, &str); 8] = [
    ("1", "G1"),
    ("2", "G2"),
    ("3", "G3"),
    ("4", "G4"),
    ("5", "G5"),
    ("6", "G6"),
    ("8", "Secondary"),
    ("9", "Name"),
];

/// The JLPT levels as written, which are also the `Jlpt` variant names.
const LEVELS: [&str; 5] = ["N5", "N4", "N3", "N2", "N1"];

fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    write(
        &out.join("kanji_groups.rs"),
        &kanji_groups(&data.join("kanji-groups.tsv")),
    );
    write(
        &out.join("word_groups.rs"),
        &word_groups(&data.join("jlpt-words.tsv")),
    );
    write(
        &out.join("word_patterns.rs"),
        &word_patterns(&data.join("word-particles.tsv")),
    );
}

/// The data lines of `path` with their 1-based line numbers, skipping `#`
/// comments. Marks the file for rebuilds.
fn data_lines(path: &Path) -> Vec<(usize, String)> {
    println!("cargo::rerun-if-changed={}", path.display());
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.starts_with('#'))
        .map(|(i, l)| (i + 1, l.to_owned()))
        .collect()
}

fn write(path: &Path, code: &str) {
    std::fs::write(path, code).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

fn kanji_groups(path: &Path) -> String {
    // (KANJIDIC grade, `Grade` variant, its kanji)
    let mut by_grade: Vec<(&str, &str, Vec<char>)> =
        GRADES.iter().map(|&(g, v)| (g, v, Vec::new())).collect();
    let mut grade_of: Vec<(char, &str)> = Vec::new();
    let mut ranked: Vec<(u16, char)> = Vec::new();
    let mut seen = HashSet::new();
    let mut ranks = HashSet::new();
    for (n, line) in data_lines(path) {
        let fail = |what: String| -> ! { panic!("{}:{n}: {what}: {line:?}", path.display()) };
        let cols: Vec<&str> = line.split('\t').collect();
        let [kanji, grade, rank] = cols[..] else {
            fail(format!(
                "expected 3 tab-separated columns, found {}",
                cols.len()
            ))
        };
        let mut chars = kanji.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            fail("the first column must be a single kanji".into())
        };
        if !seen.insert(c) {
            fail(format!("{c} is listed twice"));
        }
        if grade.is_empty() && rank.is_empty() {
            fail("neither a grade nor a rank".into());
        }
        if !grade.is_empty() {
            let Some((_, variant, list)) = by_grade.iter_mut().find(|(g, _, _)| *g == grade) else {
                fail(format!("unknown grade {grade:?}"))
            };
            list.push(c);
            grade_of.push((c, *variant));
        }
        if !rank.is_empty() {
            let r: u16 = match rank.parse() {
                Ok(r) if r > 0 => r,
                _ => fail(format!("rank {rank:?} isn't a positive number")),
            };
            if !ranks.insert(r) {
                fail(format!("rank {r} is used twice"));
            }
            ranked.push((r, c));
        }
    }
    grade_of.sort_unstable();
    ranked.sort_unstable();

    let mut code = String::new();
    for (_, variant, kanji) in &by_grade {
        code += &format!(
            "const KANJI_{}: &[char] = &{kanji:?};\n",
            variant.to_uppercase()
        );
    }
    code += "const GRADE_OF: &[(char, Grade)] = &[\n";
    for (c, variant) in &grade_of {
        code += &format!("    ({c:?}, Grade::{variant}),\n");
    }
    code += "];\n";
    let by_rank: Vec<char> = ranked.into_iter().map(|(_, c)| c).collect();
    code += &format!("const BY_RANK: &[char] = &{by_rank:?};\n");
    code
}

fn word_groups(path: &Path) -> String {
    let mut by_use: Vec<u32> = Vec::new();
    let mut by_level: Vec<(&str, Vec<u32>)> = LEVELS.iter().map(|&l| (l, Vec::new())).collect();
    let mut level_of: Vec<(u32, &str)> = Vec::new();
    let mut seen = HashSet::new();
    for (n, line) in data_lines(path) {
        let fail = |what: String| -> ! { panic!("{}:{n}: {what}: {line:?}", path.display()) };
        let cols: Vec<&str> = line.split('\t').collect();
        let [seq, level] = cols[..] else {
            fail(format!(
                "expected 2 tab-separated columns, found {}",
                cols.len()
            ))
        };
        let Ok(seq) = seq.parse::<u32>() else {
            fail(format!("entry id {seq:?} isn't a number"))
        };
        if !seen.insert(seq) {
            fail(format!("entry {seq} is listed twice"));
        }
        let Some((name, list)) = by_level.iter_mut().find(|(l, _)| *l == level) else {
            fail(format!("unknown JLPT level {level:?}"))
        };
        by_use.push(seq);
        list.push(seq);
        level_of.push((seq, *name));
    }
    level_of.sort_unstable();

    let mut code = String::new();
    for (level, words) in &by_level {
        code += &format!("const WORDS_{level}: &[u32] = &{words:?};\n");
    }
    code += "const LEVEL_OF: &[(u32, Jlpt)] = &[\n";
    for (seq, level) in &level_of {
        code += &format!("    ({seq}, Jlpt::{level}),\n");
    }
    code += "];\n";
    code += &format!("const BY_USE: &[u32] = &{by_use:?};\n");
    code
}

/// Particles a pattern can mark.
const PARTICLES: [&str; 7] = ["に", "を", "と", "へ", "から", "が", "で"];
/// Patterns a word can have: they all show on its card.
const MAX_PATTERNS: usize = 3;

/// The `WordPattern`s of each entry, sorted by entry.
fn word_patterns(path: &Path) -> String {
    let mut words: std::collections::BTreeMap<u32, Vec<String>> = Default::default();
    let mut last = None;
    for (n, line) in data_lines(path) {
        let fail = |what: &str| -> ! { panic!("{}:{n}: {what}: {line:?}", path.display()) };
        let cols: Vec<&str> = line.split('\t').collect();
        let [seq, _word, pattern, meaning] = cols[..] else {
            fail("expected 4 tab-separated columns")
        };
        let Ok(seq) = seq.parse::<u32>() else {
            fail("the entry id isn't a number")
        };
        if last != Some(seq) && words.contains_key(&seq) {
            fail("the word's lines must be together");
        }
        last = Some(seq);
        // 試験{に}合格する: text, then each {particles}text.
        let mut pieces = pattern.split('{');
        let noun = pieces.next().unwrap_or_default();
        if noun.is_empty() || noun.contains('}') || meaning.is_empty() {
            fail("expected a noun first, and a meaning");
        }
        let mut parts = format!("Part::Text({noun:?})");
        let mut marked = false;
        for piece in pieces {
            let Some((particles, text)) = piece.split_once('}') else {
                fail("unclosed {")
            };
            let particles: Vec<&str> = particles.split('/').collect();
            if text.is_empty() || !particles.iter().all(|p| PARTICLES.contains(p)) {
                fail("unknown particle, or no text after it");
            }
            parts += &format!(", Part::Particles(&{particles:?}), Part::Text({text:?})");
            marked = true;
        }
        if !marked {
            fail("no {particle}");
        }
        let list = words.entry(seq).or_default();
        if list.len() == MAX_PATTERNS {
            fail("too many patterns for one word");
        }
        list.push(format!(
            "WordPattern {{ parts: &[{parts}], meaning: {meaning:?} }}"
        ));
    }
    let mut code = String::from("const PATTERNS: &[(u32, &[WordPattern])] = &[\n");
    for (seq, list) in &words {
        code += &format!("    ({seq}, &[{}]),\n", list.join(", "));
    }
    code += "];\n";
    code
}
