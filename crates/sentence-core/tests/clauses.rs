//! How sentences are cut into clauses, and which links between them are
//! certain, on the full dictionary.
//!
//! ```sh
//! JMDICT_BIN=~/.cache/yomeru-sentence/jmdict-full.bin cargo test --release \
//!     -p sentence-core --test clauses -- --ignored
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]
#![allow(dead_code)]

mod common;

use grammar_core::{JmdictVocabulary, PointId, Verdict};

/// Each clause, with the index of the one it goes with, or `?`; a
/// sentence's last has none.
const CUTS: [(&str, &str); 14] = [
    ("春になると旅行に行こう", "春になると>1 旅行に行こう"),
    // に着くと goes with 待っている or 急いで: only the meaning tells.
    (
        "駅に着くと、友達が待っているから急いでください",
        "駅に着くと>? 友達が待っているから>2 急いでください",
    ),
    (
        "駅に着くと見える店に行ってください",
        "駅に着くと>? 見える>? 店に行ってください",
    ),
    // A looser clause isn't part of a tighter one.
    ("寒いのに歌いながら歩こう", "寒いのに>2 歌いながら>2 歩こう"),
    (
        "寒いけど、着いたら食べてから電話して",
        "寒いけど>3 着いたら>? 食べてから>3 電話して",
    ),
    (
        "安ければ買うし、高ければ買わないつもりです",
        "安ければ>? 買うし>3 高ければ>3 買わないつもりです",
    ),
    // A て-form runs on; てもいい is no "even if".
    ("駅に行って待ってください", "駅に行って待ってください"),
    ("電話してもいい", "電話してもいい"),
    // Nouns, with だ or なら, and with する.
    ("雨なのに行こう", "雨なのに>1 行こう"),
    ("学生なら帰りなさい", "学生なら>1 帰りなさい"),
    (
        "記録されているものの、少ない",
        "記録されているものの>1 少ない",
    ),
    // A quote, and two sentences.
    (
        "彼が来ると言ったのに、来なかった。帰ろう",
        "彼が来ると>? 言ったのに>2 来なかった 帰ろう",
    ),
    (
        "静かだったのに、うるさくなったんですが",
        "静かだったのに>1 うるさくなったんですが",
    ),
    ("寒いけど。", "寒いけど"),
];

#[test]
#[ignore = "needs JMDICT_BIN"]
fn sentences_are_cut_into_clauses() {
    let dict = common::load_dicts().expect("set JMDICT_BIN");
    let analyzer = sentence_core::Analyzer::new(&dict);
    let mut failures = Vec::new();
    for (sentence, want) in CUTS {
        let chars: Vec<char> = sentence.chars().collect();
        let got: Vec<String> = analyzer
            .analyze(sentence)
            .clauses(sentence)
            .iter()
            .map(|c| {
                let said: String = chars[c.start..c.end].iter().collect();
                match (c.tie, c.head) {
                    (None, _) => said,
                    (_, Some(h)) => format!("{said}>{h}"),
                    (_, None) => format!("{said}>?"),
                }
            })
            .collect();
        let got = got.join(" ");
        if got != want {
            failures.push(format!("{got}\n  not {want}"));
        }
    }
    // Whose が: not the one that ends the sentence, nor either of two.
    for (sentence, want) in [
        ("私が歌いながら、彼が踊った", vec![Some("私"), Some("彼")]),
        ("眠くなったんですが", vec![None]),
        ("象が鼻が長い", vec![None]),
    ] {
        let chars: Vec<char> = sentence.chars().collect();
        let b = analyzer.analyze(sentence);
        let got: Vec<Option<String>> = b
            .clauses(sentence)
            .iter()
            .map(|c| {
                let w = &b.words[c.subject?];
                Some(chars[w.start..w.end()].iter().collect())
            })
            .collect();
        if got.iter().map(Option::as_deref).collect::<Vec<_>>() != want {
            failures.push(format!("{sentence}: subjects {got:?}"));
        }
    }
    // The rules reach past the clauses that can't hold the point's.
    for (id, sentence, wrong) in [
        (PointId::Noni, "寒いのに歌いながら歩こう", true),
        (PointId::ToConditional, "駅に着くと出発しよう", true),
        (PointId::Nagara, "私が歌いながら彼女が踊った", true),
        (PointId::Nagara, "私が歌いながら踊った", false),
        (PointId::Nagara, "彼がいながら、私が払った", false),
        (PointId::Nagara, "涙が流れながら、彼が笑った", false),
        (
            PointId::Nagara,
            "父が働きながら、私が大学に通うお金を貯めた",
            false,
        ),
        (PointId::KuseNi, "彼が好きなくせに、彼女が黙っている", false),
        (PointId::KuseNi, "お金がないくせに、彼が払った", false),
        (
            PointId::ToConditional,
            "駅に着くと、友達が待っているから急いでください",
            false,
        ),
        (
            PointId::ToConditional,
            "雨が降ると危ないから行かないでください",
            false,
        ),
    ] {
        let v = analyzer.check_answer(id, sentence, &JmdictVocabulary);
        if matches!(v, Verdict::Misused { .. }) != wrong {
            failures.push(format!("{sentence}: {v:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
