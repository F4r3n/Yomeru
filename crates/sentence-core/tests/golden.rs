//! The breakdown, word for word and point for point, against a snapshot
//! taken before a change that must not alter it (a speed-up, a refactor).
//! The snapshot is local, not committed: grammar work changes the output.
//!
//! ```sh
//! # Before the change: record (also when no snapshot exists yet).
//! SENTENCE_GOLDEN_UPDATE=1 JMDICT_BIN=path/to/jmdict.bin cargo test --release \
//!     -p sentence-core --test golden -- --ignored
//! # After it: compare.
//! JMDICT_BIN=path/to/jmdict.bin cargo test --release -p sentence-core --test golden -- --ignored
//! ```
//!
//! `SENTENCE_GOLDEN` names the snapshot (default: `target/sentence-golden.txt`).
//! A mismatch writes the new output next to it as `.new`, to diff.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr
)]

use jmdict_core::segment::Word;
use sentence_core::{Analyzer, Breakdown};
use std::fmt::Write as _;

/// Every `TANAKA_STEP`th Tanaka sentence: about 3,000.
const TANAKA_STEP: usize = 50;

fn snapshot_path() -> String {
    std::env::var("SENTENCE_GOLDEN").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/sentence-golden.txt"
        )
        .to_owned()
    })
}

fn write_word(out: &mut String, tag: &str, w: &Word) {
    let seq = w.entry.map(|e| e.sequence.to_native());
    let reasons = sentence_core::reason_names(w.reasons).join(",");
    writeln!(
        out,
        "{tag} {}+{} {} {:?} [{reasons}] seq={seq:?} stem={} attach={}{}",
        w.start,
        w.len,
        w.base,
        w.class,
        w.stem,
        w.attach,
        if w.phrase { " phrase" } else { "" }
    )
    .unwrap();
}

fn dump(out: &mut String, sentence: &str, b: &Breakdown) {
    writeln!(out, "# {sentence}").unwrap();
    for w in &b.words {
        write_word(out, "w", w);
    }
    for w in &b.phrases {
        write_word(out, "p", w);
    }
    for m in &b.grammar {
        let ids: Vec<&str> = m.entries.iter().map(|e| e.id.as_str()).collect();
        writeln!(
            out,
            "g {}+{} {:?} {:?} {}",
            m.start,
            m.len,
            m.kind,
            m.pieces,
            ids.join("/")
        )
        .unwrap();
    }
}

#[test]
#[ignore = "needs JMDICT_BIN, a full jmdict.bin"]
fn breakdown_matches_snapshot() {
    let dict = sentence_testkit::load_dicts().expect("set JMDICT_BIN to a full jmdict.bin");
    let analyzer = Analyzer::new(&dict);
    let mut sentences = sentence_testkit::tanaka(TANAKA_STEP, usize::MAX);
    assert!(!sentences.is_empty(), "no examples.utf at the repo root");
    sentences.extend(sentence_testkit::marked("grammar-"));
    sentences.extend(sentence_testkit::paragraphs(150));

    let mut out = String::new();
    for s in &sentences {
        dump(&mut out, s, &analyzer.analyze(s));
    }

    let path = snapshot_path();
    let update = std::env::var_os("SENTENCE_GOLDEN_UPDATE").is_some();
    let old = std::fs::read_to_string(&path).ok();
    let Some(old) = old.filter(|_| !update) else {
        std::fs::write(&path, &out).unwrap_or_else(|e| panic!("can't write {path}: {e}"));
        eprintln!("recorded {} sentences in {path}", sentences.len());
        return;
    };
    if old == out {
        return;
    }
    // The sentences whose blocks differ, by their `# ` line.
    let blocks = |t: &str| -> Vec<String> { t.split("\n# ").map(str::to_owned).collect() };
    let (old_blocks, new_blocks) = (blocks(&old), blocks(&out));
    let changed: Vec<&str> = new_blocks
        .iter()
        .zip(&old_blocks)
        .filter(|(n, o)| n != o)
        .map(|(n, _)| {
            n.lines()
                .next()
                .unwrap_or_default()
                .trim_start_matches("# ")
        })
        .collect();
    let new_path = format!("{path}.new");
    std::fs::write(&new_path, &out).unwrap_or_else(|e| panic!("can't write {new_path}: {e}"));
    panic!(
        "{} of {} sentences changed ({} blocks before, {} now); diff {path} {new_path}. First: {:#?}",
        changed.len(),
        sentences.len(),
        old_blocks.len(),
        new_blocks.len(),
        changed.iter().take(10).collect::<Vec<_>>()
    );
}
