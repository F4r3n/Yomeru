//! HTTP-level tests for the dictionary endpoints, through the real router.
//!
//! The lookups themselves are tested in their crates. What's covered here is
//! what the clients depend on at the HTTP edge: the response shape (results
//! aligned with the request, a miss as `[]` or `null`), the input limits that
//! keep an unauthenticated body from being a free denial of service, the
//! defaults for an omitted `max`, and the one rate limit all these routes share.
//!
//! The dictionaries live in process-wide cells, so every test loads the same
//! small fixture set once ([`ensure_dicts`]).

use std::num::NonZeroU32;
use std::sync::Once;

use axum::http::StatusCode;
use governor::Quota;
use jmdict_types::PartOfSpeech;
use serde_json::{Value, json};

use super::integration::Harness;

static DICTS: Once = Once::new();

/// Headword the examples fixture holds more sentences for than the default `max`.
const EXAMPLE_WORD: &str = "食べる";
const EXAMPLE_COUNT: usize = 7;

/// Entries sharing the `かな` prefix, more than the prefix search's default `max`.
const PREFIX_FILLER: u32 = 40;

const GRAMMAR_TOML: &str = r#"
next_seq = 2

[[point]]
id = "te-mo-ii"
seq = 1
pattern = "てもいい"
forms = ["でもいい"]
jlpt = "N5"
rank = 1
meaning = "may, it's okay to"
formation = ["Verb［て］ + もいい"]
explanation = "Permission."
examples = [{ source = "yomeru", id = "y1", ja = "行っ{てもいい}。", en = "You may go." }]
"#;

fn ensure_dicts() {
    DICTS.call_once(|| {
        use jmdict_core::test_utils::{build_binary, word};
        let mut words = vec![
            word(
                1,
                "食べる",
                "たべる",
                vec![PartOfSpeech::VerbIchidan],
                "to eat",
            ),
            word(
                2,
                "飲む",
                "のむ",
                vec![PartOfSpeech::VerbGodanMu],
                "to drink",
            ),
            word(3, "橋", "はし", vec![PartOfSpeech::Noun], "bridge"),
            word(4, "箸", "はし", vec![PartOfSpeech::Noun], "chopsticks"),
            word(5, "食べ物", "たべもの", vec![PartOfSpeech::Noun], "food"),
        ];
        for i in 0..PREFIX_FILLER {
            words.push(word(100 + i, "", &format!("かな{i}"), vec![], "filler"));
        }
        crate::dicts::init_jmdict_from_bytes(&build_binary(&words)).expect("init jmdict");

        use kanjidic_core::test_utils::{build_with_strokes, entry, parts};
        let with_parts = |mut e: kanjidic_types::KanjiEntry, p: &[char]| {
            e.parts = parts(p);
            e
        };
        let kanji = [
            with_parts(
                entry('食', 9, &["ショク"], &["た.べる"], &["eat"]),
                &['人', '良'],
            ),
            with_parts(
                entry('飲', 12, &["イン"], &["の.む"], &["drink"]),
                &['食', '欠'],
            ),
            entry('人', 2, &["ジン"], &["ひと"], &["person"]),
            entry('良', 7, &["リョウ"], &["よ.い"], &["good"]),
            entry('欠', 4, &["ケツ"], &["か.ける"], &["lack"]),
        ];
        let strokes = [(
            '人',
            vec![vec![[100, 20], [30, 190]], vec![[100, 60], [190, 190]]],
        )];
        crate::dicts::init_kanji(&build_with_strokes(&kanji, &strokes), "", "")
            .expect("init kanjidic");

        use examples_core::test_utils::{build_binary as examples_bin, ex};
        let sentences: Vec<_> = (0..EXAMPLE_COUNT)
            .map(|i| ex(&format!("例文{i}を食べる。"), &format!("Example {i}.")))
            .collect();
        let index = [(EXAMPLE_WORD, (0..EXAMPLE_COUNT).collect())];
        examples_core::init_from_bytes(&examples_bin(&sentences, &index)).expect("init examples");

        let grammar = grammar_core::compile(GRAMMAR_TOML).expect("compile grammar");
        crate::dicts::init_grammar_from_bytes(&grammar.bytes).expect("init grammar");
    });
}

async fn harness() -> Harness {
    ensure_dicts();
    Harness::new().await
}

fn sequences(entries: &Value) -> Vec<u64> {
    let mut seqs: Vec<u64> = entries
        .as_array()
        .expect("a list of entries")
        .iter()
        .map(|e| e["sequence"].as_u64().expect("an entry with a sequence"))
        .collect();
    seqs.sort_unstable();
    seqs
}

fn literals(entries: &Value) -> Vec<String> {
    let mut lits: Vec<String> = entries
        .as_array()
        .expect("a list of kanji")
        .iter()
        .map(|e| e["literal"].as_str().expect("a literal").to_string())
        .collect();
    lits.sort_unstable();
    lits
}

/// `n` copies of a kana: `n` chars, three times as many bytes.
fn kana(n: usize) -> String {
    "あ".repeat(n)
}

// ---- response shape --------------------------------------------------------

#[tokio::test]
async fn lookup_answers_each_word_in_request_order() {
    let h = harness().await;
    let (status, body) = h
        .post(
            "/api/lookup",
            None,
            &json!({ "words": ["飲む", "ない", "はし", "食べる"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let results = body["results"].as_array().expect("results");
    assert_eq!(results.len(), 4, "one result per word, misses included");
    assert_eq!(sequences(&results[0]), [2]);
    assert_eq!(sequences(&results[1]), Vec::<u64>::new(), "a miss is []");
    assert_eq!(
        sequences(&results[2]),
        [3, 4],
        "every entry for a shared reading"
    );
    assert_eq!(sequences(&results[3]), [1]);
    assert_eq!(results[3][0]["senses"][0]["glosses"][0]["text"], "to eat");
}

#[tokio::test]
async fn lookup_by_sequence_answers_each_number_in_request_order() {
    let h = harness().await;
    let (status, body) = h
        .post(
            "/api/lookup-by-sequence",
            None,
            &json!({ "sequences": [2, 999_999, 1] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let results = body["results"].as_array().expect("results");
    assert_eq!(results.len(), 3);
    assert_eq!(results[0]["sequence"], 2);
    assert_eq!(results[1], Value::Null, "an unknown sequence is null");
    assert_eq!(results[2]["sequence"], 1);
}

#[tokio::test]
async fn word_labels_answer_each_number_in_request_order() {
    let h = harness().await;
    let (status, body) = h
        .post(
            "/api/word-labels",
            None,
            &json!({ "sequences": [2, 999_999, 1] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let results = body["results"].as_array().expect("results");
    assert_eq!(results.len(), 3);
    assert_eq!(results[0]["sequence"], 2);
    assert_eq!(results[1], Value::Null, "an unknown sequence is null");
    assert_eq!(
        results[2],
        json!({
            "sequence": 1,
            "headword": "食べる",
            "reading": "たべる",
            "gloss": "to eat",
            "priority": u32::MAX,
        })
    );
}

#[tokio::test]
async fn dict_version_names_the_loaded_dictionaries() {
    let h = harness().await;
    let (status, body) = h.post("/api/dict-version", None, &json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for dict in ["jmdict", "kanji", "grammar"] {
        let id = body[dict].as_str().expect("an id once it is loaded");
        assert_eq!(id.len(), 64, "{dict}, hex SHA-256: {id}");
    }
}

#[tokio::test]
async fn lookup_prefix_finds_the_words_starting_with_the_text() {
    let h = harness().await;
    let (status, body) = h
        .post("/api/lookup-prefix", None, &json!({ "text": "たべ" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(sequences(&body["results"]), [1, 5]);
}

#[tokio::test]
async fn lookup_prefix_puts_the_exact_match_first() {
    let h = harness().await;
    let (_, body) = h
        .post("/api/lookup-prefix", None, &json!({ "text": "食べ物" }))
        .await;
    assert_eq!(body["results"][0]["sequence"], 5);
}

/// `text` as a URL holds it.
fn encoded(text: &str) -> String {
    text.bytes().map(|b| format!("%{b:02X}")).collect()
}

#[tokio::test]
async fn search_answers_all_the_search_box_shows() {
    let h = harness().await;
    let (status, body) = h
        .post("/api/search", None, &json!({ "texts": ["たべる", "はし"] }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(sequences(&body["exact"][0]), [1]);
    assert_eq!(sequences(&body["exact"][1]), [3, 4]);
    assert_eq!(sequences(&body["prefix"][0]), [1]);
    assert_eq!(sequences(&body["prefix"][1]), [3, 4]);

    let (_, body) = h
        .post("/api/search", None, &json!({ "texts": ["たべた"] }))
        .await;
    assert_eq!(body["exact"], json!([[]]), "a miss keeps its place");
    assert_eq!(sequences(&body["conjugated"]), [1]);

    let (_, body) = h
        .post("/api/search", None, &json!({ "texts": ["てもいい"] }))
        .await;
    assert_eq!(body["grammar"][0]["id"], "te-mo-ii");
}

#[tokio::test]
async fn search_takes_its_options_in_the_url_too() {
    let h = harness().await;
    let texts = format!("{},%20{}", encoded("かな"), encoded("てもいい"));
    let (status, by_url) = h
        .get(&format!("/api/search?texts={texts}&max=3&grammar_max=0"))
        .await;
    assert_eq!(status, StatusCode::OK, "{by_url}");
    let options = json!({ "texts": ["かな", "てもいい"], "max": 3, "grammar_max": 0 });
    let (_, by_json) = h.post("/api/search", None, &options).await;
    assert_eq!(by_url, by_json);
    assert_eq!(by_url["prefix"][0].as_array().expect("words").len(), 3);

    // Both have the same defaults.
    let (_, by_url) = h
        .get(&format!("/api/search?texts={}", encoded("かな")))
        .await;
    let (_, by_json) = h
        .post("/api/search", None, &json!({ "texts": ["かな"] }))
        .await;
    assert_eq!(by_url, by_json);
    assert_eq!(by_url["prefix"][0].as_array().expect("words").len(), 30);

    let (status, _) = h.get("/api/search").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no texts");
}

#[tokio::test]
async fn search_bounds_its_texts() {
    let h = harness().await;
    assert_limit(
        &h,
        "/api/search",
        json!({ "texts": vec!["食"; 4] }),
        json!({ "texts": vec!["食"; 5] }),
        "texts too large: 5 (max 4)",
    )
    .await;
    assert_limit(
        &h,
        "/api/search",
        json!({ "texts": [kana(256)] }),
        json!({ "texts": [kana(257)] }),
        "text too large: 257 (max 256)",
    )
    .await;
}

#[tokio::test]
async fn kanji_lists_the_kanji_of_a_word_and_skips_the_kana() {
    let h = harness().await;
    let (status, body) = h
        .post("/api/kanji", None, &json!({ "word": "食べ飲む" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entries = body["entries"].as_array().expect("entries");
    let in_order: Vec<_> = entries.iter().map(|e| e["literal"].clone()).collect();
    assert_eq!(in_order, [json!("食"), json!("飲")], "in the word's order");
    assert_eq!(entries[0]["meanings"], json!(["eat"]));
}

#[tokio::test]
async fn kanji_parts_lists_every_part_used_inside_a_kanji() {
    let h = harness().await;
    let (status, body) = h.post("/api/kanji-parts", None, &json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut elements: Vec<&str> = body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .map(|p| p["element"].as_str().expect("an element"))
        .collect();
    elements.sort_unstable();
    assert_eq!(elements, ["人", "欠", "良", "食"]);
}

#[tokio::test]
async fn kanji_strokes_draws_a_kanji_and_null_for_an_unknown_one() {
    let h = harness().await;
    let (status, body) = h
        .post("/api/kanji-strokes", None, &json!({ "kanji": "人" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["strokes"],
        json!([[[100, 20], [30, 190]], [[100, 60], [190, 190]]])
    );
    let (status, body) = h
        .post("/api/kanji-strokes", None, &json!({ "kanji": "欠" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["strokes"], Value::Null);
}

#[tokio::test]
async fn kanji_parts_answers_the_same_once_kept() {
    let h = harness().await;
    let (_, first) = h.post("/api/kanji-parts", None, &json!({})).await;
    let (status, second) = h.post("/api/kanji-parts", None, &json!({})).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(first, second);
}

#[tokio::test]
async fn grammar_level_lists_each_levels_points_and_keeps_each_apart() {
    let h = harness().await;
    for _ in 0..2 {
        let (status, body) = h
            .post("/api/grammar-level", None, &json!({ "level": "N5" }))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let ids: Vec<&str> = body["points"]
            .as_array()
            .expect("points")
            .iter()
            .map(|p| p["id"].as_str().expect("an id"))
            .collect();
        assert_eq!(ids, ["te-mo-ii"]);
    }
    let (_, body) = h
        .post("/api/grammar-level", None, &json!({ "level": "N1" }))
        .await;
    assert_eq!(body["points"], json!([]), "N1's own answer, not N5's");
}

#[tokio::test]
async fn kanji_by_parts_finds_kanji_containing_the_part_at_any_depth() {
    let h = harness().await;
    let (status, body) = h
        .post("/api/kanji-by-parts", None, &json!({ "parts": "良" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 飲 holds 良 only through 食.
    assert_eq!(literals(&body["kanji"]), ["良", "食", "飲"]);
    assert_eq!(body["total"], 3);
}

#[tokio::test]
async fn kanji_by_parts_caps_the_list_but_still_counts_every_match() {
    let h = harness().await;
    let (_, body) = h
        .post(
            "/api/kanji-by-parts",
            None,
            &json!({ "parts": "良", "max": 1 }),
        )
        .await;
    assert_eq!(body["kanji"].as_array().expect("kanji").len(), 1);
    assert_eq!(body["total"], 3);
}

#[tokio::test]
async fn examples_returns_sentences_for_the_word() {
    let h = harness().await;
    let (status, body) = h
        .post(
            "/api/examples",
            None,
            &json!({ "word": EXAMPLE_WORD, "max": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entries = body["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["english"], "Example 0.");
    assert_eq!(entries[0]["japanese"], "例文0を食べる。");

    let (_, body) = h
        .post("/api/examples", None, &json!({ "word": "ない" }))
        .await;
    assert_eq!(body["entries"], json!([]), "no sentences is []");
}

#[tokio::test]
async fn grammar_returns_the_points_for_the_text() {
    let h = harness().await;
    let (status, body) = h
        .post("/api/grammar", None, &json!({ "text": "行ってもいい" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entries = body["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], "te-mo-ii");
    assert_eq!(
        entries[0]["examples"][0]["ja"][1]["highlight"]["text"],
        "てもいい"
    );

    let (_, body) = h
        .post("/api/grammar", None, &json!({ "text": "全然" }))
        .await;
    assert_eq!(body["entries"], json!([]), "no points is []");
}

#[tokio::test]
async fn grammar_check_says_whether_the_answer_uses_the_point() {
    let h = harness().await;
    for (answer, kind) in [
        ("行ってもいいですか", "accepted"),
        ("行きます", "not-found"),
    ] {
        let (status, body) = h
            .post(
                "/api/grammar-check",
                None,
                &json!({ "id": "te-mo-ii", "answer": answer }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["verdict"]["kind"], kind, "{answer}");
    }
    // A point that left the dictionary: the user grades.
    let (_, body) = h
        .post(
            "/api/grammar-check",
            None,
            &json!({ "id": "gone", "answer": "行く" }),
        )
        .await;
    assert_eq!(body["verdict"]["kind"], "self-graded");
}

#[tokio::test]
async fn sentence_words_reads_a_sentence_into_its_words() {
    let h = harness().await;
    let (status, body) = h
        .post(
            "/api/sentence-words",
            None,
            &json!({ "text": "人を食べた" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let words = body["words"].as_array().expect("words");
    let found: Vec<(u64, u64)> = words
        .iter()
        .map(|w| (w["start"].as_u64().unwrap(), w["len"].as_u64().unwrap()))
        .collect();
    assert!(found.contains(&(2, 3)), "食べた as one word: {body}");
}

#[tokio::test]
async fn sentence_breakdown_gives_the_words_and_their_grammar() {
    let h = harness().await;
    let (status, body) = h
        .post(
            "/api/sentence-breakdown",
            None,
            &json!({ "text": "人を食べた" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ate = body["words"]
        .as_array()
        .expect("words")
        .iter()
        .find(|w| w["start"] == 2)
        .expect("a word at 食");
    assert_eq!(
        (ate["len"].as_u64(), ate["base"].as_str()),
        (Some(3), Some("食べる")),
        "{body}"
    );
    assert_eq!(ate["reasons"], json!(["past"]), "{body}");
    assert!(ate["entry"].is_object(), "{body}");
    assert!(body["grammar"].is_array(), "{body}");
}

#[tokio::test]
async fn grammar_check_takes_answers_of_at_most_100_chars() {
    let h = harness().await;
    assert_limit(
        &h,
        "/api/grammar-check",
        json!({ "id": "te-mo-ii", "answer": kana(100) }),
        json!({ "id": "te-mo-ii", "answer": kana(101) }),
        "answer too large: 101 (max 100)",
    )
    .await;
}

// ---- defaults for an omitted `max` -------------------------------------------

#[tokio::test]
async fn an_omitted_max_uses_the_endpoint_default() {
    let h = harness().await;

    let (_, body) = h
        .post("/api/lookup-prefix", None, &json!({ "text": "かな" }))
        .await;
    assert_eq!(body["results"].as_array().expect("results").len(), 30);

    let (_, body) = h
        .post("/api/examples", None, &json!({ "word": EXAMPLE_WORD }))
        .await;
    assert_eq!(body["entries"].as_array().expect("entries").len(), 5);
}

// ---- input limits ------------------------------------------------------------

/// Posts `at_limit` then `over_limit` to `path`: the first must succeed, the
/// second must be a 400 whose error names the field and the limit.
async fn assert_limit(h: &Harness, path: &str, at_limit: Value, over_limit: Value, error: &str) {
    let (status, body) = h.post(path, None, &at_limit).await;
    assert_eq!(status, StatusCode::OK, "{path} at the limit: {body}");
    let (status, body) = h.post(path, None, &over_limit).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{path} over the limit");
    assert_eq!(body["error"], error, "{path}");
}

#[tokio::test]
async fn lookup_takes_at_most_1000_words() {
    let h = harness().await;
    assert_limit(
        &h,
        "/api/lookup",
        json!({ "words": vec!["あ"; 1_000] }),
        json!({ "words": vec!["あ"; 1_001] }),
        "words too large: 1001 (max 1000)",
    )
    .await;
}

#[tokio::test]
async fn sequence_lookups_take_at_most_20000_sequences() {
    let h = harness().await;
    for path in ["/api/lookup-by-sequence", "/api/word-labels"] {
        assert_limit(
            &h,
            path,
            json!({ "sequences": vec![1; 20_000] }),
            json!({ "sequences": vec![1; 20_001] }),
            "sequences too large: 20001 (max 20000)",
        )
        .await;
    }
}

/// The text limits count chars, not bytes: 256 kana is 768 bytes and passes.
#[tokio::test]
async fn text_inputs_take_at_most_256_chars() {
    let h = harness().await;
    for (path, field) in [
        ("/api/lookup-prefix", "text"),
        ("/api/kanji", "word"),
        ("/api/examples", "word"),
        ("/api/grammar", "text"),
        ("/api/sentence-words", "text"),
        ("/api/sentence-breakdown", "text"),
    ] {
        assert_limit(
            &h,
            path,
            json!({ field: kana(256) }),
            json!({ field: kana(257) }),
            &format!("{field} too large: 257 (max 256)"),
        )
        .await;
    }
}

#[tokio::test]
async fn kanji_by_parts_takes_at_most_16_parts() {
    let h = harness().await;
    assert_limit(
        &h,
        "/api/kanji-by-parts",
        json!({ "parts": "良".repeat(16) }),
        json!({ "parts": "良".repeat(17) }),
        "parts too large: 17 (max 16)",
    )
    .await;
}

// ---- rate limit --------------------------------------------------------------

#[tokio::test]
async fn the_lookup_routes_share_one_rate_limit() {
    ensure_dicts();
    let one = Quota::per_hour(const { NonZeroU32::new(1).unwrap() });
    let roomy = Quota::per_second(const { NonZeroU32::new(10_000).unwrap() });
    let h = Harness::with_quotas(roomy, roomy, one).await;

    let (status, _) = h
        .post("/api/lookup", None, &json!({ "words": ["食べる"] }))
        .await;
    assert_eq!(status, StatusCode::OK);

    // Every route the quota covers, each after the one request it allows.
    for (path, body) in [
        ("/api/lookup", json!({ "words": ["食べる"] })),
        ("/api/lookup-by-sequence", json!({ "sequences": [1] })),
        ("/api/word-labels", json!({ "sequences": [1] })),
        ("/api/dict-version", json!({})),
        ("/api/lookup-prefix", json!({ "text": "たべ" })),
        ("/api/search", json!({ "texts": ["たべ"] })),
        ("/api/kanji", json!({ "word": "食" })),
        ("/api/kanji-parts", json!({})),
        ("/api/kanji-strokes", json!({ "kanji": "人" })),
        ("/api/kanji-by-parts", json!({ "parts": "良" })),
        ("/api/examples", json!({ "word": EXAMPLE_WORD })),
        ("/api/grammar", json!({ "text": "てもいい" })),
        (
            "/api/grammar-check",
            json!({ "id": "te-mo-ii", "answer": "てもいい" }),
        ),
    ] {
        let (status, _) = h.post(path, None, &body).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{path}");
    }
}
