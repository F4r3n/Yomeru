//! The word pairs of a production answer ([`word_pairs`]) on the full
//! dictionary: known pairs, and a report on the Tanaka corpus, whose
//! sentences with the same English stand for an answer and its reference.
//!
//! ```sh
//! JMDICT_BIN=extension/data/jmdict.bin cargo test --release -p yomeru-core \
//!     --test politeness -- --ignored --nocapture
//! ```
//!
//! `tanaka` writes every pair to `PAIRS_OUT` (a TSV) for judging by hand.
//! `JMDICT_BIN` is a shipped build, not a `jmdict-types/full` one.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Once;

use yomeru_core::grammar::{PairWord, Respect, Tone, WordPair, WordRegister, word_pairs};
use yomeru_core::platform::SentenceWord;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn load() {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| {
        let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN");
        // Tests run in their package's directory.
        let path = std::path::Path::new(ROOT).join(path);
        jmdict_core::init(&std::fs::read(path).unwrap()).unwrap();
    });
}

/// The words as a client gets them, through the server's JSON.
fn words(sentence: &str) -> Vec<SentenceWord> {
    jmdict_core::vocab::sentence_words(sentence)
        .into_iter()
        .map(|w| SentenceWord {
            start: w.start,
            len: w.len,
            reasons: Some(w.reason_names().into_iter().map(str::to_owned).collect()),
            entry: serde_json::from_value(serde_json::to_value(w.entry).unwrap()).unwrap(),
        })
        .collect()
}

fn pairs(answer: &str, reference: &str) -> Vec<WordPair> {
    word_pairs(answer, &words(answer), reference, &words(reference), &[])
}

#[test]
#[ignore = "needs JMDICT_BIN"]
fn known_pairs() {
    load();
    let one = |answer: &str, reference: &str| {
        let mut found = pairs(answer, reference);
        assert_eq!(found.len(), 1, "{answer} / {reference}: {found:?}");
        found.remove(0)
    };
    for (answer, reference, note) in [
        (
            "本を購入した",
            "本を買った",
            "購入する is formal. 買う is the everyday word.",
        ),
        (
            "本を購入しました",
            "本を買った",
            "購入する is formal. 買う is the everyday word.",
        ),
        // Another tense doesn't change what the words are.
        (
            "本を購入する",
            "本を買った",
            "購入する is formal. 買う is the everyday word.",
        ),
        (
            "友人に会った",
            "友達に会った",
            "友人 is formal. 友達 is the everyday word.",
        ),
        (
            "でかい犬がいる",
            "大きい犬がいる",
            "でかい is casual. 大きい is the everyday word.",
        ),
        ("奥様に会った", "奥さんに会った", "奥様 is formal."),
        (
            "みんなが来た",
            "皆様が来た",
            "皆様 is formal and is respectful: usually for other people, their family or things, or to address someone.",
        ),
        (
            "友だちに会った",
            "友人に会った",
            "友だち is the everyday word. 友人 is formal.",
        ),
        (
            "これをした",
            "これをなさった",
            "なさる is honorific: for what someone you respect does, never you.",
        ),
        (
            "先生がご覧になる",
            "先生が見る",
            "ご覧になる is honorific: for what someone you respect does, never you.",
        ),
        (
            "先生のお宅",
            "先生の家",
            "お宅 is respectful: usually for other people, their family or things, \
             or to address someone.",
        ),
    ] {
        assert_eq!(one(answer, reference).note(), note);
    }
    let plain = Tone {
        register: WordRegister::Neutral,
        respect: Respect::Plain,
        masculine: false,
    };
    let honorific = Tone {
        respect: Respect::Honorific,
        ..plain
    };
    let kuu = Tone {
        register: WordRegister::Rough,
        masculine: true,
        ..plain
    };
    let boku = Tone {
        masculine: true,
        ..plain
    };
    for (answer, reference, tone) in [
        ("先生が召し上がる", "先生が食べる", honorific),
        ("パンを食う", "パンを食べる", kuu),
        ("お母さんに会った", "母に会った", honorific),
        ("僕の本", "私の本", boku),
    ] {
        let p = one(answer, reference);
        assert_eq!((p.answer.tone, p.reference.tone), (tone, plain), "{p:?}");
    }
    // Alike, but not the same: no comment.
    for (answer, reference) in [
        ("とても嬉しい", "とても楽しい"),
        ("学校に行く", "学校に来る"),
        ("お金を貸す", "お金を借りる"),
        ("値段を上げる", "値段が上がる"),
        ("猫がある", "猫がいる"),
        // Another tone than its entry's first reading.
        ("わたくしたちは学生です", "我々は学生です"),
        ("おとっさんに会った", "父に会った"),
        // Two kinds of humble.
        ("お礼を申し上げる", "お礼を申す"),
        // A noun for a verb.
        ("到着が遅れた", "着くが遅れた"),
        ("購入の予定", "買う予定"),
        // Not listed.
        ("国に帰宅する", "国に帰る"),
        ("天気がよろしい", "天気がよい"),
    ] {
        assert!(pairs(answer, reference).is_empty());
    }
}

/// Every id of `data/word-families.tsv` is the entry its line names.
#[test]
#[ignore = "needs JMDICT_BIN"]
fn the_families_name_their_entries() {
    load();
    let text = std::fs::read_to_string(format!("{ROOT}/data/word-families.tsv")).unwrap();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        // 購入する is the entry 購入.
        let line = line.strip_suffix("する").unwrap_or(line);
        let c: Vec<&str> = line.split('\t').collect();
        let (word, also) = c[5].split_once(' ').unwrap_or((c[5], ""));
        let e = jmdict_core::dictionary::lookup_by_sequence(c[4].parse().unwrap())
            .unwrap_or_else(|| panic!("no entry: {line}"));
        assert!(
            e.kanji_forms.iter().any(|k| k.text == word)
                || e.reading_forms.iter().any(|r| r.text == word),
            "{line}: {}",
            e.headword()
        );
        assert!(
            also.is_empty() || e.reading_forms.iter().any(|r| r.text == also),
            "{line}"
        );
    }
}

#[test]
#[ignore = "report: needs JMDICT_BIN and examples.utf"]
fn tanaka() {
    load();
    let text = std::fs::read_to_string(format!("{ROOT}/examples.utf")).unwrap();
    let mut by_english: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for line in text.lines().filter_map(|l| l.strip_prefix("A: ")) {
        let (ja, en) = line
            .split_once("#ID")
            .unwrap_or((line, ""))
            .0
            .split_once('\t')
            .unwrap();
        by_english.entry(en.trim()).or_default().insert(ja);
    }
    let mut out = String::from("answer\treference\tnote\tenglish\ta\tb\n");
    let (mut compared, mut found) = (0, 0);
    for (en, sentences) in by_english.iter().filter(|(_, s)| s.len() > 1) {
        let read: Vec<(&str, Vec<SentenceWord>)> =
            sentences.iter().map(|s| (*s, words(s))).collect();
        for (i, (a, wa)) in read.iter().enumerate() {
            for (b, wb) in read.iter().skip(i + 1) {
                compared += 1;
                for p in word_pairs(a, wa, b, wb, &[]) {
                    found += 1;
                    let word = |w: &PairWord| {
                        let t = w.tone;
                        let male = if t.masculine { " masculine" } else { "" };
                        format!("{} {:?} {:?}{male}", w.word, t.register, t.respect)
                    };
                    let (x, y) = (word(&p.answer), word(&p.reference));
                    writeln!(out, "{x}\t{y}\t{}\t{en}\t{a}\t{b}", p.note()).unwrap();
                }
            }
        }
    }
    eprintln!("{compared} sentence pairs: {found} word pairs");
    if let Ok(path) = std::env::var("PAIRS_OUT") {
        std::fs::write(path, out).unwrap();
    }
}
