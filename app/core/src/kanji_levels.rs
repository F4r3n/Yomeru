//! Kanji by JLPT level, N5 to N1. KANJIDIC only has the pre-2010 four
//! levels, so the current ones come from `data/kanji-jlpt.tsv`, embedded.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::grammar::Jlpt;

const TSV: &str = include_str!("../../../data/kanji-jlpt.tsv");

pub const LEVELS: [Jlpt; 5] = [Jlpt::N5, Jlpt::N4, Jlpt::N3, Jlpt::N2, Jlpt::N1];

struct Levels {
    /// Each level's kanji in the file's order (most frequent first).
    kanji: HashMap<Jlpt, Vec<char>>,
    level: HashMap<char, Jlpt>,
}

fn levels() -> &'static Levels {
    static LEVELS_CELL: OnceLock<Levels> = OnceLock::new();
    LEVELS_CELL.get_or_init(|| {
        let mut out = Levels {
            kanji: HashMap::new(),
            level: HashMap::new(),
        };
        for line in TSV.lines().filter(|l| !l.starts_with('#')) {
            let Some((k, n)) = line.split_once('\t') else {
                continue;
            };
            let mut chars = k.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                continue;
            };
            let level = match n.trim() {
                "5" => Jlpt::N5,
                "4" => Jlpt::N4,
                "3" => Jlpt::N3,
                "2" => Jlpt::N2,
                "1" => Jlpt::N1,
                _ => continue,
            };
            out.kanji.entry(level).or_default().push(c);
            out.level.insert(c, level);
        }
        out
    })
}

/// The kanji of `level`, most frequent first.
pub fn kanji_at(level: Jlpt) -> &'static [char] {
    levels().kanji.get(&level).map_or(&[], Vec::as_slice)
}

/// The JLPT level that introduces `kanji`, if any.
pub fn level_of(kanji: char) -> Option<Jlpt> {
    levels().level.get(&kanji).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_level_has_waller_counts() {
        let counts: Vec<usize> = LEVELS.iter().map(|&l| kanji_at(l).len()).collect();
        assert_eq!(counts, [79, 166, 367, 367, 1232]);
    }

    #[test]
    fn levels_of_common_kanji() {
        assert_eq!(level_of('日'), Some(Jlpt::N5));
        assert_eq!(level_of('漢'), Some(Jlpt::N4));
        assert_eq!(level_of('a'), None);
    }
}
