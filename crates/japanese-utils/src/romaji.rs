//! Romaji → hiragana conversion, shared by anywhere the app lets a user type
//! Japanese input in ASCII (Lookup, and the search bars in Staged / Word
//! List).

pub fn is_romaji(s: &str) -> bool {
    !s.is_empty()
        && s.chars().any(|c| c.is_ascii_alphabetic())
        && s.chars()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '\'' | '’'))
}

/// True if a word (given its headword and reading) matches a user's search
/// `query` — substring match against the headword, plus a substring match
/// against the reading using the query as typed and, if it looks like
/// romaji, its hiragana and katakana conversions. `query` must already be trimmed and
/// lowercased by the caller (`headword`/`reading` are lowercased/compared
/// here). An empty query always matches.
///
/// Converts the query on every call; when filtering a list, build a
/// [`PreparedQuery`] once and call [`PreparedQuery::matches`] per item.
pub fn matches_query(headword: &str, reading: &str, query: &str) -> bool {
    PreparedQuery::new(query).matches(headword, reading)
}

/// A search query with its romaji → kana conversions done up front, so
/// matching it against many words doesn't redo them per word. Same matching
/// rules as [`matches_query`]; `query` must already be trimmed and lowercased.
pub struct PreparedQuery<'a> {
    query: &'a str,
    /// `(hiragana, katakana)` when the query looks like romaji.
    kana: Option<(String, String)>,
}

impl<'a> PreparedQuery<'a> {
    pub fn new(query: &'a str) -> Self {
        let kana = is_romaji(query).then(|| {
            let hiragana = romaji_to_hiragana(query);
            let katakana = hiragana_to_katakana(&hiragana);
            (hiragana, katakana)
        });
        Self { query, kana }
    }

    pub fn is_empty(&self) -> bool {
        self.query.is_empty()
    }

    pub fn matches(&self, headword: &str, reading: &str) -> bool {
        if self.query.is_empty() {
            return true;
        }
        // Only allocate a lowercased copy when there's something to lower.
        let headword_hit = if headword.chars().any(char::is_uppercase) {
            headword.to_lowercase().contains(self.query)
        } else {
            headword.contains(self.query)
        };
        if headword_hit || reading.contains(self.query) {
            return true;
        }
        match &self.kana {
            Some((hira, kata)) => {
                reading.contains(hira.as_str()) || reading.contains(kata.as_str())
            }
            None => false,
        }
    }

    /// The query as given.
    pub fn text(&self) -> &str {
        self.query
    }

    /// Whether `text` starts with the query, also typed in romaji.
    pub fn starts(&self, text: &str) -> bool {
        text.starts_with(self.query)
            || self.kana.as_ref().is_some_and(|(hira, kata)| {
                text.starts_with(hira.as_str()) || text.starts_with(kata.as_str())
            })
    }

    /// Whether the query is the whole of `text`, also typed in romaji.
    pub fn spells(&self, text: &str) -> bool {
        text == self.query
            || self
                .kana
                .as_ref()
                .is_some_and(|(hira, kata)| text == hira || text == kata)
    }

    /// The one of a grammar point's other spellings the query finds: the one
    /// it spells whole, else the first holding it ("baii" finds ばいい before
    /// ばいいですか). `None` for an empty query.
    pub fn find_form<'f>(&self, forms: &'f [String]) -> Option<&'f str> {
        if self.query.is_empty() {
            return None;
        }
        forms
            .iter()
            .find(|f| self.spells(f))
            .or_else(|| forms.iter().find(|f| self.matches(f, f)))
            .map(String::as_str)
    }
}

/// Hiragana → katakana, with `-` as the long-vowel mark ー, so romaji can
/// also match katakana words ("ko-hi-" → こ-ひ- → コーヒー). Other
/// characters pass through.
pub fn hiragana_to_katakana(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            '-' => 'ー',
            _ => c,
        })
        .collect()
}

/// A katakana char as hiragana; any other as it is.
pub fn to_hiragana(c: char) -> char {
    match c {
        'ァ'..='ヶ' => char::from_u32(u32::from(c) - 0x60).unwrap_or(c),
        _ => c,
    }
}

/// Hepburn romaji → hiragana.
pub fn romaji_to_hiragana(input: &str) -> String {
    let s = input.to_lowercase();
    let mut out = String::with_capacity(s.len()); // Pre-allocate to avoid re-allocations
    let mut remainder = s.as_str();

    while !remainder.is_empty() {
        // 1. Handle double consonants (Sokuon 'っ')
        let mut chars = remainder.chars();
        if let (Some(c1), Some(c2)) = (chars.next(), chars.next())
            && c1 != 'n'
            && c1.is_ascii_alphabetic()
            && !matches!(c1, 'a' | 'e' | 'i' | 'o' | 'u')
            && c1 == c2
        {
            out.push('っ');
            remainder = &remainder[c1.len_utf8()..];
            continue;
        }

        // 2. Handle standalone 'n' (ん)
        // "n'" is an explicit ん, so "nan'yo" → なんよ while "nanyo" → なにょ.
        if let Some(rest) = remainder
            .strip_prefix("n'")
            .or_else(|| remainder.strip_prefix("n’"))
        {
            out.push('ん');
            remainder = rest;
            continue;
        }
        // IME-style "nn" at the end or before a consonant is a single ん
        // ("honn" → ほん). Before a vowel or y it stays ん + n… ("konnichiwa").
        if let Some(rest) = remainder.strip_prefix("nn")
            && !matches!(rest.chars().next(), Some('a' | 'e' | 'i' | 'o' | 'u' | 'y'))
        {
            out.push('ん');
            remainder = rest;
            continue;
        }
        if remainder.starts_with('n') {
            let next_char = remainder.chars().nth(1);
            if next_char.is_none() || !matches!(next_char, Some('a' | 'e' | 'i' | 'o' | 'u' | 'y'))
            {
                out.push('ん');
                remainder = &remainder[1..];
                continue;
            }
        }

        // 3. Match Romaji chunks (3, 2, or 1 chars) without allocating Strings
        let mut matched = false;
        // Check chunks by character count, mapping them to byte lengths
        for char_len in [3, 2, 1] {
            let byte_end = remainder
                .char_indices()
                .nth(char_len)
                .map_or(remainder.len(), |(idx, _)| idx);
            let chunk = &remainder[..byte_end];

            if !chunk.is_empty()
                && let Some(rep) = lookup_romaji(chunk)
            {
                out.push_str(rep);
                remainder = &remainder[byte_end..];
                matched = true;
                break;
            }

            // If we've reached the end of the string, no need to try smaller lengths
            if byte_end == remainder.len() && char_len > remainder.chars().count() {
                continue;
            }
        }

        // 4. Fallback for un-matched characters (punctuation, spaces, etc.)
        if !matched && let Some(c) = remainder.chars().next() {
            out.push(c);
            remainder = &remainder[c.len_utf8()..];
        }
    }

    out
}

/// Whether `text` has any kana or kanji: romaji alone doesn't.
pub fn has_japanese(text: &str) -> bool {
    use crate::{is_hiragana, is_kanji, is_katakana};
    text.chars()
        .any(|c| is_hiragana(c) || is_katakana(c) || is_kanji(c))
}

/// A typed Japanese answer with its romaji in hiragana, also while it is
/// being typed ("nagar" → ながr). Words apart: "wa", "o" and "e" after
/// another word are the particles (kyou wa → きょうは), and the spaces
/// go. A word with a capital past its first letter, or all in capitals,
/// stays (iPhone, CD, Tシャツ; not the "Nagara" a phone capitalizes). So does everything that isn't ASCII letters.
pub fn answer_to_kana(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // The space before a run, dropped if one side of it is romaji.
    let mut space = String::new();
    let mut rest = text;
    let mut after_romaji = false;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            space.push(c);
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
            continue;
        }
        let letter = |c: char| c.is_ascii_alphabetic() || matches!(c, '-' | '\'' | '’');
        let run_end = rest.find(|c| !letter(c)).unwrap_or(rest.len());
        let (run, tail) = rest.split_at(run_end);
        let capitals = run.chars().skip(1).any(|c| c.is_ascii_uppercase())
            || !run.chars().any(|c| c.is_ascii_lowercase());
        // "O" alone: a phone's capital, for を.
        let lone_vowel =
            out.is_empty() && tail.trim().is_empty() && matches!(run, "A" | "I" | "U" | "E" | "O");
        if !capitals || lone_vowel {
            match run {
                "wa" if !out.is_empty() => out.push('は'),
                "o" if !out.is_empty() => out.push('を'),
                "e" if !out.is_empty() => out.push('へ'),
                _ => out.push_str(&romaji_to_hiragana(run).replace('-', "ー")),
            }
            space.clear();
            after_romaji = true;
            rest = tail;
            continue;
        }
        if !after_romaji {
            out.push_str(&space);
        }
        space.clear();
        after_romaji = false;
        if run.is_empty() {
            out.push(c);
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
        } else {
            out.push_str(run);
            rest = tail;
        }
    }
    out
}

/// Kana by its sound, for comparing with an answer typed in romaji, which
/// can't tell は from わ, を from お, へ from え, づ from ず or ぢ from じ, nor
/// katakana from hiragana.
pub fn sound(kana: &str) -> String {
    kana.chars()
        .map(|c| match to_hiragana(c) {
            'は' => 'わ',
            'を' => 'お',
            'へ' => 'え',
            'づ' => 'ず',
            'ぢ' => 'じ',
            other => other,
        })
        .collect()
}

fn lookup_romaji(c: &str) -> Option<&'static str> {
    Some(match c {
        "kya" => "きゃ",
        "kyu" => "きゅ",
        "kyo" => "きょ",
        "sha" => "しゃ",
        "shu" => "しゅ",
        "sho" => "しょ",
        "shi" => "し",
        "cha" => "ちゃ",
        "chu" => "ちゅ",
        "cho" => "ちょ",
        "chi" => "ち",
        "tsu" => "つ",
        "nya" => "にゃ",
        "nyu" => "にゅ",
        "nyo" => "にょ",
        "hya" => "ひゃ",
        "hyu" => "ひゅ",
        "hyo" => "ひょ",
        "mya" => "みゃ",
        "myu" => "みゅ",
        "myo" => "みょ",
        "rya" => "りゃ",
        "ryu" => "りゅ",
        "ryo" => "りょ",
        "gya" => "ぎゃ",
        "gyu" => "ぎゅ",
        "gyo" => "ぎょ",
        "ja" => "じゃ",
        "ju" => "じゅ",
        "jo" => "じょ",
        "ji" => "じ",
        "jya" => "じゃ",
        "jyu" => "じゅ",
        "jyo" => "じょ",
        "bya" => "びゃ",
        "byu" => "びゅ",
        "byo" => "びょ",
        "pya" => "ぴゃ",
        "pyu" => "ぴゅ",
        "pyo" => "ぴょ",
        // づ/ぢ and Kunrei/IME-style spellings (e.g. "tsudukeru" → つづける).
        "dzu" => "づ",
        "dji" => "ぢ",
        "dya" => "ぢゃ",
        "dyu" => "ぢゅ",
        "dyo" => "ぢょ",
        "sya" => "しゃ",
        "syu" => "しゅ",
        "syo" => "しょ",
        "tya" => "ちゃ",
        "tyu" => "ちゅ",
        "tyo" => "ちょ",
        "zya" => "じゃ",
        "zyu" => "じゅ",
        "zyo" => "じょ",
        "du" => "づ",
        "di" => "ぢ",
        "tu" => "つ",
        "ti" => "ち",
        "si" => "し",
        "zi" => "じ",
        "hu" => "ふ",
        "ka" => "か",
        "ki" => "き",
        "ku" => "く",
        "ke" => "け",
        "ko" => "こ",
        "ga" => "が",
        "gi" => "ぎ",
        "gu" => "ぐ",
        "ge" => "げ",
        "go" => "ご",
        "sa" => "さ",
        "su" => "す",
        "se" => "せ",
        "so" => "そ",
        "za" => "ざ",
        "zu" => "ず",
        "ze" => "ぜ",
        "zo" => "ぞ",
        "ta" => "た",
        "te" => "て",
        "to" => "と",
        "da" => "だ",
        "de" => "で",
        "do" => "ど",
        "na" => "な",
        "ni" => "に",
        "nu" => "ぬ",
        "ne" => "ね",
        "no" => "の",
        "ha" => "は",
        "hi" => "ひ",
        "fu" => "ふ",
        "he" => "へ",
        "ho" => "ほ",
        "ba" => "ば",
        "bi" => "び",
        "bu" => "ぶ",
        "be" => "べ",
        "bo" => "ぼ",
        "pa" => "ぱ",
        "pi" => "ぴ",
        "pu" => "ぷ",
        "pe" => "ぺ",
        "po" => "ぽ",
        "ma" => "ま",
        "mi" => "み",
        "mu" => "む",
        "me" => "め",
        "mo" => "も",
        "ya" => "や",
        "yu" => "ゆ",
        "yo" => "よ",
        "ra" => "ら",
        "ri" => "り",
        "ru" => "る",
        "re" => "れ",
        "ro" => "ろ",
        "wa" => "わ",
        "wo" => "を",
        "a" => "あ",
        "i" => "い",
        "u" => "う",
        "e" => "え",
        "o" => "お",
        "n" => "ん",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn romaji_alone_is_not_japanese() {
        assert!(!has_japanese("kyou wa nichiyoubi desu."));
        assert!(has_japanese("OKです") && has_japanese("ＦＡＸも"));
    }

    #[test]
    fn a_typed_answer_is_read_as_kana() {
        for (typed, kana) in [
            ("nagara", "ながら"),
            ("nagar", "ながr"),
            ("ja nai", "じゃない"),
            ("kyou wa nichiyoubi desu", "きょうはにちようびです"),
            ("hon o yomu.", "ほんをよむ."),
            ("gakkou e iku", "がっこうへいく"),
            ("wa", "わ"),
            ("ko-hi-", "こーひー"),
            // Japanese, or both.
            ("ながら", "ながら"),
            ("今日 は", "今日 は"),
            ("今日wa日曜日desu", "今日は日曜日です"),
            ("CDをkau", "CDをかう"),
            ("Tシャツ", "Tシャツ"),
            ("iPhone", "iPhone"),
            ("O", "お"),
            ("Eメール", "Eメール"),
            ("Nagara", "ながら"),
            ("", ""),
        ] {
            assert_eq!(answer_to_kana(typed), kana, "{typed}");
        }
        assert_eq!(sound("には"), sound("にわ"));
        assert_eq!(sound("ヲ"), sound("お"));
    }

    #[test]
    fn a_query_finds_the_form_it_spells() {
        let forms = ["ばいいですか", "ばいい", "たらいいのに"].map(String::from);
        let find = |q: &str| PreparedQuery::new(q).find_form(&forms);
        assert_eq!(find("baii"), Some("ばいい"));
        assert_eq!(find("ばいい"), Some("ばいい"));
        assert_eq!(find("noni"), Some("たらいいのに"));
        assert_eq!(find("nakya"), None);
        assert_eq!(find(""), None);
    }

    #[test]
    fn empty_input_returns_empty() {
        assert_eq!(romaji_to_hiragana(""), "");
    }

    #[test]
    fn single_vowels_map() {
        assert_eq!(romaji_to_hiragana("a"), "あ");
        assert_eq!(romaji_to_hiragana("i"), "い");
        assert_eq!(romaji_to_hiragana("u"), "う");
        assert_eq!(romaji_to_hiragana("e"), "え");
        assert_eq!(romaji_to_hiragana("o"), "お");
    }

    #[test]
    fn basic_cv_syllables() {
        assert_eq!(romaji_to_hiragana("ka"), "か");
        assert_eq!(romaji_to_hiragana("su"), "す");
        assert_eq!(romaji_to_hiragana("to"), "と");
        assert_eq!(romaji_to_hiragana("ne"), "ね");
        assert_eq!(romaji_to_hiragana("mo"), "も");
    }

    #[test]
    fn prefers_longest_match() {
        // "kya" must consume all three chars, not split into "k" + "ya".
        assert_eq!(romaji_to_hiragana("kya"), "きゃ");
        assert_eq!(romaji_to_hiragana("ryu"), "りゅ");
    }

    #[test]
    fn three_char_digraphs() {
        assert_eq!(romaji_to_hiragana("sha"), "しゃ");
        assert_eq!(romaji_to_hiragana("cho"), "ちょ");
        assert_eq!(romaji_to_hiragana("tsu"), "つ");
    }

    #[test]
    fn sokuon_doubles_consonant() {
        // Doubled non-vowel, non-n consonant → っ + the syllable.
        assert_eq!(romaji_to_hiragana("kka"), "っか");
        assert_eq!(romaji_to_hiragana("tta"), "った");
        assert_eq!(romaji_to_hiragana("sshi"), "っし");
        assert_eq!(romaji_to_hiragana("kitte"), "きって");
    }

    #[test]
    fn sokuon_skips_n_and_vowels() {
        // "nn" must become ん + n…, NOT っ — the algorithm excludes 'n' from
        // the gemination rule because "nn" is the standard way to type ん
        // before a vowel.
        assert_eq!(romaji_to_hiragana("nni"), "んに");
        // Doubled vowels are just two vowels, never っ.
        assert_eq!(romaji_to_hiragana("aa"), "ああ");
        assert_eq!(romaji_to_hiragana("oo"), "おお");
    }

    #[test]
    fn n_before_consonant_becomes_hiragana_n() {
        assert_eq!(romaji_to_hiragana("nko"), "んこ");
        assert_eq!(romaji_to_hiragana("konnichiwa"), "こんにちわ");
    }

    #[test]
    fn n_before_vowel_or_y_stays_attached() {
        // "na" is the syllable な, NOT ん + あ.
        assert_eq!(romaji_to_hiragana("na"), "な");
        assert_eq!(romaji_to_hiragana("ni"), "に");
        // "nya" is the digraph にゃ, NOT ん + や.
        assert_eq!(romaji_to_hiragana("nya"), "にゃ");
        assert_eq!(romaji_to_hiragana("nyu"), "にゅ");
    }

    #[test]
    fn bare_and_terminal_n() {
        assert_eq!(romaji_to_hiragana("n"), "ん");
        assert_eq!(romaji_to_hiragana("san"), "さん");
        assert_eq!(romaji_to_hiragana("ramen"), "らめん");
    }

    #[test]
    fn ji_variants_both_map_to_zi() {
        assert_eq!(romaji_to_hiragana("ji"), "じ");
        // Both nihon-shiki ("jya") and hepburn-ish ("ja") map to じゃ.
        assert_eq!(romaji_to_hiragana("ja"), "じゃ");
        assert_eq!(romaji_to_hiragana("jya"), "じゃ");
    }

    #[test]
    fn du_and_di_map_to_dakuten_tsu_and_chi() {
        assert_eq!(romaji_to_hiragana("tsudukeru"), "つづける");
        assert_eq!(romaji_to_hiragana("tsudzukeru"), "つづける");
        assert_eq!(romaji_to_hiragana("hanadi"), "はなぢ");
    }

    #[test]
    fn kunrei_spellings_map() {
        assert_eq!(romaji_to_hiragana("tukeru"), "つける");
        assert_eq!(romaji_to_hiragana("sinbun"), "しんぶん");
        assert_eq!(romaji_to_hiragana("huji"), "ふじ");
        assert_eq!(romaji_to_hiragana("tyotto"), "ちょっと");
    }

    #[test]
    fn apostrophe_forces_standalone_n() {
        assert_eq!(romaji_to_hiragana("nanyo"), "なにょ");
        assert_eq!(romaji_to_hiragana("nan'yo"), "なんよ");
        assert_eq!(romaji_to_hiragana("nan’yo"), "なんよ");
        assert_eq!(romaji_to_hiragana("kin'en"), "きんえん");
        assert!(is_romaji("nan'yo"));
        assert!(!is_romaji("'"));
    }

    #[test]
    fn double_n_before_consonant_or_end_is_single_n() {
        assert_eq!(romaji_to_hiragana("honn"), "ほん");
        assert_eq!(romaji_to_hiragana("sannpo"), "さんぽ");
        assert_eq!(romaji_to_hiragana("konnichiwa"), "こんにちわ");
    }

    #[test]
    fn hiragana_to_katakana_converts_kana_and_long_vowel() {
        assert_eq!(hiragana_to_katakana("ねこ"), "ネコ");
        assert_eq!(hiragana_to_katakana("ちょっと"), "チョット");
        assert_eq!(
            hiragana_to_katakana(&romaji_to_hiragana("ko-hi-")),
            "コーヒー"
        );
        assert_eq!(hiragana_to_katakana("猫ab"), "猫ab");
    }

    #[test]
    fn input_is_lowercased() {
        assert_eq!(romaji_to_hiragana("Ka"), "か");
        assert_eq!(romaji_to_hiragana("KONNICHIWA"), "こんにちわ");
    }

    #[test]
    fn unmatched_chars_pass_through() {
        // Hyphens, punctuation, spaces aren't in the table — preserved verbatim.
        assert_eq!(romaji_to_hiragana("ka-ki"), "か-き");
        assert_eq!(romaji_to_hiragana("ka ki"), "か き");
        assert_eq!(romaji_to_hiragana("ka, ki"), "か, き");
    }

    #[test]
    fn matches_query_empty_query_matches_everything() {
        assert!(matches_query("猫", "ねこ", ""));
    }

    #[test]
    fn matches_query_romaji_matches_via_reading() {
        assert!(matches_query("猫", "ねこ", "neko"));
        assert!(!matches_query("猫", "ねこ", "inu"));
    }

    #[test]
    fn matches_query_romaji_matches_katakana_reading() {
        assert!(matches_query("パン", "パン", "pan"));
        assert!(matches_query("コーヒー", "コーヒー", "ko-hi-"));
        assert!(!matches_query("パン", "パン", "inu"));
    }

    #[test]
    fn matches_query_plain_kana_matches_reading_directly() {
        assert!(matches_query("猫", "ねこ", "ねこ"));
    }

    #[test]
    fn matches_query_headword_substring_is_case_insensitive() {
        assert!(matches_query("Neko", "ねこ", "nek"));
    }
}
