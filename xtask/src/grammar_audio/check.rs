//! `grammar-audio --check`: lists the examples VOICEVOX may misread. Its
//! reading of each sentence (the `kana` of `/audio_query`) must hold the
//! reading of every kanji word: the Tanaka corpus's, for a Tatoeba sentence
//! (本(ほん), 何(なに)), and one of JMdict's, for every sentence.

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// A kanji word the reading must hold: one of `kana`.
struct Expected {
    word: String,
    kana: Vec<String>,
    source: &'static str,
}

pub struct Paths<'a> {
    pub jmdict: &'a Path,
    pub examples: &'a Path,
    pub report: &'a Path,
    /// The engine's readings from earlier runs, by sentence.
    pub cache: &'a Path,
}

pub fn run(engine: &str, dict: &grammar_core::GrammarDict, paths: &Paths<'_>) -> Result<()> {
    let bytes = std::fs::read(paths.jmdict)
        .with_context(|| format!("reading {}", paths.jmdict.display()))?;
    jmdict_core::dictionary::init(&bytes).with_context(|| {
        format!(
            "loading {} (rebuild it with build-dict)",
            paths.jmdict.display()
        )
    })?;
    let tanaka = read_tanaka(paths.examples)?;
    let mut cache = Cache::open(paths.cache)?;

    let mut out = String::new();
    let (mut checked, mut suspects) = (0, 0);
    for entry in dict.entries() {
        for ex in &entry.examples {
            // A `say` is already a reading someone checked.
            if !ex.say.is_empty() {
                continue;
            }
            let plain = grammar_core::types::plain(&ex.ja);
            let mut expected = jmdict_readings(&plain);
            if let Some(b) = tanaka
                .get(ex.tatoeba.as_str())
                .and_then(|(a, b)| (*a == plain).then_some(b))
            {
                expected.extend(tanaka_readings(b));
            }
            if expected.is_empty() {
                continue;
            }
            let heard: Vec<char> = spelled(&cache.reading(engine, &plain)?);
            let missing: Vec<_> = expected
                .iter()
                .filter(|e| !e.kana.iter().any(|k| holds(&heard, k)))
                .collect();
            checked += 1;
            if checked % 500 == 0 {
                eprintln!("  {checked} checked, {suspects} suspect");
            }
            if missing.is_empty() {
                continue;
            }
            suspects += 1;
            let heard: String = heard.into_iter().collect();
            writeln!(
                out,
                "{} {} ({})\n  {plain}\n  VOICEVOX: {heard}",
                entry.seq, entry.id, ex.key
            )?;
            for e in missing {
                writeln!(
                    out,
                    "  expected {}: {} ({})",
                    e.word,
                    e.kana.join(" | "),
                    e.source
                )?;
            }
            out.push('\n');
        }
    }
    cache.save()?;
    std::fs::write(paths.report, &out)
        .with_context(|| format!("writing {}", paths.report.display()))?;
    eprintln!(
        "{checked} examples checked, {suspects} suspect → {}",
        paths.report.display()
    );
    Ok(())
}

/// The engine's readings, kept between runs: asking for 4,700 takes minutes.
struct Cache<'a> {
    path: &'a Path,
    readings: HashMap<String, String>,
    dirty: bool,
}

impl<'a> Cache<'a> {
    fn open(path: &'a Path) -> Result<Self> {
        let readings = match std::fs::read_to_string(path) {
            Ok(text) => text
                .lines()
                .filter_map(|l| l.split_once('\t'))
                .map(|(s, k)| (s.to_owned(), k.to_owned()))
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        Ok(Self {
            path,
            readings,
            dirty: false,
        })
    }

    fn reading(&mut self, engine: &str, text: &str) -> Result<String> {
        if let Some(kana) = self.readings.get(text) {
            return Ok(kana.clone());
        }
        let kana = engine_reading(engine, text).with_context(|| format!("reading {text:?}"))?;
        self.readings.insert(text.to_owned(), kana.clone());
        self.dirty = true;
        Ok(kana)
    }

    fn save(&self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let mut rows: Vec<_> = self.readings.iter().collect();
        rows.sort();
        let text: String = rows
            .into_iter()
            .map(|(s, k)| format!("{s}\t{k}\n"))
            .collect();
        std::fs::write(self.path, text).with_context(|| format!("writing {}", self.path.display()))
    }
}

/// The engine's reading of `text`, in katakana with accent marks.
fn engine_reading(engine: &str, text: &str) -> Result<String> {
    let query: serde_json::Value = ureq::post(&format!("{engine}/audio_query"))
        .query("text", text)
        .query("speaker", &grammar_core::audio::HIMARI.to_string())
        .send_empty()?
        .into_body()
        .read_json()?;
    Ok(query
        .get("kana")
        .and_then(serde_json::Value::as_str)
        .context("no kana in the audio query")?
        .to_owned())
}

/// Each kanji word of `sentence` with the readings of every JMdict entry it
/// may be: 金 is かね and きん, two entries.
fn jmdict_readings(sentence: &str) -> Vec<Expected> {
    let chars: Vec<char> = sentence.chars().collect();
    let mut out = Vec::new();
    for w in jmdict_core::segment::segment(sentence) {
        let Some(surface) = chars.get(w.start..w.start + w.len) else {
            continue;
        };
        let surface: String = surface.iter().collect();
        if w.entry.is_none() || !surface.chars().any(is_kanji) {
            continue;
        }
        let entries = w
            .entry
            .into_iter()
            .chain(jmdict_core::lookup::lookup(&w.base))
            .chain(jmdict_core::lookup::lookup(&surface));
        let mut kana = Vec::new();
        for entry in entries {
            for k in entry.kanji_forms.iter() {
                for r in entry.reading_forms.iter() {
                    let (stem, reading) = strip_okurigana(k.text.as_str(), r.text.as_str());
                    if stem.chars().any(is_kanji) && surface.starts_with(stem) {
                        kana.extend(readings(stem, reading));
                    }
                }
            }
        }
        kana.sort();
        kana.dedup();
        if !kana.is_empty() {
            out.push(Expected {
                word: surface,
                kana,
                source: "JMdict",
            });
        }
    }
    out
}

/// The readings a Tanaka B line gives: `本(ほん)[01]`, `何(なに)[01]`.
/// `いい(#2820690)` names an entry, not a reading.
fn tanaka_readings(b: &str) -> Vec<Expected> {
    let mut out = Vec::new();
    for token in b.split_whitespace() {
        let head = token.split(['(', '[', '{', '~']).next().unwrap_or_default();
        let Some(reading) = between(token, '(', ')').filter(|r| !r.starts_with('#')) else {
            continue;
        };
        let surface = between(token, '{', '}').unwrap_or(head);
        let (stem, reading) = strip_okurigana(head, reading);
        if stem.chars().any(is_kanji) && surface.contains(stem) {
            out.push(Expected {
                word: surface.to_owned(),
                kana: readings(stem, reading),
                source: "Tanaka",
            });
        }
    }
    out
}

/// `id` → (A line's Japanese, B line), from examples.utf.
fn read_tanaka(path: &Path) -> Result<HashMap<String, (String, String)>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {} (download-examples fetches it)", path.display()))?;
    let mut out = HashMap::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(a) = line.strip_prefix("A: ") else {
            continue;
        };
        let (Some((ja, rest)), Some(b)) = (a.split_once('\t'), lines.next()) else {
            continue;
        };
        let (Some((_, id)), Some(b)) = (rest.split_once("#ID="), b.strip_prefix("B: ")) else {
            continue;
        };
        out.insert(id.to_owned(), (ja.to_owned(), b.to_owned()));
    }
    Ok(out)
}

fn between(s: &str, open: char, close: char) -> Option<&str> {
    s.split_once(open)?
        .1
        .split_once(close)
        .map(|(inner, _)| inner)
}

/// A kanji form and its reading less the kana ending they share: 読む/よむ
/// gives 読/よ, which a conjugated 読んだ still starts with.
fn strip_okurigana<'a>(kanji: &'a str, reading: &'a str) -> (&'a str, &'a str) {
    let (mut k, mut r) = (kanji, reading);
    while let (Some(a), Some(b)) = (k.chars().last(), r.chars().last()) {
        if a != b || is_kanji(a) {
            break;
        }
        let (Some(k2), Some(r2)) = (k.strip_suffix(a), r.strip_suffix(b)) else {
            break;
        };
        (k, r) = (k2, r2);
    }
    (k, r)
}

/// A stem's readings: 来's changes as it conjugates.
fn readings(stem: &str, reading: &str) -> Vec<String> {
    if stem == "来" {
        return ["く", "き", "こ"].map(str::to_owned).to_vec();
    }
    vec![reading.to_owned()]
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '々')
}

/// Kana as compared: hiragana, no accent marks, ー as its vowel, づ ぢ as
/// ず じ (VOICEVOX writes つずける).
fn spelled(s: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for c in s.chars() {
        let c = match c {
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            '\'' | '/' | '_' | '、' | '？' | ' ' => continue,
            _ => c,
        };
        let c = match c {
            'づ' => 'ず',
            'ぢ' => 'じ',
            'ー' => match out.last().copied().and_then(vowel) {
                Some('a') => 'あ',
                Some('i') => 'い',
                Some('u') => 'う',
                Some('e') => 'え',
                _ => 'お',
            },
            _ => c,
        };
        out.push(c);
    }
    out
}

/// Whether `heard` holds `reading`, allowing for how a word sounds in a
/// sentence: voiced first kana (本 ぼん, 分 ぷん), a last kana doubled (一
/// いっ, 十 じゅっ), a long vowel spelled out (ほう as ほお, せい as せえ),
/// and the particles of an expression as said (とは as とわ).
fn holds(heard: &[char], reading: &str) -> bool {
    let want = spelled(reading);
    let last = want.len().saturating_sub(1);
    let fits = |i: usize, w: char, h: char| {
        let prev = i
            .checked_sub(1)
            .and_then(|p| want.get(p))
            .copied()
            .and_then(vowel);
        w == h
            || (i == 0 && voiced(w).contains(h))
            || (i == last && i > 0 && h == 'っ')
                && ("つちくき".contains(w) || (w == 'う' && want.get(i - 1) == Some(&'ゅ')))
            || matches!((w, h), ('は', 'わ') | ('を', 'お') | ('へ', 'え'))
            || (w == 'う' && prev == Some('o') && h == 'お')
            || (w == 'い' && prev == Some('e') && h == 'え')
    };
    !want.is_empty()
        && heard.windows(want.len()).any(|win| {
            win.iter()
                .zip(&want)
                .enumerate()
                .all(|(i, (&h, &w))| fits(i, w, h))
        })
}

/// What a kana sounds as when voiced: か → が, は → ば ぱ.
fn voiced(c: char) -> &'static str {
    const PAIRS: [(char, &str); 20] = [
        ('か', "が"),
        ('き', "ぎ"),
        ('く', "ぐ"),
        ('け', "げ"),
        ('こ', "ご"),
        ('さ', "ざ"),
        ('し', "じ"),
        ('す', "ず"),
        ('せ', "ぜ"),
        ('そ', "ぞ"),
        ('た', "だ"),
        ('ち', "じ"),
        ('つ', "ず"),
        ('て', "で"),
        ('と', "ど"),
        ('は', "ばぱ"),
        ('ひ', "びぴ"),
        ('ふ', "ぶぷ"),
        ('へ', "べぺ"),
        ('ほ', "ぼぽ"),
    ];
    PAIRS.iter().find(|(k, _)| *k == c).map_or("", |(_, v)| v)
}

fn vowel(c: char) -> Option<char> {
    const ROWS: [(char, &str); 5] = [
        ('a', "あかさたなはまやらわがざだばぱぁゃゎ"),
        ('i', "いきしちにひみりぎじぢびぴぃ"),
        ('u', "うくすつぬふむゆるぐずづぶぷぅゅ"),
        ('e', "えけせてねへめれげぜでべぺぇ"),
        ('o', "おこそとのほもよろをごぞどぼぽぉょ"),
    ];
    ROWS.iter()
        .find(|(_, row)| row.contains(c))
        .map(|&(v, _)| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_readings_as_spoken() {
        let heard = spelled("ニッポンコ_クケ'ンポオオ/ヨ'ンダ");
        assert!(holds(&heard, "にっぽんこくけんぽう"));
        assert!(holds(&heard, "よ"));
        // The long vowel is the word's own, not the previous word's.
        assert!(holds(&spelled("コノ/ウタ"), "うた"));
        assert!(holds(&spelled("サンジュップン"), "ふん"));
        assert!(holds(&spelled("ツズケタ"), "つづ"));
        assert!(holds(&spelled("イッカイ"), "いち"));
        assert!(holds(&spelled("ニジュッキロ"), "にじゅう"));
        assert!(holds(&spelled("トワカギラナイ"), "とはかぎらない"));
        assert!(!holds(&spelled("キンオ"), "かね"));
        assert_eq!(strip_okurigana("読む", "よむ"), ("読", "よ"));
    }

    #[test]
    fn reads_tanaka_b_lines() {
        let b = "彼(かれ)[01] は 箱[01] に コイン を 何(なん)[04] 枚(まい)[01] か いい(#2820690)[01] 入れる{入れた}";
        let got: Vec<_> = tanaka_readings(b)
            .into_iter()
            .map(|e| (e.word, e.kana))
            .collect();
        assert_eq!(
            got,
            [("彼", "かれ"), ("何", "なん"), ("枚", "まい")]
                .map(|(w, k)| (w.to_owned(), vec![k.to_owned()]))
        );
    }
}
