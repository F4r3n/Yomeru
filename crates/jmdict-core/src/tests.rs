use jmdict_types::PartOfSpeech;
use once_cell::sync::OnceCell;

use crate::dictionary::init_for_testing;
use crate::lookup::{lookup, lookup_longest_match, lookup_prefix};
use crate::test_utils::{build_binary, word as make_entry};

#[path = "../tests/reference/mod.rs"]
mod reference;

static INIT: OnceCell<()> = OnceCell::new();

pub(crate) fn ensure_test_dict() {
    INIT.get_or_init(|| {
        let bytes = build_test_binary();
        init_for_testing(&bytes).expect("failed to init test dict");
    });
}

fn build_test_binary() -> Vec<u8> {
    let entries = vec![
        make_entry(
            1,
            "飲む",
            "のむ",
            vec![PartOfSpeech::VerbGodanMu],
            "to drink",
        ),
        make_entry(
            2,
            "食べる",
            "たべる",
            vec![PartOfSpeech::VerbIchidan],
            "to eat",
        ),
        make_entry(
            3,
            "美しい",
            "うつくしい",
            vec![PartOfSpeech::Adjective],
            "beautiful",
        ),
        make_entry(4, "日本", "にほん", vec![PartOfSpeech::Noun], "Japan"),
        make_entry(5, "本", "ほん", vec![PartOfSpeech::Noun], "book"),
        // Two entries sharing the reading はし, to tell entries apart by sequence.
        make_entry(6, "橋", "はし", vec![PartOfSpeech::Noun], "bridge"),
        make_entry(7, "箸", "はし", vec![PartOfSpeech::Noun], "chopsticks"),
        // Longer keys, and keys inside keys, so a walk of the FST along a
        // text goes deep before parting from it (see `same_answers_as_the_reference`).
        make_entry(
            8,
            "食べさせる",
            "たべさせる",
            vec![PartOfSpeech::VerbIchidan],
            "to feed",
        ),
        make_entry(9, "勉強", "べんきょう", vec![PartOfSpeech::Noun], "study"),
        make_entry(
            10,
            "勉強する",
            "べんきょうする",
            vec![PartOfSpeech::VerbSuru],
            "to study",
        ),
        make_entry(
            11,
            "書く",
            "かく",
            vec![PartOfSpeech::VerbGodanKu],
            "to write",
        ),
        make_entry(12, "喫茶店", "きっさてん", vec![PartOfSpeech::Noun], "café"),
        // For the lattice (`segment`): が|ある, where the longest match
        // reads the interjection があ and leaves る over; は|ない, which the
        // ichidan rule ない → る would read as 張る conjugated.
        make_entry(13, "", "が", vec![PartOfSpeech::Particle], "subject marker"),
        make_entry(14, "", "があ", vec![PartOfSpeech::Interjection], "caw"),
        make_entry(
            15,
            "有る",
            "ある",
            vec![PartOfSpeech::VerbGodanRuIrr],
            "to be",
        ),
        make_entry(16, "", "は", vec![PartOfSpeech::Particle], "topic marker"),
        make_entry(
            17,
            "張る",
            "はる",
            vec![PartOfSpeech::VerbGodanRu],
            "to stretch",
        ),
        make_entry(
            18,
            "",
            "ない",
            vec![PartOfSpeech::AuxiliaryAdjective],
            "not",
        ),
        // Verb forms only the lattice reads (知り, 泣かん), and a noun
        // taking する, which is no godan verb (破滅).
        make_entry(
            19,
            "知る",
            "しる",
            vec![PartOfSpeech::VerbGodanRu],
            "to know",
        ),
        make_entry(20, "", "つつ", vec![PartOfSpeech::Particle], "while"),
        make_entry(
            21,
            "泣く",
            "なく",
            vec![PartOfSpeech::VerbGodanKu],
            "to cry",
        ),
        make_entry(
            22,
            "破滅",
            "はめつ",
            vec![PartOfSpeech::Noun, PartOfSpeech::VerbSuru],
            "ruin",
        ),
        // A conjugated verb's stem (言われ, of 言われる) and a godan
        // imperative spelled like a potential's stem (止まれ).
        make_entry(23, "言う", "いう", vec![PartOfSpeech::VerbGodanU], "to say"),
        make_entry(
            24,
            "止まる",
            "とまる",
            vec![PartOfSpeech::VerbGodanRu],
            "to stop",
        ),
        // A later sense in kana: a field's term (the Noh シテ of 仕手), and
        // an everyday one.
        with_kana_sense(
            make_entry(25, "仕手", "して", vec![PartOfSpeech::Noun], "doer"),
            true,
        ),
        with_kana_sense(
            make_entry(26, "其処", "そこ", vec![PartOfSpeech::Noun], "there"),
            false,
        ),
        // A godan verb whose potential is spelled as an ichidan verb of its
        // own: 切り抜けた.
        make_entry(
            27,
            "切り抜く",
            "きりぬく",
            vec![PartOfSpeech::VerbGodanKu],
            "to cut out",
        ),
        make_entry(
            28,
            "切り抜ける",
            "きりぬける",
            vec![PartOfSpeech::VerbIchidan],
            "to get through",
        ),
        // A name no entry holds, before an honorific: 田中さん.
        make_entry(29, "田", "た", vec![PartOfSpeech::Noun], "rice field"),
        make_entry(30, "中", "なか", vec![PartOfSpeech::Noun], "inside"),
        make_entry(31, "", "さん", vec![PartOfSpeech::Suffix], "Mr., Ms."),
        // Sharing よい: the rarer word has the lower sequence.
        with_reading_tags(
            make_entry(32, "宵", "よい", vec![PartOfSpeech::Noun], "evening"),
            &["news2", "nf27"],
        ),
        with_reading_tags(
            make_entry(33, "良い", "よい", vec![PartOfSpeech::Adjective], "good"),
            &["ichi1", "nf08"],
        ),
        // Sharing a spelling as common in both: 礎 is the headword of the
        // later entry only (本 of ほん, not of もと).
        with_kanji(
            make_entry(34, "基", "もとい", vec![PartOfSpeech::Noun], "basis"),
            &[("基", true), ("礎", true)],
        ),
        with_kanji(
            make_entry(
                35,
                "礎",
                "いしずえ",
                vec![PartOfSpeech::Noun],
                "cornerstone",
            ),
            &[("礎", true)],
        ),
        // The same untagged: 香 says nothing of which is commoner.
        with_kanji(
            make_entry(36, "香り", "かおり", vec![PartOfSpeech::Noun], "scent"),
            &[("香り", true), ("香", false)],
        ),
        make_entry(37, "香", "きょう", vec![PartOfSpeech::Noun], "lance"),
        // An adjective's stem before すぎる, against a noun spelled as its
        // head: 難し|すぎる, not 難|しすぎる.
        make_entry(
            38,
            "難しい",
            "むずかしい",
            vec![PartOfSpeech::Adjective],
            "difficult",
        ),
        make_entry(39, "難", "なん", vec![PartOfSpeech::Noun], "difficulty"),
        make_entry(
            40,
            "過ぎる",
            "すぎる",
            vec![PartOfSpeech::VerbIchidan],
            "to exceed",
        ),
        // A kanji word and a katakana one JMdict also lists whole.
        with_kanji(
            make_entry(
                41,
                "新型",
                "しんがた",
                vec![PartOfSpeech::Noun],
                "new model",
            ),
            &[("新型", true)],
        ),
        with_reading_tags(
            make_entry(
                42,
                "",
                "インフルエンザ",
                vec![PartOfSpeech::Noun],
                "influenza",
            ),
            &["gai1"],
        ),
        make_entry(
            43,
            "新型インフルエンザ",
            "しんがたインフルエンザ",
            vec![PartOfSpeech::Noun],
            "novel influenza",
        ),
        make_entry(44, "為る", "する", vec![PartOfSpeech::VerbSuru], "to do"),
        // After a て form: みる's stem and たい "want", not 鯛.
        make_entry(
            45,
            "見る",
            "みる",
            vec![PartOfSpeech::VerbIchidan],
            "to see",
        ),
        make_entry(
            46,
            "",
            "たい",
            vec![PartOfSpeech::AuxiliaryAdjective],
            "want to",
        ),
        with_kana_sense(
            make_entry(47, "鯛", "たい", vec![PartOfSpeech::Noun], "sea bream"),
            false,
        ),
        // Its ん negative はらさん, more likely a name and さん.
        make_entry(
            48,
            "晴らす",
            "はらす",
            vec![PartOfSpeech::VerbGodanSu],
            "to dispel",
        ),
        // Nouns of two words and の: 目|の|不自由 shows its の, 気の毒 not.
        make_entry(49, "目", "め", vec![PartOfSpeech::Noun], "eye"),
        make_entry(50, "", "の", vec![PartOfSpeech::Particle], "of"),
        make_entry(
            51,
            "不自由",
            "ふじゆう",
            vec![PartOfSpeech::AdjectiveNa],
            "discomfort",
        ),
        make_entry(
            52,
            "目の不自由",
            "めのふじゆう",
            vec![PartOfSpeech::Noun],
            "blindness",
        ),
        make_entry(53, "気", "き", vec![PartOfSpeech::Noun], "spirit"),
        make_entry(54, "毒", "どく", vec![PartOfSpeech::Noun], "poison"),
        make_entry(
            55,
            "気の毒",
            "きのどく",
            vec![PartOfSpeech::AdjectiveNa],
            "pitiful",
        ),
        // Numbers, which JMdict spells in full-width digits.
        make_entry(56, "２人", "ふたり", vec![PartOfSpeech::Noun], "two people"),
        make_entry(
            57,
            "１日",
            "ついたち",
            vec![PartOfSpeech::Noun],
            "first day of the month",
        ),
        make_entry(58, "１日", "いちにち", vec![PartOfSpeech::Noun], "one day"),
        make_entry(59, "人", "じん", vec![PartOfSpeech::Suffix], "-ian"),
        make_entry(
            60,
            "人",
            "にん",
            vec![PartOfSpeech::Counter],
            "counter for people",
        ),
        make_entry(61, "３日", "みっか", vec![PartOfSpeech::Noun], "three days"),
        make_entry(62, "日間", "にっかん", vec![PartOfSpeech::Noun], "daytime"),
        make_entry(63, "間", "かん", vec![PartOfSpeech::Suffix], "interval"),
        make_entry(64, "５月", "ごがつ", vec![PartOfSpeech::Noun], "May"),
        make_entry(65, "月", "つき", vec![PartOfSpeech::Noun], "month"),
        make_entry(66, "日", "ひ", vec![PartOfSpeech::Noun], "day"),
        make_entry(
            67,
            "大して",
            "たいして",
            vec![PartOfSpeech::Adverb],
            "(not) very",
        ),
    ];
    build_binary(&entries)
}

/// `e` with a second sense marked usually kana, a Noh term if `noh`.
fn with_kana_sense(mut e: jmdict_types::WordEntry, noh: bool) -> jmdict_types::WordEntry {
    use jmdict_types::{Field, Misc, Sense};
    e.senses.push(Sense {
        pos: vec![PartOfSpeech::Noun],
        misc: vec![Misc::UsuallyKana],
        fields: if noh { vec![Field::Noh] } else { vec![] },
        ..Sense::default()
    });
    e
}

/// `e` with `forms` as its kanji spellings, each tagged ichi1 or not.
fn with_kanji(mut e: jmdict_types::WordEntry, forms: &[(&str, bool)]) -> jmdict_types::WordEntry {
    e.kanji_forms = forms
        .iter()
        .map(|&(text, common)| jmdict_types::KanjiElement {
            text: text.to_owned(),
            info: vec![],
            priorities: if common {
                jmdict_types::Freq::from_tag("ichi1").into_iter().collect()
            } else {
                vec![]
            },
        })
        .collect();
    e
}

/// `e` with its reading tagged with JMdict priority `tags`.
fn with_reading_tags(mut e: jmdict_types::WordEntry, tags: &[&str]) -> jmdict_types::WordEntry {
    e.reading_forms[0].priorities = tags
        .iter()
        .filter_map(|t| jmdict_types::Freq::from_tag(t))
        .collect();
    e
}

// ── lookup (exact) ────────────────────────────────────────────────────────────

#[test]
fn exact_lookup_by_kanji() {
    ensure_test_dict();
    let entries = lookup("飲む");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "飲む");
}

#[test]
fn exact_lookup_by_reading() {
    ensure_test_dict();
    let entries = lookup("のむ");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].primary_reading(), "のむ");
}

#[test]
fn shared_reading_lists_the_commonest_entry_first() {
    ensure_test_dict();
    assert_eq!(lookup("よい")[0].headword(), "良い");
    let (entries, _) = lookup_longest_match("よい。", 20).unwrap();
    assert_eq!(entries[0].headword(), "良い");
}

#[test]
fn a_tie_goes_to_the_entry_a_common_spelling_heads() {
    ensure_test_dict();
    assert_eq!(lookup("礎")[0].headword(), "礎");
    let words = crate::segment::segment("礎");
    assert_eq!(words[0].entry.unwrap().headword(), "礎");
    // Untagged, the order stays JMdict's.
    assert_eq!(lookup("香")[0].headword(), "香り");
}

#[test]
fn exact_lookup_miss() {
    ensure_test_dict();
    let entries = lookup("走る");
    assert!(entries.is_empty());
}

// ── lookup_longest_match (surface + deinflection) ─────────────────────────────

#[test]
fn longest_match_surface_with_trailing_text() {
    ensure_test_dict();
    // "食べる話" — longest match should return 食べる
    let (entries, _match_len) = lookup_longest_match("食べる話", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "食べる");
}

#[test]
fn deinflect_ichidan_past() {
    ensure_test_dict();
    // 食べた → 食べる (ichidan: た → る)
    let (entries, _) = lookup_longest_match("食べた", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "食べる");
}

#[test]
fn deinflect_ichidan_negative() {
    ensure_test_dict();
    // 食べない → 食べる (ichidan: ない → る)
    let (entries, _match_len) = lookup_longest_match("食べない", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "食べる");
}

#[test]
fn deinflect_godan_te_form() {
    ensure_test_dict();
    // 飲んで → 飲む (godan mu: んで → む)
    let (entries, _match_len) = lookup_longest_match("飲んで", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "飲む");
}

#[test]
fn deinflect_godan_negative() {
    ensure_test_dict();
    // 飲まない → 飲む (godan mu: まない → む)
    let (entries, _match_len) = lookup_longest_match("飲まない", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "飲む");
}

#[test]
fn deinflect_godan_past() {
    ensure_test_dict();
    // 飲んだ → 飲む (godan mu: んだ → む)
    let (entries, _match_len) = lookup_longest_match("飲んだ", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "飲む");
}

#[test]
fn deinflect_i_adj_past() {
    ensure_test_dict();
    // 美しかった → 美しい (i-adj: かった → い)
    let (entries, _match_len) = lookup_longest_match("美しかった", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "美しい");
}

#[test]
fn deinflect_i_adj_negative() {
    ensure_test_dict();
    // 美しくない → 美しい (i-adj: くない → い)
    let (entries, _match_len) = lookup_longest_match("美しくない", 20).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].headword(), "美しい");
}

#[test]
fn longest_match_no_result() {
    ensure_test_dict();
    let result = lookup_longest_match("走った", 20);
    assert!(result.is_none());
}

#[test]
fn match_len_surface_exact() {
    ensure_test_dict();
    // Surface match: "食べる" = 3 chars
    let (entries, match_len) = lookup_longest_match("食べる", 20).unwrap();
    assert!(!entries.is_empty());
    assert_eq!(match_len, 3);
}

#[test]
fn match_len_surface_with_trailing() {
    ensure_test_dict();
    // "食べる話" — match is "食べる" (3 chars), "話" is trailing
    let (entries, match_len) = lookup_longest_match("食べる話", 20).unwrap();
    assert!(!entries.is_empty());
    assert_eq!(match_len, 3);
}

#[test]
fn match_len_deinflected() {
    ensure_test_dict();
    // "食べた" (3-char surface) deinflects to 食べる — surface was 3 chars
    let (_, match_len) = lookup_longest_match("食べた", 20).unwrap();
    assert_eq!(match_len, 3);
}

// ── lookup_prefix ─────────────────────────────────────────────────────────────

#[test]
fn prefix_search_finds_entry() {
    ensure_test_dict();
    let entries = lookup_prefix("飲", 10);
    assert!(entries.iter().any(|e| e.headword() == "飲む"));
}

#[test]
fn prefix_search_exact_match_included() {
    ensure_test_dict();
    // Exact key "食べる" also shows up in a prefix search for itself
    let entries = lookup_prefix("食べる", 10);
    assert!(entries.iter().any(|e| e.headword() == "食べる"));
}

#[test]
fn prefix_search_empty_on_no_match() {
    ensure_test_dict();
    let entries = lookup_prefix("走", 10);
    assert!(entries.is_empty());
}

#[test]
fn prefix_search_respects_max_results() {
    ensure_test_dict();
    // Asking for max 1 result should never return more
    let entries = lookup_prefix("", 1);
    assert!(entries.len() <= 1);
}

// ---- find_in_text -------------------------------------------------------

/// The sequences of the entries headed by `words`, as a card set would hold them.
fn known(words: &[&str]) -> std::collections::HashSet<u32> {
    words
        .iter()
        .flat_map(|w| crate::lookup(w))
        .map(|e| e.sequence.to_native())
        .collect()
}

#[test]
fn find_in_text_locates_a_known_word() {
    ensure_test_dict();
    let hits = crate::find_in_text("私は飲む", &known(&["飲む"]));
    // "私は" is 2 UTF-16 units, "飲む" is 2 more.
    assert_eq!(hits, vec![[2, 2]]);
}

#[test]
fn find_in_text_ignores_unknown_words() {
    ensure_test_dict();
    assert!(crate::find_in_text("私は飲む", &known(&["食べる"])).is_empty());
}

#[test]
fn find_in_text_empty_known_set_matches_nothing() {
    ensure_test_dict();
    assert!(crate::find_in_text("飲む", &known(&[])).is_empty());
}

#[test]
fn find_in_text_matches_inflected_form() {
    ensure_test_dict();
    // 飲んで deinflects to 飲む; the highlight must cover the surface form.
    let hits = crate::find_in_text("飲んでいる", &known(&["飲む"]));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0][0], 0);
    assert!(hits[0][1] >= 3, "should span the inflected surface form");
}

#[test]
fn find_in_text_offsets_are_utf16_not_chars() {
    // The regression this guards: DOM Range offsets are UTF-16 code units, so
    // an astral-plane char ahead of the match must shift it by 2, not 1.
    // 𝄞 (U+1D11E) is one char but two UTF-16 units.
    ensure_test_dict();
    let hits = crate::find_in_text("𝄞飲む", &known(&["飲む"]));
    assert_eq!(hits, vec![[2, 2]], "char index would wrongly report 1");
}

#[test]
fn find_in_text_counts_astral_chars_inside_the_run() {
    ensure_test_dict();
    let hits = crate::find_in_text("𝄞𝄞食べる", &known(&["食べる"]));
    assert_eq!(hits, vec![[4, 3]]);
}

#[test]
fn find_in_text_finds_multiple_occurrences() {
    ensure_test_dict();
    let hits = crate::find_in_text("飲む、飲む", &known(&["飲む"]));
    assert_eq!(hits, vec![[0, 2], [3, 2]]);
}

#[test]
fn find_in_text_advances_past_a_match() {
    // A match must not be re-scanned from its interior, which would emit
    // overlapping ranges.
    ensure_test_dict();
    let hits = crate::find_in_text("美しい", &known(&["美しい"]));
    assert_eq!(hits, vec![[0, 3]]);
}

#[test]
fn find_in_text_skips_known_word_inside_unknown_word() {
    // 本 is known, but in 日本 it is part of a longer, unknown word. Scanning
    // must step over 日本 as a unit rather than re-matching from its interior.
    ensure_test_dict();
    assert!(crate::find_in_text("日本で", &known(&["本"])).is_empty());
    assert_eq!(
        crate::find_in_text("日本の本", &known(&["本"])),
        vec![[3, 1]]
    );
}

#[test]
fn find_in_text_matches_by_entry_not_by_string() {
    // 橋 and 箸 share the key はし, so they land in one lookup group. Only the
    // saved entry's own spelling may be underlined; the other entry's must not.
    ensure_test_dict();
    let bridge: std::collections::HashSet<u32> = [6].into_iter().collect();
    assert_eq!(crate::find_in_text("橋を渡る", &bridge), vec![[0, 1]]);
    assert!(crate::find_in_text("箸で", &bridge).is_empty());
}

// ── FstWalk ───────────────────────────────────────────────────────────────────

#[test]
fn walk_answers_like_a_plain_fst_get() {
    use crate::dictionary::{FstWalk, fst_get};
    ensure_test_dict();
    let mut walk = FstWalk::default();
    for text in [
        "食べさせられなかった",
        "飲んでいた",
        "のむ",
        "美しくない話",
        "abc",
        "",
    ] {
        walk.walk(text);
        // Every prefix of the text, and each with its tail swapped for
        // something else: keys that share the text's start, then part from it.
        let mut keys: Vec<String> = Vec::new();
        for (i, _) in text
            .char_indices()
            .chain(std::iter::once((text.len(), ' ')))
        {
            let head = &text[..i];
            keys.push(head.to_owned());
            for tail in ["る", "む", "い", "ない", "x"] {
                keys.push(format!("{head}{tail}"));
            }
        }
        for key in &keys {
            assert_eq!(
                walk.get(text, key),
                fst_get(key),
                "{key:?} against {text:?}"
            );
        }
    }
}

// ── Against the plain lookup ──────────────────────────────────────────────────

fn sequences(key: &str) -> Vec<u32> {
    lookup(key).iter().map(|e| e.sequence.to_native()).collect()
}

/// Texts around every key: inflected the ways the rules undo, cut short,
/// run into each other, and inside other text.
fn generated_texts() -> Vec<String> {
    let keys = [
        "飲む",
        "のむ",
        "食べる",
        "たべる",
        "美しい",
        "うつくしい",
        "日本",
        "にほん",
        "本",
        "ほん",
        "橋",
        "箸",
        "はし",
        "食べさせる",
        "たべさせる",
        "勉強",
        "べんきょう",
        "勉強する",
        "べんきょうする",
        "書く",
        "かく",
        "喫茶店",
        "きっさてん",
    ];
    let endings = [
        "",
        "た",
        "て",
        "ない",
        "なかった",
        "ている",
        "ていた",
        "られる",
        "られなかった",
        "させられなかった",
        "ます",
        "ました",
        "ませんでした",
        "ず",
        "ずに",
        "んで",
        "んだ",
        "まない",
        "いた",
        "かない",
        "くない",
        "かった",
        "した",
        "しない",
        "せず",
        "る",
    ];
    let mut words: Vec<String> = Vec::new();
    for k in keys {
        words.push(k.to_owned());
        // The key itself followed by an ending, and its stem (last kana off).
        let stem: String = {
            let mut cs: Vec<char> = k.chars().collect();
            cs.pop();
            cs.into_iter().collect()
        };
        for e in endings {
            words.push(format!("{k}{e}"));
            words.push(format!("{stem}{e}"));
        }
        // Cut short: every proper prefix.
        for (i, _) in k.char_indices().skip(1) {
            words.push(k[..i].to_owned());
        }
    }
    let mut texts: Vec<String> = Vec::new();
    for w in &words {
        for (before, after) in [
            ("", ""),
            ("私は", "話"),
            ("x", "。"),
            ("", "ですね"),
            ("の", "本"),
        ] {
            texts.push(format!("{before}{w}{after}"));
        }
    }
    // Two keys run together, which a longest match must split right.
    for a in keys {
        for b in keys {
            texts.push(format!("{a}{b}"));
        }
    }
    texts
}

#[test]
fn same_answers_as_the_reference() {
    ensure_test_dict();
    let texts = generated_texts();
    assert!(texts.len() > 5000, "{} texts", texts.len());
    for text in &texts {
        // The smallest window, one that cuts most keys short, and the scan's.
        for max_chars in [1, 3, 20] {
            let fast = lookup_longest_match(text, max_chars)
                .map(|(es, n)| (es.iter().map(|e| e.sequence.to_native()).collect(), n));
            assert_eq!(
                fast,
                reference::longest_match(text, max_chars, &sequences),
                "lookup_longest_match({text:?}, {max_chars})"
            );
        }
    }
    // find_in_text keeps its buffers across positions: run it per text, and
    // over a page of them (a sample: a debug build scans ~30 µs a position).
    let all: std::collections::HashSet<u32> = (1..=12).collect();
    let page = texts
        .iter()
        .step_by(7)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("、");
    assert_eq!(
        crate::find_in_text(&page, &all),
        reference::find_in_text(&page, &all, &sequences)
    );
    for text in &texts {
        assert_eq!(
            crate::find_in_text(text, &all),
            reference::find_in_text(text, &all, &sequences),
            "find_in_text({text:?})"
        );
    }
}

// ── vocab::sentence_words ─────────────────────────────────────────────────────

#[test]
fn a_sentence_is_read_into_its_words() {
    ensure_test_dict();
    let found = crate::vocab::sentence_words("日本で本を飲みました");
    assert_eq!(
        found.last().unwrap().reasons,
        deinflect::Reasons::of(&[deinflect::Reason::Past, deinflect::Reason::Polite])
    );
    let words: Vec<(usize, usize, String)> = found
        .into_iter()
        .map(|w| (w.start, w.len, w.entry.headword().to_string()))
        .collect();
    // で and を are no words of the test dictionary: skipped.
    assert_eq!(
        words,
        [
            (0, 2, "日本".to_string()),
            (3, 1, "本".to_string()),
            (5, 5, "飲む".to_string()),
        ]
    );
    assert!(crate::vocab::sentence_words("").is_empty());
}

// ── segment ───────────────────────────────────────────────────────────────────

fn split(sentence: &str) -> Vec<String> {
    crate::segment::segment(sentence)
        .into_iter()
        .map(|w| sentence.chars().skip(w.start).take(w.len).collect())
        .collect()
}

#[test]
fn a_kana_predicate_wins_over_a_kana_noun_spelled_the_same() {
    ensure_test_dict();
    let gap = |costs: &crate::segment::Costs| {
        let cost = |head: &str| {
            crate::segment::candidates_at("よい", 0, costs)
                .into_iter()
                .find(|c| c.len == 2 && c.headword == head)
                .map(|c| c.cost)
                .unwrap()
        };
        cost("宵") - cost("良い")
    };
    // よい is 良い, not 宵 "evening": the noun pays kana_noun.
    let costs = crate::segment::Costs::default();
    let without = costs.clone().with("kana_noun=0").unwrap();
    assert_eq!(gap(&costs) - gap(&without), costs.kana_noun);
    assert!(gap(&costs) > 0);
}

#[test]
fn shi_is_the_stem_of_suru() {
    ensure_test_dict();
    let costs = crate::segment::Costs::default();
    let stem = crate::segment::candidates_at("し", 0, &costs)
        .into_iter()
        .find(|c| c.headword == "為る" && c.class == crate::segment::Class::Verb)
        .unwrap();
    assert_eq!(stem.cost, costs.word + costs.extra_form);
}

#[test]
fn a_kana_n_negative_in_san_pays_for_the_honorific() {
    ensure_test_dict();
    let costs = crate::segment::Costs::default();
    let cost = |c: &crate::segment::Costs| {
        crate::segment::candidates_at("はらさん", 0, c)
            .into_iter()
            .find(|n| n.headword == "晴らす")
            .unwrap()
            .cost
    };
    let free = costs.clone().with("san_negative=0").unwrap();
    assert_eq!(cost(&costs) - cost(&free), costs.san_negative);
}

#[test]
fn a_noun_of_a_word_no_and_a_na_adjective_shows_its_no() {
    ensure_test_dict();
    let bases = |s: &str| {
        crate::segment::split_no_compound(s)
            .map(|w| w.iter().map(|w| w.base.clone()).collect::<Vec<_>>())
    };
    assert_eq!(bases("目の不自由").unwrap(), ["目", "の", "不自由"]);
    // Ending in a noun: a word, or an idiom, of its own.
    assert_eq!(bases("気の毒"), None);
}

#[test]
fn a_kanji_and_katakana_compound_reads_as_its_words() {
    ensure_test_dict();
    let costs = crate::segment::Costs::default();
    let words = crate::segment::segment_with("新型インフルエンザ", &costs);
    let spans: Vec<usize> = words.iter().map(|w| w.len).collect();
    assert_eq!(spans, [2, 7]);
}

#[test]
fn an_adjectives_stem_stands_before_sugiru() {
    ensure_test_dict();
    assert_eq!(split("難しすぎる"), ["難し", "すぎる"]);
    assert_eq!(crate::segment::segment("難しすぎる")[0].base, "難しい");
}

#[test]
fn the_lattice_reads_two_words_over_a_word_and_a_leftover() {
    ensure_test_dict();
    // The longest match takes があ, and る is no word.
    assert_eq!(lookup_longest_match("がある", 20).map(|(_, n)| n), Some(2));
    assert_eq!(split("本がある"), ["本", "が", "ある"]);
}

#[test]
fn kanji_before_an_honorific_read_as_one_name() {
    ensure_test_dict();
    assert_eq!(split("田中さんは"), ["田中", "さん", "は"]);
    // Without it too, as lone kanji in a row.
    assert_eq!(split("田中は"), ["田中", "は"]);
}

#[test]
fn a_field_terms_kana_isnt_the_words() {
    ensure_test_dict();
    let costs = crate::segment::Costs::default();
    let noun = |text: &str| {
        crate::segment::candidates_at(text, 0, &costs)
            .into_iter()
            .find(|c| c.len == 2 && c.class == crate::segment::Class::Noun)
            .map(|c| c.cost)
            .unwrap()
    };
    // して is 仕手 in kana, whose kana sense is Noh's: it pays for it;
    // そこ, usually kana in everyday writing, doesn't.
    assert_eq!(noun("して") - noun("そこ"), costs.kana_for_kanji);
}

#[test]
fn a_godan_verb_conjugates_only_in_its_row() {
    ensure_test_dict();
    // ない → る makes はない a form of はる (張る), but 張る's negative is
    // はらない.
    assert_eq!(split("本はない"), ["本", "は", "ない"]);
    assert_eq!(split("本をはらない"), ["本", "を", "はらない"]);
}

#[test]
fn a_word_carries_its_base_and_conjugation() {
    ensure_test_dict();
    let words = crate::segment::segment("日本で書いた");
    let last = words.last().unwrap();
    assert_eq!(last.base, "書く");
    assert!(last.reasons.contains(deinflect::Reason::Past));
    assert_eq!(last.entry.unwrap().sequence.to_native(), 11);
    // で isn't a word here: it comes out as text no entry covers.
    assert_eq!(split("日本で書いた"), ["日本", "で", "書いた"]);
    assert!(words[1].entry.is_none());
    assert!(crate::segment::segment("").is_empty());
}

#[test]
fn the_lattice_reads_a_bare_masu_stem_and_the_negative_n() {
    ensure_test_dict();
    assert_eq!(split("知りつつ"), ["知り", "つつ"]);
    let words = crate::segment::segment("知りつつ泣かん");
    assert_eq!(words[0].base, "知る");
    assert!(words[0].reasons.contains(deinflect::Reason::MasuStem));
    assert_eq!(words[2].base, "泣く");
    assert!(words[2].reasons.contains(deinflect::Reason::Negative));
    // An ichidan verb's too, but not its る said short before の.
    let words = crate::segment::segment("食べん");
    assert_eq!(words[0].base, "食べる");
    assert!(words[0].reasons.contains(deinflect::Reason::Negative));
    let words = crate::segment::segment("食べんの");
    assert!(!words[0].reasons.contains(deinflect::Reason::Negative));
}

#[test]
fn a_noun_taking_suru_isnt_a_godan_verb() {
    ensure_test_dict();
    // った → つ would make はめった 破滅 (はめつ) conjugated.
    let words = crate::segment::segment("はめった");
    assert!(
        words
            .iter()
            .all(|w| w.entry.is_none_or(|e| e.sequence.to_native() != 22)),
        "{:?}",
        words.iter().map(|w| &w.base).collect::<Vec<_>>()
    );
}

#[test]
fn a_conjugated_verbs_stem_reads_back_to_the_verb() {
    ensure_test_dict();
    let words = crate::segment::segment("言われ");
    assert_eq!(words[0].base, "言う");
    assert!(words[0].reasons.contains(deinflect::Reason::Passive));
    assert!(words[0].reasons.contains(deinflect::Reason::MasuStem));
    // The plain reading comes first: 止まれ is an imperative.
    let words = crate::segment::segment("止まれ");
    assert_eq!(words[0].base, "止まる");
    assert!(words[0].reasons.contains(deinflect::Reason::Imperative));
    assert!(!words[0].reasons.contains(deinflect::Reason::MasuStem));
}

#[test]
fn a_potential_gives_way_to_a_verb_spelled_the_same() {
    ensure_test_dict();
    let costs = crate::segment::Costs::default();
    let cost = |base: &str| {
        crate::segment::candidates_at("切り抜けた", 0, &costs)
            .into_iter()
            .find(|c| c.len == 5 && c.headword == base)
            .map(|c| c.cost)
            .unwrap()
    };
    // 切り抜ける's past, not 切り抜く's potential.
    assert!(cost("切り抜ける") < cost("切り抜く"));
    assert_eq!(
        crate::segment::segment("切り抜けた")
            .first()
            .map(|w| w.base.clone()),
        Some("切り抜ける".to_owned())
    );
}

#[test]
fn training_names_the_features_it_moves() {
    use crate::segment::learned::{Boundary, Example, Model, Settings};
    use Boundary::{Forbidden, Required};
    ensure_test_dict();
    // The hand costs read 田中 as a name: say it is 田 / 中.
    let examples = [Example {
        sentence: "田中さんは".to_owned(),
        bounds: vec![Required, Required, Required, Forbidden, Required, Required],
    }];
    let settings = Settings {
        epochs: 1,
        step: 100.0,
    };
    let mut wrong = 0;
    let tsv = Model::train(&examples, &settings, |e| wrong += e.wrong).to_tsv();
    assert_eq!(wrong, 1);
    let names: Vec<&str> = tsv.lines().filter_map(|l| l.split('\t').nth(2)).collect();
    assert_eq!(names.len(), tsv.lines().count());
    assert!(names.iter().all(|n| !n.is_empty()), "{tsv}");
    assert!(names.contains(&"START → Noun"), "{tsv}");
}
