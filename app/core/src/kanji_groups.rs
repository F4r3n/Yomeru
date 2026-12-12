//! Kanji groups for the coverage view: the jōyō kanji by school grade, the
//! name kanji, and the kanji most frequent in everyday Japanese in bands. From
//! `data/kanji-groups.tsv` (generated from KANJIDIC by
//! `cargo xtask build-kanjidic`), turned into tables by `build.rs`, which
//! fails the build on a malformed line.

// KANJI_G1…KANJI_NAME, GRADE_OF (sorted by kanji) and BY_RANK.
include!(concat!(env!("OUT_DIR"), "/kanji_groups.rs"));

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
}

/// The kanji of `grade`, most frequent first.
pub fn kanji_at(grade: Grade) -> &'static [char] {
    match grade {
        Grade::G1 => KANJI_G1,
        Grade::G2 => KANJI_G2,
        Grade::G3 => KANJI_G3,
        Grade::G4 => KANJI_G4,
        Grade::G5 => KANJI_G5,
        Grade::G6 => KANJI_G6,
        Grade::Secondary => KANJI_SECONDARY,
        Grade::Name => KANJI_NAME,
    }
}

/// The grade `kanji` is taught in, or [`Grade::Name`]; `None` for any
/// other kanji.
pub fn grade_of(kanji: char) -> Option<Grade> {
    let i = GRADE_OF.binary_search_by_key(&kanji, |&(c, _)| c).ok()?;
    GRADE_OF.get(i).map(|&(_, g)| g)
}

/// How many frequency bands there are.
pub fn band_count() -> usize {
    (BY_RANK.len() / BAND_SIZE).max(1)
}

/// Band `i`'s kanji, most frequent first, with the 1-based rank of its
/// first one. The last band also takes the remainder.
pub fn band(i: usize) -> (usize, &'static [char]) {
    let all = BY_RANK;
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
