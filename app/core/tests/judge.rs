//! Training answers judged as the page does, on the real dictionaries: every
//! example's own answer typed in kana, and answers that are off by a word.
//!
//! ```sh
//! cargo xtask build-grammar
//! cargo test --release -p yomeru-core --test judge -- --ignored --nocapture
//! ```

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::indexing_slicing
)]

use std::sync::Arc;

use grammar_core::GrammarDict;
use yomeru_core::grammar::blank::{BlankVerdict, BlankWord, WordSlip};
use yomeru_core::grammar::judge::Judge;
use yomeru_core::grammar::plain;
use yomeru_core::local_dict::{DictFile, DictSource, LocalDict};
use yomeru_core::platform::DictClient;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../extension/data");

struct Files;

impl DictSource for Files {
    fn read(&self, file: DictFile) -> Result<Option<Vec<u8>>, String> {
        let name = match file {
            DictFile::Jmdict => "jmdict.bin",
            DictFile::Grammar => "grammar.bin",
            _ => return Ok(None),
        };
        std::fs::read(format!("{DATA}/{name}"))
            .map(Some)
            .map_err(|e| e.to_string())
    }
}

fn run<F: Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

fn grammar() -> GrammarDict {
    GrammarDict::from_bytes(&std::fs::read(format!("{DATA}/grammar.bin")).unwrap()).unwrap()
}

/// `stem`, a word of `sentence` from char `at`, in kana as the whole
/// sentence reads it; `None` when it says nothing sure (来 changes sound).
async fn kana(dict: &LocalDict, sentence: &str, at: usize, stem: &str) -> Option<String> {
    let words = dict.sentence_words(sentence).await.unwrap();
    let w = words.iter().find(|w| w.start == at)?;
    let (kanji, kana) = (w.entry.headword(), w.entry.primary_reading());
    if kanji.contains('来') {
        return None;
    }
    let same = kanji
        .chars()
        .rev()
        .zip(kana.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let rest = stem.strip_prefix(&kanji[..kanji.len() - same])?;
    Some(format!("{}{rest}", &kana[..kana.len() - same]))
}

#[test]
#[ignore = "needs extension/data/jmdict.bin and grammar.bin"]
fn an_answer_typed_in_kana_is_right() {
    let dict = LocalDict::new(Arc::new(Files));
    let (mut tried, mut skipped, mut refused) = (0, Vec::new(), Vec::new());
    run(async {
        for point in grammar().entries() {
            for ex in &point.examples {
                let Some(word) = BlankWord::of(ex) else {
                    continue;
                };
                let at = word.blank.before.chars().count();
                let Some(stem) = kana(&dict, &plain(&ex.ja), at, &word.stem).await else {
                    skipped.push(word.blank.mark);
                    continue;
                };
                tried += 1;
                let typed = format!("{stem}{}", word.point());
                let (_, verdict) = Judge {
                    dict: &dict,
                    point: &point,
                    example: ex,
                }
                .blank(&typed)
                .await;
                if verdict != BlankVerdict::Right {
                    refused.push(format!(
                        "{} {}: {typed} {verdict:?}",
                        point.id, word.blank.mark
                    ));
                }
            }
        }
    });
    println!("tried {tried}, refused {}", refused.len());
    println!("skipped {}: {}", skipped.len(), skipped.join(" "));
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

#[test]
#[ignore = "needs extension/data/jmdict.bin and grammar.bin"]
fn answers_get_the_verdict_they_deserve() {
    let dict = LocalDict::new(Arc::new(Files));
    let missing = BlankVerdict::Word(WordSlip::Missing);
    let other = BlankVerdict::Word(WordSlip::Other);
    let form = BlankVerdict::Word(WordSlip::Form);
    let right = BlankVerdict::Right;
    run(async {
        for (sentence, typed, verdict) in [
            ("これは高すぎる。", "たかすぎる", &right),
            ("これは高すぎる。", "すぎる", &missing),
            ("これは高すぎる。", "安すぎる", &other),
            ("これは高すぎる。", "高いすぎる", &form),
            ("昨日は飲みすぎた。", "飲むすぎた", &form),
            ("入ってはいけません。", "はいってはいけません", &right),
            (
                "そのベンチにすわらないで下さい。",
                "座らないで下さい",
                &right,
            ),
            ("明日は来なくてもいいですか。", "こなくてもいい", &right),
            ("明日は来なくてもいいですか。", "きなくてもいい", &form),
            ("ここに来さえすればいい。", "きさえすれば", &right),
            ("ここに来さえすればいい。", "こさえすれば", &form),
        ] {
            let (point, ex) = grammar()
                .entries()
                .find_map(|p| {
                    let ex = p
                        .examples
                        .iter()
                        .find(|e| plain(&e.ja) == sentence)?
                        .clone();
                    Some((p, ex))
                })
                .expect(sentence);
            let (_, got) = Judge {
                dict: &dict,
                point: &point,
                example: &ex,
            }
            .blank(typed)
            .await;
            assert_eq!(&got, verdict, "{typed} in {sentence}");
        }
    });
}
