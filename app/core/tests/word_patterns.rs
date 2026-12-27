//! `data/word-particles.tsv` against the dictionary and the examples.
//!
//! ```sh
//! JMDICT_BIN=extension/data/jmdict.bin cargo test --release -p yomeru-core \
//!     --test word_patterns -- --ignored --nocapture
//! ```

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout
)]

use yomeru_core::word_patterns::{particle_before, patterns_first, patterns_of};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Every id is the entry its line names, and the first examples of each
/// word, the particle found in brackets, to read through.
#[test]
#[ignore = "needs JMDICT_BIN and extension/data/examples.bin"]
fn the_patterns_name_their_entries() {
    let root = std::path::Path::new(ROOT);
    let path = root.join(std::env::var("JMDICT_BIN").expect("set JMDICT_BIN"));
    jmdict_core::init(&std::fs::read(path).unwrap()).unwrap();
    examples_core::init_from_bytes(
        &std::fs::read(root.join("extension/data/examples.bin")).unwrap(),
    )
    .unwrap();

    let text = std::fs::read_to_string(root.join("data/word-particles.tsv")).unwrap();
    let mut last = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<&str> = line.split('\t').collect();
        let seq: u32 = c[0].parse().unwrap();
        if seq == last {
            continue;
        }
        last = seq;
        let label = jmdict_core::word_label(seq)
            .unwrap()
            .unwrap_or_else(|| panic!("no entry: {line}"));
        // Kana for a word usually written so (いる for 要る).
        let e = jmdict_core::lookup_by_sequence(seq).unwrap();
        assert!(
            e.kanji_forms.iter().any(|k| k.text == c[1])
                || e.reading_forms.iter().any(|r| r.text == c[1]),
            "{line}: {}",
            label.headword
        );

        let patterns = patterns_of(seq);
        let found = examples_core::lookup(&label.headword, 20);
        let total = found.len();
        println!("{} ({total})", label.headword);
        for ex in patterns_first(patterns, found).iter().take(5) {
            let start = ex.mark.map_or(0, |(s, _)| s as usize);
            let before: String = ex.japanese.chars().take(start).collect();
            let rest: String = ex.japanese.chars().skip(start).collect();
            match particle_before(patterns, &before, &rest) {
                Some(p) => println!("  {}[{p}]{rest}", before.strip_suffix(p).unwrap()),
                None => println!("  {before}|{rest}"),
            }
        }
    }
}
