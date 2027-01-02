//! Which と goes with an adverb (ゆっくりと歩く), and which joins or
//! quotes, on the full dictionary.
//!
//! ```sh
//! JMDICT_BIN=~/.cache/yomeru-sentence/jmdict-full.bin cargo test --release \
//!     -p sentence-core --test to_adverb -- --ignored
//! ```

#![allow(clippy::unwrap_used)]

use grammar_core::PointId;

/// A sentence, and the point its first と shows, if any.
const READ: [(&str, Option<PointId>); 25] = [
    ("ゆっくりと歩いた。", Some(PointId::ToAdverb)),
    ("英語をペラペラと話す。", Some(PointId::ToAdverb)),
    ("彼は堂々と話した。", Some(PointId::ToAdverb)),
    ("犬がワンワンと吠えた。", Some(PointId::ToAdverb)),
    ("意外と簡単だった。", Some(PointId::ToAdverb)),
    // Before a verb of saying too, unless quoted.
    ("はっきりと言ってください。", Some(PointId::ToAdverb)),
    // Not the longer と見える "it seems", と並んで "along with", とは.
    ("富士山がはっきりと見える。", Some(PointId::ToAdverb)),
    ("靴がずらりと並んでいた。", Some(PointId::ToAdverb)),
    ("はっきりとは知らない。", Some(PointId::ToAdverb)),
    // Nor とする "suppose".
    ("堂々とした態度。", Some(PointId::ToAdverb)),
    ("広々とした庭。", Some(PointId::ToAdverb)),
    ("葉が青々としている。", Some(PointId::ToAdverb)),
    ("雨の場合は中止とする。", Some(PointId::ToSuru)),
    ("彼が来るとする。", Some(PointId::ToSuru)),
    ("ほっとした。", None),
    ("「ゆっくり」と言った。", Some(PointId::ToQuote)),
    ("友達と話す。", Some(PointId::ToParticle)),
    // A noun before it is an adverb.
    ("自然と人間。", Some(PointId::ToParticle)),
    // とは: surprise after a clause or at the end, a noun's と and は else.
    ("君に会うとは！", Some(PointId::ToWaSurprise)),
    ("彼女とは気が合わない。", Some(PointId::ToParticle)),
    ("「真夏日」とは何ですか。", Some(PointId::ToQuote)),
    ("近いとはいえ、歩くと三十分だ。", Some(PointId::ToWaIe)),
    ("正しいとはいえない。", Some(PointId::ToQuote)),
    // The と of the word itself.
    ("ちゃんと食べて。", None),
    ("ずっと待っていた。", None),
];

/// A sentence, and whether it shows を〜とする "take A as B".
const TAKEN_AS: [(&str, bool); 7] = [
    ("会社を転々とした。", false),
    ("彼を友達とする。", true),
    ("優勝を目標として練習する。", true),
    ("略称を「中道」とする。", true),
    // A claim.
    ("会談を「有意義だった」とした。", false),
    ("写真展を開催中としている。", false),
    ("彼の批判を偽善であるとして退けた。", false),
];

/// A sentence, and whether its た shows: also where a longer point
/// (に応じて, 上げる) was ruled out, but not in とした "being".
const PAST: [(&str, bool); 5] = [
    ("招待に応じた。", true),
    ("石を拾い上げた。", true),
    ("彼がしたことだ。", true),
    ("堂々とした顔つき。", false),
    ("行ったことがある。", false),
];

#[test]
#[ignore = "needs JMDICT_BIN"]
fn an_adverbs_to_is_told_from_the_others() {
    let dict = sentence_testkit::load_dicts().unwrap();
    let analyzer = sentence_core::Analyzer::new(&dict);
    for (sentence, expected) in READ {
        let at = sentence.chars().position(|c| c == 'と').unwrap();
        let read = analyzer
            .analyze(sentence)
            .grammar
            .iter()
            .find(|m| m.start == at)
            .map(|m| m.entries.iter().map(|e| e.id).collect::<Vec<_>>());
        assert_eq!(read, expected.map(|id| vec![id]), "{sentence}");
    }
    for (sentence, expected) in TAKEN_AS {
        let read = analyzer.analyze(sentence).grammar;
        let shows = |id| read.iter().any(|m| m.entries.iter().any(|e| e.id == id));
        assert_eq!(shows(PointId::WoToSuru), expected, "{sentence}");
        // One or the other, never both.
        assert!(!(expected && shows(PointId::ToSuru)), "{sentence}");
    }
    for sentence in [
        "写真展を開催中としている。",
        "彼の批判を偽善であるとして退けた。",
    ] {
        let read = analyzer.analyze(sentence).grammar;
        assert!(
            read.iter()
                .any(|m| m.entries.iter().any(|e| e.id == PointId::ToSuru)),
            "{sentence}"
        );
    }
    for (sentence, expected) in PAST {
        let shown = analyzer
            .analyze(sentence)
            .grammar
            .iter()
            .any(|m| m.entries.iter().any(|e| e.id == PointId::TaForm));
        assert_eq!(shown, expected, "{sentence}");
    }
}
