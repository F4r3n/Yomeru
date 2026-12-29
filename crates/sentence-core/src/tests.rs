// Fixtures: a malformed one is a bug in the test, so failing loudly is right.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::sync::OnceLock;

use grammar_core::GrammarDict;
use jmdict_core::test_utils::{build_binary, word};
use jmdict_types::PartOfSpeech as P;

use crate::{Analyzer, MatchKind, PointId};

pub(crate) fn dict() -> &'static GrammarDict {
    static GRAMMAR: OnceLock<GrammarDict> = OnceLock::new();
    GRAMMAR.get_or_init(|| {
        jmdict_core::init(&build_binary(&[
            word(1, "本", "ほん", vec![P::Noun], "book"),
            word(2, "食べる", "たべる", vec![P::VerbIchidan], "to eat"),
            word(3, "", "を", vec![P::Particle], "object marker"),
            word(4, "", "しか", vec![P::Particle], "only"),
            word(5, "", "ない", vec![P::AuxiliaryAdjective], "not"),
            word(6, "", "いい", vec![P::Adjective], "good"),
            word(7, "彼ら", "かれら", vec![P::Pronoun], "they"),
            word(8, "", "は", vec![P::Particle], "topic marker"),
            word(9, "高い", "たかい", vec![P::Adjective], "high"),
            word(10, "高さ", "たかさ", vec![P::Noun], "height"),
            word(11, "静か", "しずか", vec![P::AdjectiveNa], "quiet"),
            word(12, "", "に", vec![P::Particle], "in, to"),
            word(13, "", "ける", vec![P::VerbIchidan], "to kick"),
            word(14, "行く", "いく", vec![P::VerbGodanKuS], "to go"),
            word(15, "学校", "がっこう", vec![P::Noun], "school"),
            word(16, "散歩", "さんぽ", vec![P::Noun, P::VerbSuru], "walk"),
            word(17, "走る", "はしる", vec![P::VerbGodanRu], "to run"),
            word(18, "", "な", vec![P::Particle], "don't"),
            word(19, "", "きれい", vec![P::AdjectiveNa], "pretty"),
            word(20, "彼女", "かのじょ", vec![P::Pronoun], "she"),
            word(21, "分", "ふん", vec![P::Counter], "minute"),
            word(22, "異なる", "ことなる", vec![P::VerbGodanRu], "to differ"),
            word(23, "異", "い", vec![P::Noun], "difference"),
            word(24, "成る", "なる", vec![P::VerbGodanRu], "to become"),
            word(25, "得る", "える", vec![P::VerbIchidan], "to get"),
            // Kana only: a kana stem counts for a verb written in kana.
            word(26, "", "ある", vec![P::VerbGodanRuIrr], "to be"),
            word(27, "東京", "とうきょう", vec![P::Noun], "Tokyo"),
            word(28, "決める", "きめる", vec![P::VerbIchidan], "to decide"),
            word(29, "様", "よう", vec![P::Noun], "way"),
            word(30, "", "の", vec![P::Particle], "of"),
            word(31, "為る", "する", vec![P::VerbSuru], "to do"),
            word(32, "以上", "いじょう", vec![P::Noun], "or more"),
            word(33, "", "が", vec![P::Particle], "subject marker; but"),
            word(34, "", "と", vec![P::Particle], "quote"),
            word(35, "", "とする", vec![P::Expression, P::VerbSuru], "to assume"),
            word(36, "中心", "ちゅうしん", vec![P::Noun], "centre"),
            word(37, "中", "じゅう", vec![P::Suffix], "throughout"),
            word(38, "雨", "あめ", vec![P::Noun], "rain"),
            word(39, "降る", "ふる", vec![P::VerbGodanRu], "to fall"),
            word(40, "雨が降る", "あめがふる", vec![P::Expression, P::VerbGodanRu], "to rain"),
            word(41, "新型", "しんがた", vec![P::Noun], "new model"),
            word(42, "新", "しん", vec![P::Noun], "new"),
            word(43, "各国", "かっこく", vec![P::Noun], "each country"),
            word(44, "国", "くに", vec![P::Noun], "country"),
            word(45, "働く", "はたらく", vec![P::VerbGodanKu], "to work"),
            word(46, "働かせる", "はたらかせる", vec![P::VerbIchidan], "to make work"),
            word(47, "家", "いえ", vec![P::Noun], "house"),
            word(48, "出る", "でる", vec![P::VerbIchidan], "to leave"),
            word(49, "家を出る", "いえをでる", vec![P::Expression, P::VerbIchidan], "to leave home"),
            word(50, "泣く", "なく", vec![P::VerbGodanKu], "to cry"),
            word(51, "出す", "だす", vec![P::VerbGodanSu], "to take out"),
            word(52, "言う", "いう", vec![P::VerbGodanU], "to say"),
            word(53, "結果", "けっか", vec![P::Noun], "result"),
            word(54, "選ぶ", "えらぶ", vec![P::VerbGodanBu], "to choose"),
            word(55, "温かい", "あたたかい", vec![P::Adjective], "warm"),
            word(56, "温い", "ぬくい", vec![P::Adjective], "warm"),
            word(58, "温", "おん", vec![P::Noun], "warmth"),
            word(59, "", "よ", vec![P::Particle], "emphasis"),
            word(60, "", "あり", vec![P::Noun], "there is"),
            word(61, "何", "なに", vec![P::Pronoun], "what"),
            word(62, "人", "にん", vec![P::Counter], "people"),
            word(63, "", "か", vec![P::Particle], "question"),
            word(64, "見る", "みる", vec![P::VerbIchidan], "to see"),
            word(65, "回る", "まわる", vec![P::VerbGodanRu], "to go around"),
            word(66, "", "もう", vec![P::Adverb], "already"),
            word(67, "", "も", vec![P::Particle], "also"),
            word(57, "貝", "かい", vec![P::Noun], "shellfish"),
            word(68, "与える", "あたえる", vec![P::VerbIchidan], "to give"),
            word(69, "呉れる", "くれる", vec![P::VerbIchidan], "to give me"),
            word(70, "来る", "くる", vec![P::VerbKuru], "to come"),
            word(71, "時", "とき", vec![P::Noun], "time; when"),
            word(72, "泳ぐ", "およぐ", vec![P::VerbGodanGu], "to swim"),
            word(73, "食べかける", "たべかける", vec![P::VerbIchidan], "to start eating"),
            word(74, "出かける", "でかける", vec![P::VerbIchidan], "to go out"),
            // Compound verbs: 通り|抜ける, 通り|過ぎる and 走り|抜く.
            word(75, "通る", "とおる", vec![P::VerbGodanRu], "to pass"),
            word(76, "通り", "とおり", vec![P::Noun], "street; way"),
            word(77, "抜く", "ぬく", vec![P::VerbGodanKu], "to pull out"),
            word(78, "抜ける", "ぬける", vec![P::VerbIchidan], "to come out"),
            word(79, "通り抜ける", "とおりぬける", vec![P::VerbIchidan], "to pass through"),
            word(80, "走り抜く", "はしりぬく", vec![P::VerbGodanKu], "to run through"),
            word(81, "過ぎる", "すぎる", vec![P::VerbIchidan], "to pass"),
            word(82, "通り過ぎる", "とおりすぎる", vec![P::VerbIchidan], "to pass by"),
            word(83, "時々", "ときどき", vec![P::Adverb], "sometimes"),
            word(89, "時", "どき", vec![P::Suffix], "time of"),
            word(84, "物", "もの", vec![P::Noun], "thing"),
            word(85, "交換", "こうかん", vec![P::Noun, P::VerbSuru], "exchange; swap"),
            word(86, "思う", "おもう", vec![P::VerbGodanU], "to think"),
            word(87, "必要", "ひつよう", vec![P::AdjectiveNa, P::Noun], "necessary; need"),
            word(90, "忘れる", "わすれる", vec![P::VerbIchidan], "to forget"),
            word(91, "", "しまう", vec![P::VerbGodanU], "to put away"),
            word(88, "必要とする", "ひつようとする", vec![P::Expression, P::VerbSuru], "to require"),
            word(92, "", "でかい", vec![P::Adjective], "huge"),
            word(93, "３０分", "さんじゅっぷん", vec![P::Noun], "thirty minutes"),
            word(94, "冷ます", "さます", vec![P::VerbGodanSu], "to cool"),
            word(95, "誰", "だれ", vec![P::Pronoun], "who"),
            word(96, "", "いつでも", vec![P::Adverb], "any time"),
            word(97, "", "でも", vec![P::Particle], "even"),
            word(98, "", "そう", vec![P::Adverb], "so"),
            word(99, "", "から", vec![P::Particle], "from"),
            word(100, "絶対", "ぜったい", vec![P::Adverb, P::AdjectiveNa], "absolutely"),
            word(101, "", "よく", vec![P::Adverb], "often, well"),
            word(102, "仕方がない", "しかたがない", vec![P::Expression, P::Adjective], "it can't be helped"),
            word(103, "仕方", "しかた", vec![P::Noun], "way"),
            word(104, "", "って", vec![P::Particle], "quote"),
            word(105, "", "ほど", vec![P::Particle], "extent"),
            word(106, "", "それ", vec![P::Pronoun], "that"),
            word(107, "", "どれ", vec![P::Pronoun], "which"),
            word(108, "", "それほど", vec![P::Adverb], "to that extent"),
            word(109, "", "どれほど", vec![P::Adverb], "how much"),
            word(110, "間に合う", "まにあう", vec![P::VerbGodanU], "to be in time"),
            word(112, "彼ら", "かれら", vec![P::Pronoun], "they"),
            word(113, "友達", "ともだち", vec![P::Noun], "friend"),
            word(111, "", "のに", vec![P::Particle], "although; in order to"),
            word(2_089_020, "", "だ", vec![P::Copula], "be, is"),
        ]))
        .unwrap();
        let toml = format!(
            "next_seq = 64\n{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}",
            point("te-mo-ii", 1, "てもいい", "食べ{てもいい}。", ""),
            point("demo", 53, "でも", "誰{でも}。", ""),
            point("ko-so-a-do", 54, "そう", "{そう}。", ""),
            point("sou-da-appearance", 55, "そうだ", "食べ{そうだ}。", ""),
            point("volitional", 56, "よう", "食べ{よう}。", ""),
            point("you-ni-purpose", 57, "ように", "食べる{ように}。", ""),
            point("you-ni-iu", 58, "ように言う", "食べる{ように言う}。", ""),
            point("tachi", 2, "ら", "彼{ら}。", "forms = [\"達\"]\ninside_glosses = [\"=they\"]"),
            point("shika-nai", 3, "しか〜ない", "本{しか食べない}。", ""),
            // A pattern no text holds: only the word's deinflection finds
            // it.
            point(
                "causative",
                4,
                "使役形",
                "食べ{させる}。",
                "check = { inflection = [\"causative\"] }"
            ),
            // Points read off a word's form.
            point("ku-adverb", 5, "く", "{高く}。", "reads = [\"adverbial\"]"),
            point(
                "sa-noun",
                6,
                "さ",
                "{高さ}。",
                "reads = [\"nominalization\"]"
            ),
            // Points found only after a kind of word.
            point(
                "ni-iku",
                7,
                "に行く",
                "食べ{に行く}。",
                "after = [\"masu-stem\", \"suru-noun\"]"
            ),
            point(
                "na-prohibition",
                8,
                "な",
                "走る{な}。",
                "after = [\"verb-plain\"]\nhomographs = [\"naa\", \"na-adjective\"]"
            ),
            point(
                "na-adjective",
                52,
                "な",
                "静か{な}本。",
                "homographs = [\"naa\", \"na-prohibition\"]\nafter = [\"adjective-stem\"]"
            ),
            point(
                "naa",
                51,
                "なあ",
                "高い{なあ}。",
                "forms = [\"な\"]\nhomographs = [\"na-prohibition\", \"na-adjective\"]"
            ),
            point("number-wa", 9, "は", "三十分{は}。", "after = [\"amount\"]"),
            point("naru", 10, "なる", "大きく{なる}。", ""),
            point(
                "uru",
                11,
                "得る",
                "あり{得る}。",
                "forms = [\"あり得る\"]\nafter = [\"masu-stem\"]"
            ),
            point(
                "no-you-na",
                12,
                "のような",
                "東京{のような}町。",
                "forms = [\"ような\"]\nafter = [\"noun-or-demonstrative\"]"
            ),
            point(
                "no-particle",
                13,
                "の",
                "東京{の}町。",
                "homographs = [\"no-ending\"]\nafter = [\"noun-or-particle\"]"
            ),
            point(
                "no-ending",
                14,
                "の",
                "行く{の}？",
                "forms = [\"なの\"]\nhomographs = [\"no-particle\"]\nafter = [\"predicate\"]\nfinal = true"
            ),
            point("ni-suru", 15, "にする", "コーヒー{にする}。", ""),
            point("ni-shiro", 16, "にしろ", "肉{にしろ}、魚にしろ。", "continues = true"),
            point("ijou", 17, "以上", "三つ{以上}。", ""),
            point("shi", 19, "し", "高い{し}。", "after = [\"predicate\"]"),
            point("nari", 20, "なり", "見る{なり}。", "after = [\"verb-plain\"]"),
            point("garu", 21, "がる", "高{がる}。", "after = [\"adjective-stem\"]"),
            point("ijou-ni", 18, "以上に", "思った{以上に}高い。", "no_suru = true"),
            point("toka", 22, "は〜が", "彼女{は本が}高い。", ""),
            point("nai-to", 23, "ないと", "食べ{ないと}。", "no_suru = true"),
            point(
                "to-shite",
                24,
                "として",
                "本{として}。",
                "after = [\"noun-or-particle\"]"
            ),
            point("to-suru", 25, "とする", "食べる{とする}。", ""),
            point("chuu-juu", 26, "中", "学校{中}。", ""),
            point("gata", 27, "型", "新{型}。", "after = [\"noun-or-particle\"]\nsuffix = true"),
            point("kaku", 28, "各", "{各}国。", "prefix = true"),
            point("wo-particle", 29, "を", "本{を}食べる。", ""),
            point("dasu", 30, "出す", "泣き{出す}。", "after = [\"masu-stem\"]"),
            point("to-conditional", 31, "と", "雨が降る{と}寒い。", "after = [\"predicate\"]\nno_quote = true\nhomographs = [\"to-quote\"]"),
            point("kekka", 32, "結果", "雨の{結果}、出た。", "no_particle = true"),
            point("koso", 33, "だ", "本{だ}。", ""),
            point("kai-dai", 34, "かい", "本{かい}。", ""),
            point("ari", 35, "あり", "本{あり}。", ""),
            point("nan-counter-ka", 36, "何〜か", "{何人か}来た。", ""),
            point("mou", 38, "もう", "{もう}食べた。", ""),
            point("mo-particle", 39, "も", "本{も}食べた。", ""),
            point("mawaru", 37, "回る", "見て{回る}。", "after = [\"masu-stem\", \"te-form\"]"),
            point("toki", 40, "時", "本の{時}。", "forms = [\"とき\"]"),
            point(
                "kakeru",
                41,
                "かける",
                "食べ{かける}。",
                "after = [\"masu-stem\"]\ninside_glosses = [\"start *ing\", \"about to\"]"
            ),
            point("te-mo-sashitsukaenai", 42, "ても差し支えない", "食べ{ても差し支えない}。", ""),
            point("toori", 43, "通り", "言った{通り}だ。", ""),
            point("nuku", 44, "抜く", "走り{抜いた}。", "after = [\"masu-stem\"]"),
            point("to-quote", 45, "と", "いい{と}思う。", "quote = true\nhomographs = [\"to-conditional\"]"),
            point(
                "hitsuyou-ga-aru",
                46,
                "必要がある",
                "行く{必要がある}。",
                "forms = [\"が必要\"]"
            ),
            point("te-form-sequence", 47, "て", "食べ{て}走る。", "reads = [\"te-form\"]"),
            point("no-nominalizer", 48, "のは", "食べる{のは}いい。", ""),
            point("desu", 50, "です", "本{です}。", "forms = [\"でない\", \"だった\"]"),
            point("hodo-extent", 59, "ほど", "食べる{ほど}高い。", "after = [\"predicate\"]"),
            point("hodo-nai", 60, "ほど〜ない", "本{ほど高くない}。", ""),
            point("ni-awasete", 61, "に合わせて", "本{に合わせて}食べる。", "forms = [\"に合った\"]"),
            point("noni", 62, "のに", "食べた{のに}高い。", "homographs = [\"noni-purpose\"]"),
            point("noni-purpose", 63, "のに", "食べる{のに}いい。", "homographs = [\"noni\"]"),
            point("ta-form", 49, "た", "食べ{た}。", "check = { inflection = [\"past\"] }"),
        );
        GrammarDict::from_bytes(&grammar_core::compile(&toml).unwrap().bytes).unwrap()
    })
}

/// The reading of a test pattern with kanji, which compile requires.
fn reading_of(pattern: &str) -> &'static str {
    match pattern {
        "に合わせて" => "にあわせて",
        "ても差し支えない" => "てもさしつかえない",
        "に行く" => "にいく",
        "中" => "じゅう・ちゅう",
        "以上" => "いじょう",
        "以上に" => "いじょうに",
        "何〜か" => "なん〜か",
        "使役形" => "しえきけい",
        "出す" => "だす",
        "各" => "かく",
        "回る" => "まわる",
        "型" => "がた",
        "得る" => "うる",
        "時" => "とき",
        "結果" => "けっか",
        "ように言う" => "ようにいう",
        "通り" => "とおり",
        "抜く" => "ぬく",
        "必要がある" => "ひつようがある",
        _ => "",
    }
}

fn point(id: &str, seq: u32, pattern: &str, example: &str, extra: &str) -> String {
    let reading = match reading_of(pattern) {
        "" => String::new(),
        r => format!("reading = \"{r}\"\n"),
    };
    format!(
        r#"
[[point]]
id = "{id}"
seq = {seq}
pattern = "{pattern}"
{reading}jlpt = "N4"
rank = 1
meaning = "meaning of {id}"
formation = ["Verb + {pattern}"]
explanation = "What {id} does."
examples = [{{ source = "yomeru", id = "y1", ja = "{example}", en = "An example." }}]
{extra}
"#
    )
}

/// `(text, ids, kind)` of each grammar match in `sentence`.
fn grammar(sentence: &str) -> Vec<(String, Vec<String>, MatchKind)> {
    let analyzer = Analyzer::new(dict());
    analyzer
        .analyze(sentence)
        .grammar
        .into_iter()
        .map(|m| {
            let text: String = sentence.chars().skip(m.start).take(m.len).collect();
            (
                text,
                m.entries.into_iter().map(|e| e.id.to_string()).collect(),
                m.kind,
            )
        })
        .collect()
}

#[test]
fn a_pattern_starts_in_a_conjugated_ending() {
    let found = grammar("本を食べてもいい。");
    assert!(
        found
            .iter()
            .any(|(t, ids, k)| t == "てもいい" && ids == &["te-mo-ii"] && *k == MatchKind::Text),
        "{found:?}"
    );
}

#[test]
fn a_pattern_doesnt_start_inside_a_word() {
    // 達 is the last char of the word 友達, not the suffix.
    let found = grammar("友達は本を食べない。");
    assert!(
        !found
            .iter()
            .any(|(_, ids, _)| ids.contains(&"tachi".to_owned())),
        "{found:?}"
    );
}

#[test]
fn slot_pieces_are_found_on_word_edges_with_words_between() {
    let analyzer = Analyzer::new(dict());
    let b = analyzer.analyze("本しか食べない。");
    let m = b
        .grammar
        .iter()
        .find(|m| m.kind == MatchKind::Slots)
        .expect("しか〜ない");
    assert_eq!(m.entries[0].id, PointId::ShikaNai);
    // しか at 1, ない (the ending of 食べない) at 5.
    assert_eq!(m.pieces, [(1, 2), (5, 2)]);
    assert_eq!((m.start, m.len), (1, 6));
    // A slot holds at least one word.
    assert!(
        !grammar("本しかない。")
            .iter()
            .any(|(_, ids, _)| ids.contains(&"shika-nai".to_owned()))
    );
}

#[test]
fn a_conjugation_point_comes_from_the_word() {
    let found = grammar("本を食べさせた。");
    assert!(
        found.iter().any(|(t, ids, k)| t == "させた"
            && ids == &["causative"]
            && *k == MatchKind::Conjugation),
        "{found:?}"
    );
}

#[test]
fn a_point_is_read_off_a_words_form() {
    // 高く: the lattice's own deinflection; 高さ: an entry of its own, read
    // by its head; 静かに: a な adjective and に.
    for (sentence, text, id) in [
        ("高く飛ぶ", "高く", "ku-adverb"),
        ("高さ", "高さ", "sa-noun"),
        ("静かに話す", "静かに", "ku-adverb"),
    ] {
        let found = grammar(sentence);
        assert!(
            found.contains(&(text.to_owned(), vec![id.to_owned()], MatchKind::Conjugation)),
            "{sentence}: {found:?}"
        );
    }
    // Not before の, から, a comma or the end: there く isn't "-ly".
    for sentence in ["高くの", "高く、", "高く"] {
        let found = grammar(sentence);
        assert!(
            !found
                .iter()
                .any(|(_, ids, _)| ids.contains(&"ku-adverb".to_owned())),
            "{sentence}: {found:?}"
        );
    }
}

#[test]
fn a_na_adjectives_ni_before_naru_isnt_the_adverb() {
    // 静かになる is "become quiet": its に is なる's.
    let found = grammar("静かになる");
    assert!(
        found
            .iter()
            .all(|(_, ids, _)| !ids.contains(&"ku-adverb".to_owned())),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|(t, ids, _)| t == "なる" && ids.contains(&"naru".to_owned())),
        "{found:?}"
    );
}

#[test]
fn a_read_point_isnt_found_by_its_pattern() {
    // く as an ending is in けた (the past of a would-be 蹴く), and ける
    // is no adjective: nothing reads as the く adverb.
    let found = grammar("けた");
    assert!(
        found
            .iter()
            .all(|(_, ids, _)| !ids.contains(&"ku-adverb".to_owned())),
        "{found:?}"
    );
}

#[test]
fn a_point_is_found_only_after_what_it_names() {
    let has = |sentence: &str, id: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&id.to_owned()))
    };
    // A ます-stem or a する noun, not a place.
    assert!(has("食べに行く", "ni-iku"));
    assert!(has("散歩に行く", "ni-iku"));
    assert!(!has("学校に行く", "ni-iku"));
    // A verb in its dictionary form, not a な adjective.
    assert!(has("走るな", "na-prohibition"));
    assert!(!has("きれいな本", "na-prohibition"));
    // An amount: digits, or a counter after a numeral; not a pronoun.
    assert!(has("３０分は", "number-wa"));
    assert!(has("三十分は", "number-wa"));
    assert!(!has("彼女は", "number-wa"));
}

#[test]
fn a_noun_with_suru_shows_its_past_and_negative() {
    let ta = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(t, ids, _)| t == "した" && ids.contains(&"ta-form".to_owned()))
    };
    assert!(ta("散歩した"));
    assert!(ta("交換した"));
    assert!(!ta("散歩する"));
}

#[test]
fn a_bare_nari_is_narus_stem() {
    let has = |sentence: &str, t: &str| {
        grammar(sentence)
            .iter()
            .any(|(s, ids, _)| s == t && ids.contains(&"naru".to_owned()))
    };
    assert!(has("学校になり、", "になり"));
    assert!(has("高くなり、", "くなり"));
    assert!(!has("学校なり、", "校なり"));
}

#[test]
fn shikata_ga_nai_is_one_word() {
    for (s, len) in [
        ("仕方がない。", 5),
        ("仕方がなかった。", 7),
        ("仕方がありません。", 8),
    ] {
        let b = Analyzer::new(dict()).analyze(s);
        let words: Vec<_> = b.words.iter().map(|w| (w.len, w.base.as_str())).collect();
        assert_eq!(words, [(len, "仕方がない")], "{s}");
        assert!(b.phrases.is_empty(), "{s}");
    }
    // A way of doing something, there is none of.
    let b = Analyzer::new(dict()).analyze("本の仕方がない。");
    assert!(b.words.iter().any(|w| w.base == "仕方"));
    assert!(b.phrases.is_empty());
    let b = Analyzer::new(dict()).analyze("仕方が高い。");
    assert!(b.words.len() > 1);
}

#[test]
fn a_no_after_a_clause_makes_a_noun() {
    let points = |s: &str| -> Vec<String> {
        grammar(s)
            .into_iter()
            .filter(|(t, _, _)| t == "の")
            .flat_map(|(_, ids, _)| ids)
            .collect()
    };
    assert_eq!(points("食べるのと学校"), ["no-nominalizer"]);
    // An adverb before a noun, which `after` doesn't take for one.
    assert_eq!(points("絶対の学校"), ["no-particle"]);
}

#[test]
fn a_question_words_demo_is_any() {
    let demo = |s: &str| {
        grammar(s)
            .iter()
            .any(|(t, ids, _)| t == "でも" && ids.contains(&"demo".to_owned()))
    };
    for s in [
        "誰でも食べる。",
        "いつでも食べる。",
        "誰とでも食べる。",
        "何でも食べる。",
    ] {
        assert!(demo(s), "{s}");
    }
    for s in ["何でもない。", "何でもありません。", "誰でもない。"] {
        assert!(!demo(s), "{s}");
    }
}

#[test]
fn a_bare_sou_or_you_is_read_by_what_it_follows() {
    let has = |s: &str, t: &str, id: &str| {
        grammar(s)
            .iter()
            .any(|(x, ids, _)| x == t && ids.contains(&id.to_owned()))
    };
    assert!(has("泣きそう。", "そう", "sou-da-appearance"));
    assert!(has("高そう。", "そう", "sou-da-appearance"));
    for s in ["絶対そう。", "家からそう。", "そう。"] {
        assert!(has(s, "そう", "ko-so-a-do"), "{s}");
    }
    // With its copula: "so", not hearsay, which follows a clause.
    for s in ["絶対そうだ。", "家からそうだ。", "そうだ。"] {
        assert!(has(s, "そう", "ko-so-a-do"), "{s}");
    }
    assert!(has("高そうだ。", "そうだ", "sou-da-appearance"));
    assert!(has("来るよう言った。", "よう", "you-ni-iu"));
    assert!(has("泳ぐよう走った。", "よう", "you-ni-purpose"));
    assert!(!has("食べよう。", "よう", "you-ni-purpose"));
    // 食べたように: "as", のように's, not "so that".
    assert!(has("食べたように走った。", "ように", "no-you-na"));
    assert!(has("食べるように走った。", "ように", "you-ni-purpose"));
}

#[test]
fn a_short_na_marvels_or_forbids_by_what_it_follows() {
    let points = |sentence: &str| -> Vec<String> {
        grammar(sentence)
            .into_iter()
            .flat_map(|(_, ids, _)| ids)
            .filter(|id| ["naa", "na-prohibition", "na-adjective"].contains(&id.as_str()))
            .collect()
    };
    for s in [
        "高いな",
        "食べたな。",
        "食べたいな",
        "高いなと思う",
        "散歩したな",
    ] {
        assert_eq!(points(s), ["naa"], "{s}");
    }
    // 冷ます ends like the polite ます.
    for s in ["走るな", "冷ますな"] {
        assert_eq!(points(s), ["na-prohibition"], "{s}");
    }
    // よく goes with the verb, unless another verb comes between.
    for s in ["よく食べるな", "よく本を食べるな。"] {
        assert_eq!(points(s), ["naa"], "{s}");
    }
    for s in ["よく食べる人と走るな", "よく、走るな"] {
        assert_eq!(points(s), ["na-prohibition"], "{s}");
    }
    // A な adjective's な before its noun, and な joined to more.
    // Or before a comma, or after a word listed as a noun.
    for s in [
        "きれいな本",
        "静かな学校に行く",
        "きれいな、高い本",
        "学校な本",
    ] {
        assert_eq!(points(s), ["na-adjective"], "{s}");
    }
    assert!(points("きれいなので").is_empty());
}

#[test]
fn listing_shi_nari_and_garu_attach_where_they_name() {
    let has = |sentence: &str, id: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&id.to_owned()))
    };
    // し after a predicate, not する's stem after a noun.
    assert!(has("高いし", "shi"));
    assert!(!has("散歩し", "shi"));
    // なり "as soon as" after a dictionary form, not なる's stem after に.
    assert!(has("走るなり", "nari"));
    assert!(!has("本になり", "nari"));
    // がる after an adjective's stem, not after a noun's が.
    assert!(has("高がる", "garu"));
    assert!(!has("本がある", "garu"));
    // The adverb form before なる is "become": 高くなる.
    assert!(!has("高くなる", "ku-adverb"));
    // いく is 行く, not いい's adverb (よく).
    assert!(!has("学校にいく", "ku-adverb"));
    // A て joins the next verb, but leans on いい: 食べていい.
    assert!(has("食べて走る", "te-form-sequence"));
    assert!(!has("食べていい", "te-form-sequence"));
}

#[test]
fn a_slot_doesnt_cross_a_clause_its_examples_dont() {
    let has = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&"shika-nai".to_owned()))
    };
    assert!(has("本しか食べない"));
    // しか〜ない's example has no 、 inside: not across one, nor a bracket.
    assert!(!has("本しか、食べない"));
    assert!(!has("本しか（食べ）ない"));
}

#[test]
fn a_verb_of_one_piece_isnt_split_for_grammar() {
    // 異なる isn't 異 + なる.
    let found = grammar("異なる");
    assert!(
        found
            .iter()
            .all(|(_, ids, _)| !ids.contains(&"naru".to_owned())),
        "{found:?}"
    );
}

#[test]
fn after_reads_the_stem_a_form_holds() {
    let has = |sentence: &str, id: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&id.to_owned()))
    };
    // あり得る holds its stem; 得た after を has none.
    assert!(has("あり得る", "uru"));
    assert!(!has("本を得た", "uru"));
    // ような after a noun's の, not after a verb (よう is a noun too).
    assert!(has("東京のような", "no-you-na"));
    assert!(!has("決めるような", "no-you-na"));
    // の linking nouns, not the の that explains or asks after a verb.
    assert!(has("東京の本", "no-particle"));
    assert!(!has("得たの", "no-particle"));
}

#[test]
fn a_sentence_ending_point_is_found_only_at_the_end() {
    let has = |sentence: &str, id: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&id.to_owned()))
    };
    // After a verb, conjugated or not, or a noun's な, and at the end.
    assert!(has("本を食べたの？", "no-ending"));
    assert!(has("走るの。", "no-ending"));
    assert!(has("本なの", "no-ending"));
    assert!(has("走るのよ", "no-ending"));
    // Not after a noun, nor before more of the sentence.
    assert!(!has("東京の", "no-ending"));
    assert!(!has("走るのは", "no-ending"));
    // にしろ that goes on is "even if"; at the end, にする's command.
    assert!(has("本にしろ、", "ni-shiro"));
    assert!(!has("本にしろ。", "ni-shiro"));
    assert!(has("本にしろ。", "ni-suru"));
    // The end is also a closing particle or a line break.
    assert!(!has("本にしろよ", "ni-shiro"));
    assert!(!has("本にしろ\n", "ni-shiro"));
    // 以上に is "more than", but before する its に is にする's.
    assert!(has("本以上に高い", "ijou-ni"));
    assert!(!has("本以上にしろ", "ijou-ni"));
    assert!(has("本以上にしろ", "ijou"));
}

#[test]
fn a_quoting_to_before_suru_isnt_a_point_of_its_own() {
    let has = |sentence: &str, id: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&id.to_owned()))
    };
    // ないと is "must", but before する (or read in として) it quotes.
    assert!(has("本を食べないと。", "nai-to"));
    assert!(!has("本を食べないとする。", "nai-to"));
    assert!(!has("本を食べないとして", "nai-to"));
    // として "as" follows a noun; after a verb it is とする's.
    assert!(has("本として", "to-shite"));
    assert!(!has("本を食べないとして", "to-shite"));
    assert!(has("本を食べないとして", "to-suru"));
}

#[test]
fn a_ga_after_a_predicate_isnt_wa_gas() {
    let has = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&"toka".to_owned()))
    };
    assert!(has("彼女は本が高い。"));
    // That が joins two clauses: "she eats it, but…".
    assert!(!has("彼女は本を食べるが、高い。"));
    assert!(!has("彼女は高いが、"));
}

#[test]
fn a_one_kanji_point_isnt_a_longer_words_first_kanji() {
    let has = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&"chuu-juu".to_owned()))
    };
    assert!(has("学校中"));
    // 中 opens the word 中心.
    assert!(!has("東京の中心"));
}

#[test]
fn a_phrase_jmdict_lists_whole_shows_as_its_words() {
    let s = "雨が降った";
    let b = Analyzer::new(dict()).analyze(s);
    let cut = |start: usize, len: usize| -> String { s.chars().skip(start).take(len).collect() };
    let words: Vec<String> = b.words.iter().map(|w| cut(w.start, w.len)).collect();
    assert_eq!(words, ["雨", "が", "降った"]);
    let phrases: Vec<(String, String)> = b
        .phrases
        .iter()
        .map(|w| (cut(w.start, w.len), w.base.clone()))
        .collect();
    assert_eq!(phrases, [("雨が降った".to_owned(), "雨が降る".to_owned())]);
}

#[test]
fn a_phrase_read_as_its_words_is_still_found() {
    // 雨|が|降った as the split itself may read it: the phrase lies over it.
    let over = |s: &str| -> Vec<(usize, usize, String)> {
        let b = Analyzer::new(dict()).analyze(s);
        let chars: Vec<char> = s.chars().collect();
        jmdict_core::segment::phrases_over(&chars, &b.words)
            .into_iter()
            .map(|w| (w.start, w.len, w.base))
            .collect()
    };
    assert_eq!(over("雨が降った。"), [(0, 5, "雨が降る".to_owned())]);
    assert!(over("本が高い。").is_empty());
    // Found once, whichever way it was read.
    let b = Analyzer::new(dict()).analyze("雨が降った。");
    assert_eq!(b.phrases.len(), 1);
}

#[test]
fn an_affix_point_is_found_inside_the_word_it_ends_or_opens() {
    let has = |sentence: &str, id: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&id.to_owned()))
    };
    // 新型 is one word; 型 ends it, after the noun 新.
    assert!(has("新型", "gata"));
    // 各国 is one word; 各 opens it, before the word 国.
    assert!(has("各国", "kaku"));
}

#[test]
fn a_causative_listed_as_a_verb_is_still_causative() {
    let found = grammar("働かせた");
    assert!(
        found
            .iter()
            .any(|(t, ids, _)| t == "せた" && ids.contains(&"causative".to_owned())),
        "{found:?}"
    );
}

#[test]
fn a_phrases_particle_is_a_point() {
    // 家を出る is one JMdict entry; its を is still the particle.
    assert!(
        grammar("家を出た")
            .iter()
            .any(|(t, ids, _)| t == "を" && ids.contains(&"wo-particle".to_owned()))
    );
}

#[test]
fn a_stem_point_isnt_its_verb_on_its_own() {
    let has = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&"dasu".to_owned()))
    };
    assert!(has("泣き出す"));
    // 出す after a noun and its を is the verb, not 泣き|出す's.
    assert!(!has("本を出す"));
    assert!(!has("本を出した"));
}

#[test]
fn a_quoting_to_isnt_the_conditional() {
    let has = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&"to-conditional".to_owned()))
    };
    assert!(has("いいと出た"));
    assert!(!has("いいと言う"));
}

#[test]
fn a_clause_point_before_a_particle_is_its_noun() {
    let has = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&"kekka".to_owned()))
    };
    assert!(has("本の結果、出た"));
    assert!(!has("本の結果が出た"));
}

fn ids(sentence: &str) -> Vec<String> {
    grammar(sentence)
        .into_iter()
        .flat_map(|(_, ids, _)| ids)
        .collect()
}

#[test]
fn a_verbs_past_ending_isnt_the_copula() {
    assert!(ids("本だ").contains(&"koso".to_owned()));
    assert!(!ids("本を選んだ").contains(&"koso".to_owned()));
    assert!(!ids("本を泳いだ").contains(&"koso".to_owned()));
}

#[test]
fn deru_not_going_out_isnt_the_copula() {
    let desu = |s: &str| ids(s).contains(&"desu".to_owned());
    assert!(desu("本です"));
    assert!(!desu("学校にでない"));
}

#[test]
fn a_dropped_particle_leaves_the_nominalizer() {
    let nominalizes = |s: &str| ids(s).contains(&"no-nominalizer".to_owned());
    assert!(nominalizes("食べるの忘れた"));
    // An adjective's too: "the red one", as in 赤いのを.
    assert!(nominalizes("高いの食べる"));
    // で opens the word, not a ではない.
    assert!(nominalizes("でかいの食べる"));
    assert!(nominalizes("食べるのでる"));
    assert!(!nominalizes("本の時"));
    assert!(!nominalizes("食べるの"));
}

#[test]
fn shimatta_alone_is_no_past() {
    let past = |s: &str| ids(s).contains(&"ta-form".to_owned());
    assert!(!past("しまった、本を忘れる"));
    assert!(past("本をしまった"));
}

#[test]
fn an_adjectives_kana_are_no_point() {
    assert!(ids("本かい").contains(&"kai-dai".to_owned()));
    assert!(!ids("温かい").contains(&"kai-dai".to_owned()));
}

#[test]
fn particles_dont_read_as_a_conjugated_point() {
    // な|よ isn't なる's imperative.
    assert!(!ids("走るなよ").contains(&"naru".to_owned()));
}

#[test]
fn a_verbs_stem_before_its_masu_is_no_point() {
    assert!(ids("本あり").contains(&"ari".to_owned()));
    assert!(!ids("本があります").contains(&"ari".to_owned()));
}

#[test]
fn a_slot_is_no_longer_than_its_examples_show() {
    assert!(ids("何人か来た").contains(&"nan-counter-ka".to_owned()));
    assert!(!ids("何が本を彼女に出したか").contains(&"nan-counter-ka".to_owned()));
}

/// No dictionary for the plain search: no word longer than a char,
/// nothing a verb.
pub(crate) struct NoWords;
impl grammar_core::Vocabulary for NoWords {
    fn is_verb(&self, _: &str) -> bool {
        false
    }
    fn word_len_at(&self, _: &str, _: usize) -> usize {
        1
    }
}

fn check(id: &str, answer: &str) -> grammar_core::Verdict {
    let id = PointId::parse(id).unwrap_or_else(|| panic!("no point {id}"));
    Analyzer::new(dict()).check_answer(id, answer, &NoWords)
}

#[test]
fn the_answer_check_takes_a_one_char_point_only_where_the_breakdown_finds_it() {
    use grammar_core::Verdict;
    // The plain search takes any は for "at least"; the breakdown wants an
    // amount before it.
    assert_eq!(
        dict().check_answer(PointId::NumberWa, "彼女は本を食べる", &NoWords),
        Verdict::Accepted
    );
    assert_ne!(check("number-wa", "彼女は本を食べる"), Verdict::Accepted);
    assert_eq!(check("wo-particle", "本を食べる"), Verdict::Accepted);
}

#[test]
fn the_answer_check_names_the_points_the_breakdown_finds() {
    use grammar_core::Verdict;
    assert_eq!(check("te-mo-ii", "本を食べてもいい"), Verdict::Accepted);
    match check("koso", "本を食べてもいい") {
        Verdict::Other { found } => {
            assert!(found.iter().any(|r| r.id == PointId::TeMoIi), "{found:?}")
        }
        v => panic!("{v:?}"),
    }
    assert_eq!(check("koso", "本を"), Verdict::NotFound);
}

#[test]
fn a_te_form_head_is_te_form() {
    // 見て回る: 回る after a て-form, not alone.
    let has = |s: &str| ids(s).contains(&"mawaru".to_owned());
    assert!(has("本を見て回った"));
    assert!(!has("本が回った"));
}

#[test]
fn the_answer_check_takes_a_key_inside_a_longer_point_only_on_word_edges() {
    use grammar_core::Verdict;
    // も is no word of もう: the check doesn't take it for the particle.
    assert_ne!(check("mo-particle", "もう食べた"), Verdict::Accepted);
    assert_eq!(check("mo-particle", "本も食べた"), Verdict::Accepted);
}

#[test]
fn the_answer_check_takes_a_plain_match_only_on_the_breakdowns_edges() {
    use grammar_core::Verdict;
    // The plain search finds として "as" in としている, where it ends
    // inside a word (とする).
    assert_eq!(
        dict().check_answer(PointId::ToShite, "彼女は本としている", &NoWords),
        Verdict::Accepted
    );
    assert_eq!(check("to-shite", "本として食べる"), Verdict::Accepted);
    assert_ne!(check("to-shite", "彼女は本としている"), Verdict::Accepted);
    // A pattern written plain holds in a polite answer.
    assert_eq!(
        check("te-mo-sashitsukaenai", "本を食べても差し支えありません"),
        Verdict::Accepted
    );
}

#[test]
fn te_kureru_is_kureru_not_kurus_potential() {
    use deinflect::Reason;
    // 来る's potential is これる: てくれた is て + くれる.
    let b = Analyzer::new(dict()).analyze("本を与えてくれた");
    assert!(
        b.words
            .iter()
            .all(|w| !w.reasons.contains(Reason::Potential)),
        "{:?}",
        b.words
            .iter()
            .map(|w| (&w.base, w.reasons))
            .collect::<Vec<_>>()
    );
}

#[test]
fn one_kanji_after_a_number_is_its_counter() {
    // ８時 is "eight o'clock": no toki "when" on its 時.
    assert!(!ids("８時に食べる").contains(&"toki".to_owned()));
    assert!(ids("本の時に食べる").contains(&"toki".to_owned()));
}

#[test]
fn a_number_word_reads_as_an_amount_and_joins_a_te() {
    // ３０分 is a word (its counter alone is one in ４０分).
    for amount in ["３０分", "４０分"] {
        assert!(ids(&format!("{amount}は")).contains(&"number-wa".to_owned()));
        assert!(ids(&format!("食べて{amount}走る")).contains(&"te-form-sequence".to_owned()));
    }
}

#[test]
fn a_point_inside_a_word_only_where_its_gloss_says_it() {
    use grammar_core::Verdict;
    // 食べかける "to start eating" is かける "half-done"; 出かける isn't.
    assert!(ids("本を食べかけた").contains(&"kakeru".to_owned()));
    assert!(!ids("本に出かけた").contains(&"kakeru".to_owned()));
    // The answer check too: the plain search takes かける in 出かけた.
    assert_eq!(
        dict().check_answer(PointId::Kakeru, "本に出かけた", &NoWords),
        Verdict::Accepted
    );
    assert_eq!(check("kakeru", "本を食べかけた"), Verdict::Accepted);
    assert_ne!(check("kakeru", "本に出かけた"), Verdict::Accepted);
    assert!(crate::gloss_has("to start eating", "start *ing"));
    assert!(!crate::gloss_has("to start; to set out", "start *ing"));
    assert!(crate::gloss_has("us", "=us"));
    assert!(!crate::gloss_has("focus", "=us"));
}

#[test]
fn a_compound_verbs_halves_are_its_own() {
    let ids = |sentence: &str| -> Vec<String> {
        grammar(sentence)
            .into_iter()
            .flat_map(|(_, ids, _)| ids)
            .collect()
    };
    // 走り抜く ends in 抜く: the point is there.
    assert!(ids("走り抜いた").contains(&"nuku".to_owned()));
    // 通り抜ける's 抜けた is its own ending, not 抜く's potential, and
    // its 通り is 通る's stem, not "as".
    let through = ids("通り抜けた");
    assert!(!through.contains(&"nuku".to_owned()), "{through:?}");
    assert!(!through.contains(&"toori".to_owned()), "{through:?}");
    assert!(!ids("通り過ぎた").contains(&"toori".to_owned()));
    // After a verb, 通り is the point.
    assert!(ids("言った通りだ").contains(&"toori".to_owned()));
}

#[test]
fn a_point_isnt_half_of_a_doubled_word() {
    // ときどき is とき doubled with its second half voiced.
    let found = grammar("本はときどき食べる。");
    assert!(!found.iter().any(|(t, _, _)| t == "とき"), "{found:?}");
}

#[test]
fn mono_to_quotes_only_before_a_verb_of_judging() {
    let quotes = |sentence: &str| {
        grammar(sentence)
            .iter()
            .any(|(_, ids, _)| ids.contains(&"to-quote".to_owned()))
    };
    assert!(quotes("いいものと思う。"));
    // ものと交換する: "exchange with", not a quote.
    assert!(!quotes("いいものと交換する。"));
}

#[test]
fn ga_hitsuyou_isnt_hitsuyou_to_suru() {
    let found = grammar("本が必要とするもの。");
    assert!(
        !found
            .iter()
            .any(|(_, ids, _)| ids.contains(&"hitsuyou-ga-aru".to_owned())),
        "{found:?}"
    );
    assert!(
        grammar("本が必要だ。")
            .iter()
            .any(|(_, ids, _)| ids.contains(&"hitsuyou-ga-aru".to_owned()))
    );
}

/// The fixture's words of `sentence`.
pub(crate) fn dict_words(sentence: &str) -> Vec<jmdict_core::segment::Word> {
    dict();
    jmdict_core::segment::segment(sentence)
}

#[test]
fn a_match_knows_its_end_and_its_points() {
    let mou = dict().by_id(PointId::Mou).unwrap();
    let mo = dict().by_id(PointId::MoParticle).unwrap();
    let m = crate::GrammarMatch::new(2, 3, vec![mou.clone()], MatchKind::Text);
    assert_eq!((m.end(), m.pieces.clone()), (5, vec![(2, 3)]));
    assert!(m.has(PointId::Mou) && !m.has(PointId::MoParticle));
    let both = crate::GrammarMatch::new(0, 1, vec![mo.clone(), mou], MatchKind::Text);
    let other = crate::GrammarMatch::new(0, 1, vec![mo], MatchKind::Text);
    assert!(m.shares_point(&both) && both.shares_point(&m));
    assert!(!m.shares_point(&other));
}

#[test]
fn a_words_text_is_cut_from_the_sentence() {
    let sentence = "本を食べる";
    let words = dict_words(sentence);
    let chars: Vec<char> = sentence.chars().collect();
    let text = crate::text::Text::new(sentence, &words);
    let texts: Vec<String> = words.iter().map(|w| crate::surface(&chars, w)).collect();
    assert_eq!(texts, ["本", "を", "食べる"]);
    assert!(words.iter().zip(&texts).all(|(w, t)| text.word(w) == t));
}

#[test]
fn text_reads_around_a_position() {
    let text = crate::text::Text::new("本を食べる", &[]);
    assert!(text.before_is(2, "本を") && text.before_is(2, "を"));
    assert!(!text.before_is(1, "本を") && !text.before_is(2, "本"));
    assert!(text.starts_at(2, "食べ") && text.starts_at(5, ""));
    assert!(!text.starts_at(2, "を") && !text.starts_at(9, ""));
}

#[test]
fn an_entry_is_spelled_in_kanji_or_kana() {
    dict();
    let eat = jmdict_core::lookup("食べる")[0];
    assert!(crate::entry::spelled(eat, "食べる") && crate::entry::spelled(eat, "たべる"));
    assert!(!crate::entry::spelled(eat, "食べ"));
    // 時 is とき and the suffix どき.
    assert_eq!(crate::entry::entries_spelled("時").count(), 2);
    assert_eq!(crate::entry::entries_spelled("ない時").count(), 0);
}

#[test]
fn the_first_gloss_is_searched_lowercase() {
    dict();
    let swap = jmdict_core::lookup("交換")[0];
    assert!(crate::entry::first_gloss_has(swap, &["make ", "swap"]));
    assert!(!crate::entry::first_gloss_has(swap, &["make "]));
}

#[test]
fn a_little_more_isnt_already() {
    assert!(ids("もう食べた").contains(&"mou".to_owned()));
    // The whole ちょっと, past the 2 chars the check once read.
    assert!(!ids("もうちょっと食べた").contains(&"mou".to_owned()));
}

#[test]
fn a_clause_runs_to_a_comma_or_a_sentences_end() {
    let chars: Vec<char> = "本を食べ、高い，本。".chars().collect();
    assert_eq!(crate::text::clause_from(&chars, 0), "本を食べ");
    assert_eq!(crate::text::clause_from(&chars, 5), "高い");
    assert_eq!(crate::text::clause_from(&chars, 8), "本");
    assert_eq!(crate::text::clause_from(&chars, 20), "");
}

#[test]
fn a_sentence_ends_at_its_mark_a_closing_quote_or_the_text() {
    let chars: Vec<char> = "本。本』本、".chars().collect();
    assert!(crate::text::ends_sentence(&chars, 1) && crate::text::ends_sentence(&chars, 3));
    assert!(crate::text::ends_sentence(&chars, 6));
    assert!(!crate::text::ends_sentence(&chars, 0) && !crate::text::ends_sentence(&chars, 5));
}

/// The fixture's point `id`.
pub(crate) fn entry(id: PointId) -> std::sync::Arc<grammar_core::GrammarEntry> {
    dict().by_id(id).unwrap()
}

pub(crate) fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// Runs `f` on `s` as the matcher reads it, with the fixture's words.
pub(crate) fn with_words<T>(s: &str, f: impl FnOnce(&crate::text::Text<'_>) -> T) -> T {
    let words = dict_words(s);
    f(&crate::text::Text::new(s, &words))
}

#[test]
fn reading_a_match_as_a_point_the_dictionary_lacks_changes_nothing() {
    let mut m = crate::GrammarMatch::new(0, 1, vec![entry(PointId::Mou)], MatchKind::Text);
    // The fixture has no ても.
    assert!(!m.read_as(dict(), PointId::Temo) && m.is_only(PointId::Mou));
    assert!(m.read_as(dict(), PointId::MoParticle) && m.is_only(PointId::MoParticle));
    m.move_to(2, 3);
    assert_eq!((m.start, m.end(), m.pieces), (2, 5, vec![(2, 3)]));
}

#[test]
fn an_amount_ends_at_a_numeral_word_its_counter_or_digits() {
    use crate::head::amount_before;
    let amount = |s: &str, at: usize| with_words(s, |text| amount_before(text, at));
    assert!(amount("15頃", 2) && amount("百に", 1) && amount("数年に", 2));
    // The lone 何 is "what".
    assert!(!amount("本に", 1) && !amount("何か", 1) && !amount("本", 0));
}

#[test]
fn a_kana_letter_isnt_a_mark() {
    use crate::text::kana_letter;
    assert!(kana_letter('ぁ') && kana_letter('ん') && kana_letter('ゖ'));
    assert!(!kana_letter('ゝ') && !kana_letter('ア') && !kana_letter('本'));
}

#[test]
fn the_words_at_and_around_a_position() {
    // The lattice leaves 、 out: no word is there.
    with_words("本を、食べる", |text| {
        let base = |w: Option<&jmdict_core::segment::Word>| w.map(|w| w.base.clone());
        let is = |w, b: &str| base(w).as_deref() == Some(b);
        assert!(is(text.word_at(0), "本") && is(text.word_at(4), "食べる"));
        assert!(text.word_at(2).is_none() && text.word_at(6).is_none());
        assert!(is(text.word_starting(3), "食べる") && text.word_starting(4).is_none());
        assert!(is(text.word_ending(1), "本") && is(text.word_ending(6), "食べる"));
        assert!(text.word_ending(0).is_none() && text.word_ending(3).is_none());
        assert!(is(text.word_around(4), "食べる") && text.word_around(3).is_none());
        let bases = |w: &[jmdict_core::segment::Word]| -> Vec<String> {
            w.iter().map(|w| w.base.clone()).collect()
        };
        // By where they start; by any char.
        assert_eq!(bases(text.words_in(1, 5)), ["を", "食べる"]);
        assert_eq!(bases(text.words_in(4, 6)), Vec::<String>::new());
        assert_eq!(bases(text.words_over(4, 5)), ["食べる"]);
        assert_eq!(bases(text.words_over(0, 3)), ["本", "を"]);
        assert!(text.words_over(2, 3).is_empty());
    });
}

#[test]
fn hodo_after_a_demonstrative_is_the_extent() {
    let ids = |s: &str| -> Vec<(String, String)> {
        grammar(s)
            .into_iter()
            .filter(|(t, _, _)| t.starts_with("ほど"))
            .map(|(t, ids, _)| (t, ids.join(",")))
            .collect()
    };
    let is = |t: &str, id: &str| vec![(t.to_owned(), id.to_owned())];
    // それほど is one word in the dictionary: its ほど shows.
    assert_eq!(ids("それほど食べる。"), is("ほど", "hodo-extent"));
    assert_eq!(ids("それほど高くない。"), is("ほど高くない", "hodo-nai"));
    // どれほど asks: no comparison.
    assert_eq!(ids("どれほど高くない。"), is("ほど", "hodo-extent"));
    // A plain noun takes only the comparison.
    assert_eq!(ids("本ほど食べる。"), []);
}

#[test]
fn a_quoted_na_after_a_verb_isnt_naru() {
    let found = grammar("行くなって言う。");
    let has = |id: &str| found.iter().any(|(_, ids, _)| ids.contains(&id.to_owned()));
    assert!(has("na-prohibition") && !has("naru"), "{found:?}");
    assert!(
        grammar("高くなって言う。")
            .iter()
            .any(|(_, ids, _)| ids.contains(&"naru".to_owned()))
    );
}

#[test]
fn the_ni_of_ma_ni_au_is_no_point() {
    let found = grammar("間に合った。");
    assert!(
        found.iter().all(|(t, _, _)| !t.starts_with('に')),
        "{found:?}"
    );
}

#[test]
fn a_noni_says_what_for_only_after_a_plain_verb() {
    let ids = |s: &str| -> Vec<String> {
        grammar(s)
            .into_iter()
            .filter(|(t, _, _)| t == "のに")
            .flat_map(|(_, ids, _)| ids)
            .collect()
    };
    assert_eq!(ids("食べたのに高い。"), ["noni"]);
    assert_eq!(ids("高いのに食べる。"), ["noni"]);
    assert_eq!(ids("食べるのに高い。").len(), 2);
    assert_eq!(ids("勉強するのに高い。").len(), 2);
}

#[test]
fn the_na_that_links_a_word_is_the_copulas() {
    let na = |s: &str| {
        Analyzer::new(dict())
            .analyze(s)
            .words
            .into_iter()
            .find(|w| w.len == 1 && s.chars().nth(w.start) == Some('な'))
            .map(|w| w.base)
    };
    assert_eq!(na("静かな本。").as_deref(), Some("だ"));
    // The one that ends a clause: "don't".
    assert_eq!(na("行くな。").as_deref(), Some("な"));
}

#[test]
fn a_word_listed_as_several_people_shows_its_plural() {
    let tachi = |s: &str| {
        grammar(s)
            .into_iter()
            .find(|(_, ids, _)| ids.contains(&"tachi".to_owned()))
            .map(|(t, _, _)| t)
    };
    assert_eq!(tachi("彼らは食べる。").as_deref(), Some("ら"));
}
