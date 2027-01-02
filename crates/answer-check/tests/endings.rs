//! The marks left when politeness isn't compared
//! ([`answer_check::Diff::allow_either_tone`]), on the full dictionary.
//!
//! ```sh
//! JMDICT_BIN=extension/data/jmdict.bin cargo test --release -p answer-check \
//!     --test endings -- --ignored
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use answer_check::sentence_diff;
use yomeru_api::SentenceWord;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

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

/// The marked chars of `a` and of `b`.
fn marks(a: &str, b: &str) -> (String, String) {
    let (wa, wb) = (words(a), words(b));
    let d = sentence_diff(a, Some(&wa), b, Some(&wb), false).allow_either_tone(a, &wa, b, &wb);
    let marked = |text: &str, flags: &[bool]| {
        text.chars()
            .zip(flags)
            .filter_map(|(c, f)| f.then_some(c))
            .collect()
    };
    (marked(a, &d.a), marked(b, &d.b))
}

#[test]
#[ignore = "needs JMDICT_BIN"]
fn only_politeness_is_left_unmarked() {
    let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN");
    let path = std::path::Path::new(ROOT).join(path);
    jmdict_core::init(&std::fs::read(path).unwrap()).unwrap();

    let mut wrong = Vec::new();
    let mut check = |a: &str, b: &str, want: (&str, &str)| {
        let got = marks(a, b);
        if (got.0.as_str(), got.1.as_str()) != want {
            wrong.push(format!("{a} / {b}: {got:?}"));
        }
    };
    for (polite, plain) in [
        ("やがて結婚します", "やがて結婚する。"),
        ("結婚するでしょう", "結婚するだろう。"),
        ("本を読みました", "本を読んだ。"),
        ("行きませんでした", "行かなかった。"),
        ("一緒に行きましょう", "一緒に行こう。"),
        ("今食べています", "今食べている。"),
        ("明日来ます", "明日くる。"),
        ("学生です", "学生だ。"),
        (
            "雨でしたから、行きませんでした",
            "雨だったから、行かなかった。",
        ),
        ("雨ですから", "雨だから"),
        ("雨ですが、行きます", "雨だが、行く。"),
        ("雨ですけど", "雨だけど"),
        ("雨でしょうか", "雨だろうか"),
        ("家族は早起きです", "家族は早起きだ。"),
        ("雨が降るかもしれません", "雨が降るかもしれない。"),
        ("明日は雨だそうです", "明日は雨だそうだ。"),
        ("雨のようです", "雨のようだ。"),
        ("雨のようでした", "雨のようだった。"),
        ("元気そうでしたね", "元気そうだったね。"),
        ("行くのです", "行くのだ。"),
        ("学生なのです", "学生なのだ。"),
        ("学生なんです", "学生なんだ。"),
        ("行くべきです", "行くべきだ。"),
        ("子供みたいです", "子供みたいだ。"),
        ("学生ではありません", "学生ではない。"),
        ("学生じゃありません", "学生じゃない。"),
        ("行かなければなりません", "行かなければならない。"),
        ("行ってしまいました", "行ってしまった。"),
        ("今日は暑いです", "今日は暑い。"),
        ("高かったですね", "高かったね。"),
        ("高いですから、買いません", "高いから、買わない。"),
        ("飲み物が欲しいですか", "飲み物が欲しいか。"),
        ("行ってもいいですよ", "行ってもいいよ。"),
        ("日本に行きたいです", "日本に行きたい。"),
        ("行きたくないです", "行きたくない。"),
        ("肉は食べないです", "肉は食べない。"),
        ("お金がないです", "お金がない。"),
        ("学生じゃないです", "学生じゃない。"),
        ("雨が降るかもしれないです", "雨が降るかもしれない。"),
        ("一人だけです", "一人だけだ。"),
        ("行くんです", "行くんだ。"),
        ("お金がありません", "お金がない。"),
        ("毎日行きますよ", "毎日行くよ。"),
    ] {
        check(polite, plain, ("", ""));
        check(plain, polite, ("", ""));
    }

    // What else differs stays marked.
    for (a, b, in_a, in_b) in [
        (
            "やがて結婚します",
            "彼らはやがて結婚するだろう。",
            "",
            "彼らはだろう",
        ),
        // Another tense, another verb.
        ("本を読みます", "本を読んだ。", "みます", "んだ"),
        ("家に帰ります", "家に行く。", "帰ります", "行く"),
        // Mistakes: polite before a noun or かもしれない, だ after an adjective.
        ("行きます時", "行く時", "きます", "く"),
        ("行きますかもしれない", "行くかもしれない", "きます", "く"),
        ("学生だか", "学生ですか", "だ", "です"),
        ("明日行くだ", "明日行くです", "だ", "です"),
        ("この本は高かったでした", "この本は高かった", "でした", ""),
        ("高いです本", "高い本", "です", ""),
        ("この本は高いです", "高い本", "この本はです", "本"),
        ("部屋はきれいです", "部屋はきれい", "です", ""),
        ("昨日行ったです", "昨日行った", "です", ""),
        ("この本は高いだ", "この本は高いです", "だ", "です"),
    ] {
        check(a, b, (in_a, in_b));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
