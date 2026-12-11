//! Kanji groups for the coverage view: the jōyō kanji by school grade, the
//! name kanji, and the kanji most frequent in everyday Japanese in bands. From
//! `data/kanji-groups.tsv` (generated from KANJIDIC by
//! `cargo xtask build-kanjidic`), embedded.

use std::collections::HashMap;
use std::sync::OnceLock;

const TSV: &str = include_str!("../../../data/kanji-groups.tsv");

/// Kanji per frequency band; the remainder joins the last band.
pub const BAND_SIZE: usize = 500;

/// When a jōyō kanji is taught (a primary school year, or secondary school),
/// or [`Grade::Name`] for the name kanji.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grade {
    G1,
    G2,
    G3,
    G4,
    G5,
    G6,
    Secondary,
    /// Name kanji (jinmeiyō): allowed in personal names, not jōyō.
    Name,
}

impl Grade {
    /// Every grade, in teaching order; `grade as usize` indexes it.
    pub const ALL: [Grade; 8] = [
        Self::G1,
        Self::G2,
        Self::G3,
        Self::G4,
        Self::G5,
        Self::G6,
        Self::Secondary,
        Self::Name,
    ];

    /// Short label for tabs: "G1"…"G6", "Sec.", "Names".
    pub const fn short(self) -> &'static str {
        match self {
            Self::G1 => "G1",
            Self::G2 => "G2",
            Self::G3 => "G3",
            Self::G4 => "G4",
            Self::G5 => "G5",
            Self::G6 => "G6",
            Self::Secondary => "Sec.",
            Self::Name => "Names",
        }
    }

    /// Full label: "Grade 1"…"Grade 6", "Secondary school", "Name kanji".
    pub const fn label(self) -> &'static str {
        match self {
            Self::G1 => "Grade 1",
            Self::G2 => "Grade 2",
            Self::G3 => "Grade 3",
            Self::G4 => "Grade 4",
            Self::G5 => "Grade 5",
            Self::G6 => "Grade 6",
            Self::Secondary => "Secondary school",
            Self::Name => "Name kanji",
        }
    }

    /// KANJIDIC's grade number: 1–6, 8 for secondary school, 9 for names.
    fn from_kanjidic(n: &str) -> Option<Self> {
        Some(match n {
            "1" => Self::G1,
            "2" => Self::G2,
            "3" => Self::G3,
            "4" => Self::G4,
            "5" => Self::G5,
            "6" => Self::G6,
            "8" => Self::Secondary,
            "9" => Self::Name,
            _ => return None,
        })
    }
}

struct Groups {
    /// Each grade's kanji, indexed like [`Grade::ALL`], most frequent first.
    kanji: [Vec<char>; Grade::ALL.len()],
    grade: HashMap<char, Grade>,
    /// Every ranked kanji, most frequent first.
    by_rank: Vec<char>,
}

/// One line's kanji, grade and rank. `None` for a malformed line.
fn parse_line(line: &str) -> Option<(char, Option<Grade>, Option<u16>)> {
    let mut cols = line.split('\t');
    let mut chars = cols.next()?.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let grade = Grade::from_kanjidic(cols.next()?.trim());
    let rank = cols.next().and_then(|r| r.trim().parse().ok());
    Some((c, grade, rank))
}

fn groups() -> &'static Groups {
    static GROUPS: OnceLock<Groups> = OnceLock::new();
    GROUPS.get_or_init(|| {
        let mut out = Groups {
            kanji: Default::default(),
            grade: HashMap::new(),
            by_rank: Vec::new(),
        };
        let mut ranked = Vec::new();
        for (c, grade, rank) in TSV
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(parse_line)
        {
            if let Some(g) = grade {
                if let Some(v) = out.kanji.get_mut(g as usize) {
                    v.push(c);
                }
                out.grade.insert(c, g);
            }
            if let Some(r) = rank {
                ranked.push((r, c));
            }
        }
        ranked.sort_unstable();
        out.by_rank = ranked.into_iter().map(|(_, c)| c).collect();
        out
    })
}

/// The kanji of `grade`, most frequent first.
pub fn kanji_at(grade: Grade) -> &'static [char] {
    groups()
        .kanji
        .get(grade as usize)
        .map_or(&[], Vec::as_slice)
}

/// The grade `kanji` is taught in, or [`Grade::Name`]; `None` for any
/// other kanji.
pub fn grade_of(kanji: char) -> Option<Grade> {
    groups().grade.get(&kanji).copied()
}

/// How many frequency bands there are.
pub fn band_count() -> usize {
    (groups().by_rank.len() / BAND_SIZE).max(1)
}

/// Band `i`'s kanji, most frequent first, with the 1-based rank of its
/// first one. The last band also takes the remainder.
pub fn band(i: usize) -> (usize, &'static [char]) {
    let all = groups().by_rank.as_slice();
    let start = (i * BAND_SIZE).min(all.len());
    let end = if i + 1 >= band_count() {
        all.len()
    } else {
        (start + BAND_SIZE).min(all.len())
    };
    (start + 1, all.get(start..end).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_joyo_kanji_by_grade_then_names() {
        let counts: Vec<usize> = Grade::ALL.iter().map(|&g| kanji_at(g).len()).collect();
        assert_eq!(counts, [80, 160, 200, 202, 193, 191, 1110, 651]);
    }

    #[test]
    fn grades_of_kanji() {
        assert_eq!(grade_of('日'), Some(Grade::G1));
        assert_eq!(grade_of('分'), Some(Grade::G2));
        assert_eq!(grade_of('誰'), Some(Grade::Secondary));
        assert_eq!(grade_of('彦'), Some(Grade::Name));
        assert_eq!(grade_of('亞'), None);
        assert_eq!(grade_of('嘘'), None);
    }

    #[test]
    fn frequency_bands_cover_every_ranked_kanji() {
        assert_eq!(band_count(), 5);
        let (first, top) = band(0);
        assert_eq!((first, top.len(), top.first()), (1, BAND_SIZE, Some(&'彼')));
        let total: usize = (0..band_count()).map(|i| band(i).1.len()).sum();
        assert_eq!(total, 2500);
        assert_eq!(band(4).0, 2001);
    }
}
