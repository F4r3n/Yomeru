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
const READ: [(&str, Option<PointId>); 14] = [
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
    ("「ゆっくり」と言った。", Some(PointId::ToQuote)),
    ("友達と話す。", Some(PointId::ToParticle)),
    // A noun before it is an adverb.
    ("自然と人間。", Some(PointId::ToParticle)),
    // The と of the word itself.
    ("ちゃんと食べて。", None),
    ("ずっと待っていた。", None),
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
            .find(|m| (m.start, m.len) == (at, 1))
            .map(|m| m.entries.iter().map(|e| e.id).collect::<Vec<_>>());
        assert_eq!(read, expected.map(|id| vec![id]), "{sentence}");
    }
}
