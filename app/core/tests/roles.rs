//! The word-role comparison of a training answer ([`sentence_gaps`]) on the
//! full dictionary: known pairs, the grammar examples against themselves
//! and with two nouns swapped, and a report on the Tanaka corpus, whose
//! sentences with the same English stand for a right answer and its
//! reference: what it flags there, a user would be asked about for nothing.
//!
//! ```sh
//! JMDICT_BIN=extension/data/jmdict.bin cargo test --release -p yomeru-core \
//!     --test roles -- --ignored --nocapture
//! ```
//!
//! `tanaka` reads `examples.utf` and writes its pairs to `ROLES_OUT` (a TSV).
//!
//! `real_typos` reads `jwtd-test.jsonl`, from Kyoto University's Japanese
//! Wikipedia Typo Dataset. `cargo xtask prepare` downloads both.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::Once;

use grammar_core::GrammarDict;
use grammar_core::types::parse_marked;
use yomeru_core::grammar::blank::{Blank, Slip};
use yomeru_core::grammar::{Example, Gaps, Span, plain, sentence_gaps, stray};
use yomeru_core::platform::SentenceWord;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn load() {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| {
        let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN");
        let path = std::path::Path::new(ROOT).join(path);
        jmdict_core::init(&std::fs::read(path).unwrap()).unwrap();
    });
}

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

fn compare(answer: &str, example: &Example) -> Gaps {
    let all: HashMap<String, Vec<SentenceWord>> = std::iter::once(answer.to_owned())
        .chain(std::iter::once(plain(&example.ja)))
        .chain(example.also.iter().cloned())
        .map(|s| (s.clone(), words(&s)))
        .collect();
    sentence_gaps(answer, example, |s| all.get(s).map(Vec::as_slice)).unwrap()
}

/// `marked`: the reference, its point in `{…}`, if any.
fn gaps(answer: &str, marked: &str) -> Gaps {
    let ja = parse_marked(marked).unwrap_or_else(|| {
        vec![Span::Text {
            text: marked.into(),
        }]
    });
    compare(
        answer,
        &Example {
            ja,
            ..Example::default()
        },
    )
}

#[test]
#[ignore = "needs JMDICT_BIN"]
fn known_pairs() {
    load();
    for (answer, reference) in [
        ("今日は日曜日です。", "今日{は}日曜日です。"),
        ("今日は日曜日だ", "今日{は}日曜日です。"),
        // Another order.
        ("本を図書館で読みました。", "図書館{で}本を読んだ。"),
        // は or が where neither is the point; a topic for を.
        ("ケーキは食べた", "ケーキを食べ{た}"),
        // へ and に, には and に.
        ("学校に行く", "学校へ行く"),
        ("日本に四季がある", "日本には四季がある"),
        // The object of a desire.
        ("水を飲みたい", "水が飲み{たい}"),
        // A particle dropped, a topic dropped or added.
        ("本読む", "本を読む"),
        ("学生です", "私は学生{です}"),
        ("私は学生です", "学生{です}"),
        // The object of a potential, a noun's の.
        ("彼は英語を話すことができる", "彼は英語が話せ{る}"),
        ("自動車の運転ができる", "自動車を運転できる"),
        // The same word as a noun.
        ("何の話をしているの", "何を話している{の}"),
        // A politer word.
        ("先生が召し上がった", "先生が食べ{た}"),
        // Kana for kanji.
        ("としょかんで本を読む", "図書館{で}本を読む"),
    ] {
        let g = gaps(answer, reference);
        assert!(g.is_empty(), "{answer} / {reference}: {g:?}");
    }

    let slips = |answer, reference| -> Vec<(String, String)> {
        let g = gaps(answer, reference);
        assert!(g.missing.is_empty(), "{answer} / {reference}: {g:?}");
        g.roles
            .into_iter()
            .map(|s| (s.reference, s.answer))
            .collect()
    };
    let pair = |r: &str, a: &str| (r.to_owned(), a.to_owned());
    assert_eq!(
        slips("日曜日は今日です。", "今日{は}日曜日です。"),
        [pair("今日は", "今日です"), pair("日曜日です", "日曜日は")]
    );
    // The point's particle has to be the one after the word.
    assert_eq!(
        slips("今日が日曜日です。", "今日{は}日曜日です。"),
        [pair("今日は", "今日が")]
    );
    assert_eq!(slips("犬が猫を見た", "猫が犬を見た").len(), 2);
    // たか of 見たから, たく of たくさん: no wish.
    assert_eq!(
        slips("犬を猫が見たから逃げた", "犬が猫を見たから逃げた").len(),
        2
    );
    assert_eq!(
        slips("犬を猫がたくさん見た", "犬が猫をたくさん見た").len(),
        2
    );
    assert_eq!(slips("図書館に本を読む", "図書館{で}本を読む").len(), 1);

    let forms = |answer, reference| -> Vec<(Slip, String)> {
        let g = gaps(answer, reference);
        assert!(
            g.missing.is_empty() && g.roles.is_empty(),
            "{answer}: {g:?}"
        );
        g.forms.into_iter().map(|f| (f.slip, f.word)).collect()
    };
    for (answer, reference, slip, word) in [
        ("本を読む", "本を読んだ。", Slip::NeedsPast, "読んだ"),
        ("本を読みました", "本を読む。", Slip::NotPast, "読みました"),
        (
            "彼は学生です",
            "彼は学生でした。",
            Slip::NeedsPast,
            "でした",
        ),
        (
            "本を読むんです",
            "本を読んだのです。",
            Slip::NeedsPast,
            "読んだ",
        ),
        (
            "本を読む",
            "本を読まない。",
            Slip::NeedsNegative,
            "読まない",
        ),
        ("お金がない", "お金がある。", Slip::NotNegative, "ない"),
        (
            "彼は学生ではない",
            "彼は学生です。",
            Slip::NotNegative,
            "ではない",
        ),
    ] {
        assert_eq!(
            forms(answer, reference),
            [(slip, word.to_owned())],
            "{answer}"
        );
    }
    assert_eq!(forms("本を読まなかった", "本を読む").len(), 2);
    for (answer, reference) in [
        ("本を読みました", "本を読んだ。"),
        ("本を読みませんでした", "本を読まなかったよ。"),
        ("高かったです", "高かった。"),
        ("帰ったんだ", "帰りました"),
        // "Must" in its forms.
        ("学校へ行かなきゃ", "学校へ行かなければならない。"),
        ("学校へ行かなくてはいけません", "学校へ行かないといけない。"),
        ("彼は学生じゃありませんでした", "彼は学生ではなかった。"),
        // A prohibition, a request as a negative question.
        ("悪口を言うな", "悪口を言わないで"),
        ("車を貸してもらえますか", "車を貸してくれませんか"),
        ("見たことがありません", "見たことはない"),
        // Inside the sentence the tense is free.
        ("家を出る時に電話した", "家を出た時に電話した"),
    ] {
        assert_eq!(forms(answer, reference), [], "{answer} / {reference}");
    }

    let g = gaps("ねこは好きです", "今日{は}日曜日です。");
    assert!(g.unrelated, "{g:?}");
    let g = gaps("今日は土曜日です", "今日{は}日曜日です。");
    assert_eq!((g.missing, g.unrelated), (vec!["日曜日".to_owned()], false));
}

fn stray_in(answer: &str, reference: &str) -> Option<String> {
    stray(answer, &words(answer), reference, &words(reference))
}

#[test]
#[ignore = "needs JMDICT_BIN"]
fn typing_slips() {
    load();
    let reference = "去年は京都にも行きました。";
    for (answer, left) in [
        // あ行, the kana row, then きました.
        ("去年は京都にもあ行きました。", Some("あ行")),
        ("去年は京都にもけ行きました。", Some("け")),
        ("去年は京都にもk行きました。", Some("k")),
        ("去年は京都にもに行きました。", None),
        ("去年は京都にもにも行きました。", Some("にもにも")),
        ("去年は京都にに行きました。", Some("にに")),
        // One word, and で before できる.
        ("去年は京都に行ったらいい", None),
        ("牛乳でできている", None),
        (reference, None),
        ("去年は京都へも行った。", None),
        ("京都には去年も行きましたよ", None),
    ] {
        assert_eq!(stray_in(answer, reference).as_deref(), left, "{answer}");
    }
    // Names the dictionary lacks: the reference's, then misspelt.
    let reference = "メアリーは台所へ飛び込んできた。";
    for (answer, left) in [
        ("メアリーが台所に飛び込んできた", None),
        ("メアイーは台所へ飛び込んできた", Some("メアイー")),
    ] {
        assert_eq!(stray_in(answer, reference).as_deref(), left, "{answer}");
    }
    assert_eq!(stray_in("田中さんは休みだ", "田中さんは休んでいる"), None);
}

/// Every example against itself, then with two nouns in different roles
/// swapped, which must show.
#[test]
#[ignore = "needs JMDICT_BIN and extension/data/grammar.bin"]
fn the_examples() {
    load();
    let bin = std::fs::read(format!("{ROOT}/extension/data/grammar.bin")).unwrap();
    let dict = GrammarDict::from_bytes(&bin).unwrap();
    let (mut swapped, mut caught) = (0, 0);
    let mut uncaught = Vec::new();
    for ex in dict.entries().flat_map(|p| p.examples.clone()) {
        let ja = plain(&ex.ja);
        let own = compare(&ja, &ex);
        assert!(own.is_empty(), "{ja}: {own:?}");
        let chars: Vec<char> = ja.chars().collect();
        let after = |w: &SentenceWord| chars.get(w.start + w.len).copied();
        // XはYを, XがYを, XがYに…: swapping X and Y changes who does what.
        let nouns: Vec<SentenceWord> = words(&ja)
            .into_iter()
            .filter(|w| {
                matches!(after(w), Some('は' | 'が' | 'を' | 'に' | 'で'))
                    && chars[w.start..w.start + w.len]
                        .iter()
                        .all(|&c| japanese_utils::is_kanji(c))
            })
            .collect();
        let Some([x, y]) = nouns.windows(2).map(|w| [&w[0], &w[1]]).find(|[x, y]| {
            let pair = (after(x).unwrap(), after(y).unwrap());
            pair.0 != pair.1 && !matches!(pair, ('は', 'が' | 'を') | ('が', 'は') | ('を', 'は'))
        }) else {
            continue;
        };
        let s = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        let (xe, ye) = (x.start + x.len, y.start + y.len);
        let answer = [
            s(0, x.start),
            s(y.start, ye),
            s(xe, y.start),
            s(x.start, xe),
            s(ye, chars.len()),
        ]
        .concat();
        swapped += 1;
        if compare(&answer, &ex).is_empty() {
            uncaught.push(format!("{ja} → {answer}"));
        } else {
            caught += 1;
        }
    }
    println!("swapped nouns caught: {caught} of {swapped}");
    for u in uncaught.iter().take(15) {
        println!("  {u}");
    }
    assert!(caught * 10 >= swapped * 9);
}

#[test]
#[ignore = "report: needs JMDICT_BIN and examples.utf"]
fn tanaka() {
    load();
    let text = std::fs::read_to_string(format!("{ROOT}/examples.utf")).unwrap();
    let mut by_en: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for line in text.lines().filter_map(|l| l.strip_prefix("A: ")) {
        if let Some((ja, en)) = line.split_once('\t') {
            let en = en.split_once("#ID=").map_or(en, |(e, _)| e);
            by_en.entry(en).or_default().insert(ja);
        }
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut out = String::new();
    let mut strays = String::new();
    for (en, group) in by_en.iter().filter(|(_, g)| g.len() > 1) {
        let group: Vec<_> = group.iter().take(3).collect();
        for answer in &group {
            for reference in group.iter().filter(|r| r != &answer) {
                let g = gaps(answer, reference);
                if let Some(s) = stray_in(answer, reference) {
                    *counts.entry("(stray)").or_default() += 1;
                    writeln!(strays, "{s}\t{answer}\t{reference}").unwrap();
                    if g.is_empty() {
                        *counts.entry("(stray, else right)").or_default() += 1;
                    }
                }
                if g.missing.is_empty() && !g.forms.is_empty() {
                    *counts.entry("(same words, forms differ)").or_default() += 1;
                }
                let kind = if g.unrelated {
                    "unrelated"
                } else if g.is_empty() {
                    "right"
                } else if g.missing.is_empty() {
                    "asks: roles, forms"
                } else {
                    "asks: words"
                };
                *counts.entry(kind).or_default() += 1;
                let roles: Vec<String> = g
                    .roles
                    .iter()
                    .map(|s| format!("{}/{}", s.reference, s.answer))
                    .collect();
                writeln!(
                    out,
                    "{kind}\t{answer}\t{reference}\t{}\t{}\t{:?}\t{en}",
                    g.missing.join(" "),
                    roles.join(" "),
                    g.forms
                )
                .unwrap();
            }
        }
    }
    println!("{counts:?}");
    for s in strays.lines().take(40) {
        println!("  {s}");
    }
    if let Ok(path) = std::env::var("ROLES_OUT") {
        std::fs::write(path, out).unwrap();
    }
}

/// How the typos of real writers fare, each against its correction. They are
/// Wikipedia's, not learners', in longer sentences than the examples: a
/// measure to compare rules by, not the share a user would see.
#[test]
#[ignore = "report: needs JMDICT_BIN and jwtd-test.jsonl"]
fn real_typos() {
    load();
    let text = std::fs::read_to_string(format!("{ROOT}/jwtd-test.jsonl"))
        .expect("run cargo xtask prepare");
    // By category: all, asked about for other reasons, flagged, passed.
    let mut counts = BTreeMap::<String, [usize; 4]>::new();
    let mut passed = BTreeMap::<String, Vec<String>>::new();
    // One kana too many beside a word, as if the word were a blank.
    let (mut blanks, mut blanks_seen) = (0, 0);
    for line in text.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let s = |v: &serde_json::Value| v.as_str().unwrap().to_owned();
        let [diff] = v["diffs"].as_array().unwrap().as_slice() else {
            continue;
        };
        let (typo, right) = (s(&v["pre_text"]), s(&v["post_text"]));
        let (typed, meant) = (s(&diff["pre_str"]), s(&diff["post_str"]));
        let flagged = stray_in(&typo, &right).is_some();
        let kind = if !gaps(&typo, &right).is_empty() {
            1
        } else if flagged {
            2
        } else {
            3
        };
        let category = s(&diff["category"]);
        for key in ["all", &category] {
            let c = counts.entry(key.to_owned()).or_default();
            c[0] += 1;
            c[kind] += 1;
        }
        if kind == 3 {
            passed
                .entry(category)
                .or_default()
                .push(format!("{typed} → {meant}\t{typo}"));
        }
        let mut kana = typed.chars();
        if !(meant.is_empty()
            && kana.next().is_some_and(japanese_utils::is_hiragana)
            && kana.next().is_none())
        {
            continue;
        }
        let at = typo
            .chars()
            .zip(right.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let Some(w) = words(&right)
            .into_iter()
            .find(|w| w.start + w.len == at || w.start == at)
        else {
            continue;
        };
        let chars: Vec<char> = right.chars().collect();
        let end = w.start + w.len;
        let part = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        let blank = Blank {
            before: part(0, w.start),
            mark: part(w.start, end),
            after: part(end, chars.len()),
        };
        let answer = if end == at {
            format!("{}{typed}", blank.mark)
        } else {
            format!("{typed}{}", blank.mark)
        };
        blanks += 1;
        blanks_seen += usize::from(blank.extra_kana(&answer).is_some() || flagged);
    }
    println!("category: [all, asked otherwise, flagged, passed]");
    for (category, c) in &counts {
        println!("{category}: {c:?}, {}% passed", 100 * c[3] / c[0]);
    }
    println!("in a blank: {blanks_seen} of {blanks} flagged");
    for (category, typos) in &passed {
        println!("{category}");
        for t in typos.iter().step_by(typos.len() / 10 + 1) {
            println!("  {t}");
        }
    }
    let all = counts["all"];
    assert!(all[3] * 2 < all[0], "{} of {} passed", all[3], all[0]);
    assert!(blanks_seen * 2 >= blanks, "{blanks_seen} of {blanks}");
}
