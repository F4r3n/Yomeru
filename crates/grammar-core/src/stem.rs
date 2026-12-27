//! The stem of an example's `word` that its mark comes after: 飲み for 飲む
//! in 昨日は飲み{すぎた}.

/// The last kana of a godan verb, and what it turns into (書: 書か, 書き, 書い).
const GODAN: [(char, &str); 9] = [
    ('う', "わいえおっ"),
    ('く', "かきけこいっ"),
    ('ぐ', "がぎげごい"),
    ('す', "さしせそ"),
    ('つ', "たちてとっ"),
    ('ぬ', "なにねのん"),
    ('ぶ', "ばびべぼん"),
    ('む', "まみめもん"),
    ('る', "らりれろっ"),
];

/// Every stem a conjugation of `word` starts with. Wider than one verb
/// class: the spelling doesn't say whether る is ichidan or godan.
fn stems(word: &str) -> Vec<String> {
    let with = |root: &str, ends: &[&str]| ends.iter().map(|e| format!("{root}{e}")).collect();
    if let Some(root) = word.strip_suffix("する") {
        let mut stems: Vec<String> = with(root, &["し", "せ", "さ", "す", "すれ"]);
        // こする is a verb of its own, けがする isn't: the spelling is the same.
        if ends_in_kana(root) {
            stems.extend(regular_stems(word));
        }
        return stems;
    }
    if let Some(root) = word.strip_suffix("来る") {
        return with(root, &["来", "来れ"]);
    }
    if let Some(root) = word.strip_suffix("くる") {
        let mut stems: Vec<String> = with(root, &["き", "こ", "く", "くれ"]);
        // つくる, おくる, not 持ってくる.
        if ends_in_kana(root) {
            stems.extend(regular_stems(word));
        }
        return stems;
    }
    if word == "いい" {
        return with("", &["よ", "よく", "よけれ", "よかっ"]);
    }
    if let Some(root) = word.strip_suffix('い') {
        return with(root, &["", "く", "けれ", "かっ"]);
    }
    regular_stems(word)
}

fn ends_in_kana(s: &str) -> bool {
    s.chars()
        .next_back()
        .is_some_and(|c| ('ぁ'..='ん').contains(&c))
}

/// The stems of `word` read as a godan or ichidan verb.
fn regular_stems(word: &str) -> Vec<String> {
    let mut chars = word.chars();
    let last = chars.next_back();
    let root = chars.as_str();
    GODAN
        .iter()
        .find(|(end, _)| Some(*end) == last)
        .map(|(_, ends)| {
            std::iter::once(root.to_owned())
                .chain(ends.chars().map(|e| format!("{root}{e}")))
                .collect()
        })
        .unwrap_or_default()
}

/// The end of `before` that is a stem of `word`, a dictionary form, the
/// longest; also its て form (買って{やる}). `None` when there is none.
pub fn stem_before<'t>(word: &str, before: &'t str) -> Option<&'t str> {
    stems(word)
        .into_iter()
        .flat_map(|s| [format!("{s}て"), format!("{s}で"), s])
        .filter(|s| !matches!(s.as_str(), "" | "て" | "で") && before.ends_with(s.as_str()))
        .max_by_key(String::len)
        .and_then(|s| before.get(before.len() - s.len()..))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stem_is_found_before_the_mark() {
        for (word, before, stem) in [
            ("飲む", "昨日は飲み", Some("飲み")),
            ("飲む", "薬を飲ん", Some("飲ん")),
            ("行く", "そこへ行っ", Some("行っ")),
            ("高い", "これは高", Some("高")),
            ("高い", "背が高く", Some("高く")),
            ("いい", "天気がよ", Some("よ")),
            ("食べる", "私は食べ", Some("食べ")),
            ("書き直す", "書き直", Some("書き直")),
            ("勉強する", "毎日勉強し", Some("勉強し")),
            ("する", "親切にす", Some("す")),
            ("くる", "学校にこ", Some("こ")),
            ("来る", "早く来", Some("来")),
            ("買う", "弟に買って", Some("買って")),
            ("つくる", "ケーキをつくり", Some("つくり")),
            ("つくる", "ケーキをつくっ", Some("つくっ")),
            ("こする", "目をこすっ", Some("こすっ")),
            ("けがする", "足をけがし", Some("けがし")),
            ("飲む", "昨日は食べ", None),
            ("飲む", "昨日は飲む", None),
            ("静か", "静か", None),
        ] {
            assert_eq!(stem_before(word, before), stem, "{word} in {before}");
        }
    }
}
