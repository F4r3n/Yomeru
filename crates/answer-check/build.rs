//! Turns `data/word-families.tsv` into the static table of `politeness`. A
//! malformed line fails the build, naming the file and line, instead of
//! being skipped at runtime.

// A build script reports a broken input by panicking: cargo shows the message.
#![allow(clippy::panic, clippy::expect_used)]

use std::path::{Path, PathBuf};

/// The values of `data/word-families.tsv`'s columns, and the variants of
/// `WordRegister` and `Respect` they become.
const REGISTERS: [(&str, &str); 4] = [
    ("rough", "Rough"),
    ("casual", "Casual"),
    ("neutral", "Neutral"),
    ("formal", "Formal"),
];
const RESPECTS: [(&str, &str); 3] = [
    ("-", "Plain"),
    ("honorific", "Honorific"),
    ("humble", "Humble"),
];

fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let path = out.join("word_families.rs");
    std::fs::write(&path, word_families(&data.join("word-families.tsv")))
        .unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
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

/// The `Member`s, sorted by entry; a family is its number in the file.
fn word_families(path: &Path) -> String {
    let mut names: Vec<String> = Vec::new();
    // (entry id, family, the rest as code)
    let mut words: Vec<(u32, usize, String)> = Vec::new();
    for (n, line) in data_lines(path) {
        let fail = |what: &str| -> ! { panic!("{}:{n}: {what}: {line:?}", path.display()) };
        let cols: Vec<&str> = line.split('\t').collect();
        let [family, register, respect, speaker, seq, word] = cols[..] else {
            fail("expected 6 tab-separated columns")
        };
        let Some((_, register)) = REGISTERS.iter().find(|(name, _)| *name == register) else {
            fail("unknown register")
        };
        let Some((_, respect)) = RESPECTS.iter().find(|(name, _)| *name == respect) else {
            fail("unknown respect")
        };
        let masculine = match speaker {
            "masculine" => true,
            "-" => false,
            _ => fail("unknown speaker"),
        };
        let Ok(seq) = seq.parse::<u32>() else {
            fail("the entry id isn't a number")
        };
        if names.last().is_none_or(|last| last != family) {
            if names.iter().any(|f| f == family) {
                fail("the family's lines must be together");
            }
            names.push(family.to_owned());
        }
        let family = names.len() - 1;
        if words.iter().any(|(s, f, _)| (*s, *f) == (seq, family)) {
            fail("the word is in the family twice");
        }
        let (word, also) = word.split_once(' ').unwrap_or((word, ""));
        words.push((
            seq,
            family,
            format!(
                "also: {also:?}, with_suru: {}, tone: Tone {{ register: WordRegister::{register}, \
                 respect: Respect::{respect}, masculine: {masculine} }}",
                word.ends_with("する")
            ),
        ));
    }
    words.sort_unstable();
    let mut code = String::from("const FAMILIES: &[Member] = &[\n");
    for (seq, family, rest) in words {
        code += &format!("    Member {{ entry: {seq}, family: {family}, {rest} }},\n");
    }
    code += "];\n";
    code
}
