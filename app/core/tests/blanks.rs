//! The training blanks on every example of the grammar dictionary: how the
//! check judges the sentence's own words when it has to find the point (as
//! it does for any answer but those), once the blank's rule has taken out
//! what the sentence shows without them.
//!
//! ```sh
//! JMDICT_BIN=extension/data/jmdict.bin cargo test --release -p yomeru-core \
//!     --test blanks -- --ignored --nocapture
//! ```

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::Path;

use grammar_core::{GrammarDict, JmdictVocabulary};
use yomeru_core::grammar::blank::{Blank, BlankVerdict, BlankWord, blank_verdict};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

#[test]
#[ignore = "needs JMDICT_BIN and extension/data/grammar.bin"]
fn the_sentences_own_words_pass() {
    let root = Path::new(ROOT);
    let jmdict = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN");
    jmdict_core::init(&std::fs::read(root.join(jmdict)).unwrap()).unwrap();
    let bin = std::fs::read(root.join("extension/data/grammar.bin")).unwrap();
    let dict = GrammarDict::from_bytes(&bin).unwrap();
    let analyzer = sentence_core::Analyzer::new(&dict);

    let mut counts = BTreeMap::<&str, usize>::new();
    let mut wrong = BTreeMap::<String, Vec<String>>::new();
    for point in dict.entries() {
        for ex in &point.examples {
            let blank = Blank::of(ex).expect("every example marks its point");
            assert_eq!(blank.fit(&blank.mark), blank.mark);
            assert!(blank.matches(&blank.mark, ex));
            // Typing the words around the blank too changes nothing.
            assert_eq!(blank.fit(&blank.fill(&blank.mark)), blank.mark);
            let check = |s: &str| analyzer.check_answer(point.id, s, &JmdictVocabulary);
            let verdict = blank_verdict(check(&blank.fill(&blank.mark)), &check(&blank.fill("")));
            let kind = match verdict {
                BlankVerdict::RightPoint => "right",
                BlankVerdict::Unchecked => "self-graded",
                BlankVerdict::Close(_) => "close",
                _ => "wrong",
            };
            *counts.entry(kind).or_default() += 1;
            if kind == "wrong" || kind == "close" {
                wrong
                    .entry(point.pattern.clone())
                    .or_default()
                    .push(format!("{}[{}]{}", blank.before, blank.mark, blank.after));
            }
        }
    }
    // A word hidden with its point is found again, before the same answer.
    for ex in dict.entries().flat_map(|p| p.examples.clone()) {
        let ex = &ex;
        let blank = Blank::of(ex).unwrap();
        let Some(word) = BlankWord::of(ex) else {
            assert!(ex.word.is_empty(), "{}", ex.word);
            continue;
        };
        assert_eq!(word.blank.fill(&word.blank.mark), blank.fill(&blank.mark));
        let ways = word.spellings(&[], &[]);
        assert_eq!(word.rests(&word.blank.mark, &ways), [blank.mark.as_str()]);
        assert_eq!(word.blank.fit(&word.blank.mark), word.blank.mark);
    }
    println!("{counts:?}");
    for (pattern, sentences) in &wrong {
        println!("{pattern}\t{}\t{}", sentences.len(), sentences[0]);
    }
    let total: usize = counts.values().sum();
    let missed = counts.get("wrong").unwrap_or(&0) + counts.get("close").unwrap_or(&0);
    assert!(missed * 50 < total, "{missed} of {total} misjudged");
}
