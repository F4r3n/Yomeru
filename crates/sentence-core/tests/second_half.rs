//! The points' `second_half` rules (`data/grammar.toml`), on the full
//! dictionary: what breaks one is seen, and correct sentences aren't.
//!
//! ```sh
//! JMDICT_BIN=~/.cache/yomeru-sentence/jmdict-full.bin cargo test --release \
//!     -p sentence-core --test second_half -- --ignored --nocapture
//! ```

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![allow(dead_code)]

mod common;

use grammar_core::types::plain;
use grammar_core::{JmdictVocabulary, Verdict};

#[test]
#[ignore = "needs JMDICT_BIN and examples.utf"]
fn rules_see_what_breaks_them_only() {
    let dict = common::load_dicts().expect("set JMDICT_BIN");
    let analyzer = sentence_core::Analyzer::new(&dict);
    let tanaka = common::tanaka(1, usize::MAX);
    let mut failures = Vec::new();
    for e in dict.entries().filter(|e| e.second_half.is_some()) {
        let misused = |s: &str| {
            matches!(
                analyzer.check_answer(e.id, s, &JmdictVocabulary),
                Verdict::Misused { .. }
            )
        };
        assert!(!e.wrong.is_empty(), "{}: no wrong sentence", e.id.as_str());
        failures.extend(
            e.wrong
                .iter()
                .filter(|s| !misused(s))
                .map(|s| format!("unseen: {s}")),
        );
        failures.extend(
            e.examples
                .iter()
                .map(|x| plain(&x.ja))
                .filter(|s| misused(s))
                .map(|s| format!("flagged: {s}")),
        );
        // Only sentences spelling the point: reading them all takes minutes.
        let keys: Vec<&str> = e.keys().collect();
        let uses: Vec<&String> = tanaka
            .iter()
            .filter(|s| keys.iter().any(|k| s.contains(k)))
            .filter(|s| analyzer.analyze(s).grammar.iter().any(|m| m.has(e.id)))
            .collect();
        let flagged: Vec<_> = uses.iter().filter(|s| misused(s)).collect();
        println!("{}: {} of {} flagged", e.pattern, flagged.len(), uses.len());
        for s in &flagged {
            println!("  {s}");
        }
        if flagged.len() * 200 > uses.len() {
            failures.push(format!("{}: over 0.5% of Tanaka flagged", e.pattern));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
