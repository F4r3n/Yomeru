//! What the lattice reads off an entry: its classes, its kind of verb.

use jmdict_types::{ArchivedPartOfSpeech as P, ArchivedWordEntry};

use super::*;

/// Whether `e` is a noun taking する (勉強, 散歩): `vs` on a sense.
pub fn takes_suru(e: &ArchivedWordEntry) -> bool {
    e.senses
        .iter()
        .flat_map(|s| s.pos.iter())
        .any(|p| matches!(p, P::VerbSuru))
}

/// Whether `e`'s first sense is a な adjective (上手, 静か; not 冒険 or 罪,
/// whose な use comes later).
pub fn na_adjective_first(e: &ArchivedWordEntry) -> bool {
    e.senses
        .first()
        .is_some_and(|s| s.pos.iter().any(|p| matches!(p, P::AdjectiveNa)))
}

/// Whether `e` is a transitive verb (`vt` on a sense): 片づける, not 片づく.
pub fn transitive(e: &ArchivedWordEntry) -> bool {
    e.senses
        .iter()
        .flat_map(|s| s.pos.iter())
        .any(|p| matches!(p, P::VerbTransitive))
}

/// Whether `e` is an ichidan verb and no other kind of verb.
pub(super) fn ichidan_only(e: &ArchivedWordEntry) -> bool {
    let mut ichidan = false;
    for p in e.senses.iter().flat_map(|s| s.pos.iter()) {
        if matches!(p, P::VerbIchidan | P::VerbIchidanS) {
            ichidan = true;
        } else if p.class() == Some(Class::Verb) {
            return false;
        }
    }
    ichidan
}

/// Whether `e` is a godan verb and no other kind.
pub(super) fn godan_only(e: &ArchivedWordEntry) -> bool {
    let mut godan = false;
    for p in e.senses.iter().flat_map(|s| s.pos.iter()) {
        if godan_row(p).is_some() {
            godan = true;
        } else if p.class() == Some(Class::Verb) {
            return false;
        }
    }
    godan
}

/// The classes of `e`'s senses, worked out when `jmdict.bin` was built.
pub fn classes(e: &ArchivedWordEntry) -> ClassSet {
    ClassSet::from_bits(e.classes.to_native())
}

/// The kana a godan verb's stem goes on with, by the verb's type; `None`
/// for a type that isn't godan or isn't checked.
pub(super) fn godan_row(p: &P) -> Option<&'static str> {
    Some(match p {
        P::VerbGodanU | P::VerbGodanUS => "わいうえおっ",
        P::VerbGodanKu => "かきくけこい",
        P::VerbGodanKuS => "かきくけこっ",
        P::VerbGodanGu => "がぎぐげごい",
        P::VerbGodanSu => "さしすせそ",
        P::VerbGodanTsu => "たちつてとっ",
        P::VerbGodanNu => "なにぬねのん",
        P::VerbGodanBu => "ばびぶべぼん",
        P::VerbGodanMu => "まみむめもん",
        P::VerbGodanRu | P::VerbGodanRuIrr => "らりるれろっ",
        _ => return None,
    })
}

pub(super) fn form_is_reading(e: &ArchivedWordEntry, form: &str) -> bool {
    e.reading_forms.iter().any(|r| r.text.as_str() == form)
        && !e.kanji_forms.iter().any(|k| k.text.as_str() == form)
}
