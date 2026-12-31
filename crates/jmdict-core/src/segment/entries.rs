//! What the lattice reads off an entry: its classes, its kind of verb.

use jmdict_types::{ArchivedMisc, ArchivedPartOfSpeech as P, ArchivedWordEntry};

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

/// Whether `e` is first an adverb that takes と: ゆっくり, 堂々, バタン.
pub fn to_adverb(e: &ArchivedWordEntry) -> bool {
    e.senses
        .first()
        .is_some_and(|s| s.pos.iter().any(|p| matches!(p, P::AdverbTo)))
}

/// Whether `e` is a transitive verb (`vt` on a sense): 片づける, not 片づく.
pub fn transitive(e: &ArchivedWordEntry) -> bool {
    e.senses
        .iter()
        .flat_map(|s| s.pos.iter())
        .any(|p| matches!(p, P::VerbTransitive))
}

/// The kinds of verb an entry's senses are; more than one for a few, like
/// 愛す, godan and an old する verb.
#[derive(Clone, Copy, Default)]
pub(super) struct VerbKind {
    pub(super) godan: bool,
    pub(super) ichidan: bool,
    /// Another kind of verb: する, くる….
    pub(super) other: bool,
}

pub(super) fn verb_kind(e: &ArchivedWordEntry) -> VerbKind {
    let mut kind = VerbKind::default();
    for p in e.senses.iter().flat_map(|s| s.pos.iter()) {
        if godan_row(p).is_some() {
            kind.godan = true;
        } else if matches!(p, P::VerbIchidan | P::VerbIchidanS) {
            kind.ichidan = true;
        } else if p.class() == Some(Class::Verb) {
            kind.other = true;
        }
    }
    kind
}

/// Whether `e` is an ichidan verb and no other kind of verb.
pub(super) fn ichidan_only(e: &ArchivedWordEntry) -> bool {
    let kind = verb_kind(e);
    kind.ichidan && !kind.godan && !kind.other
}

/// Whether `e` is a godan verb and no other kind.
pub(super) fn godan_only(e: &ArchivedWordEntry) -> bool {
    let kind = verb_kind(e);
    kind.godan && !kind.ichidan && !kind.other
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
        // なさい, ください.
        P::VerbGodanAru => "らりるれろっい",
        _ => return None,
    })
}

/// Words as often in kana that JMdict doesn't mark so, unlike their kin
/// (大した is `uk`): たいして would tie with 鯛 "sea bream" + して.
const KANA_UNMARKED: [&str; 1] = ["大して"];

/// Whether `e` is usually written in kana (`uk` on a sense, or
/// [`KANA_UNMARKED`]). Not for a field's term (the Noh シテ of 仕手): the word isn't kana in everyday
/// writing for it.
pub(super) fn usually_kana(e: &ArchivedWordEntry) -> bool {
    e.senses.iter().any(|s| {
        s.fields.is_empty()
            && s.misc
                .iter()
                .any(|m| matches!(m, ArchivedMisc::UsuallyKana))
    }) || KANA_UNMARKED.iter().any(|k| kanji_form(e, k))
}

/// Whether `form` is one of `e`'s kanji spellings.
pub(super) fn kanji_form(e: &ArchivedWordEntry, form: &str) -> bool {
    e.kanji_forms.iter().any(|k| k.text.as_str() == form)
}

/// Whether `form` is one of `e`'s readings.
pub(super) fn reading_form(e: &ArchivedWordEntry, form: &str) -> bool {
    e.reading_forms.iter().any(|r| r.text.as_str() == form)
}

/// Whether `form` is one of `e`'s spellings, kanji or kana.
pub(super) fn spelled(e: &ArchivedWordEntry, form: &str) -> bool {
    kanji_form(e, form) || reading_form(e, form)
}

/// Whether `form` is a reading of `e` and none of its kanji spellings.
pub(super) fn form_is_reading(e: &ArchivedWordEntry, form: &str) -> bool {
    reading_form(e, form) && !kanji_form(e, form)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verbs_kind_is_read_off_its_senses() {
        let drink = test_entry("飲む");
        let eat = test_entry("食べる");
        assert!(godan_only(drink) && !ichidan_only(drink));
        assert!(ichidan_only(eat) && !godan_only(eat));
        // する is another kind; a noun is no verb.
        let study = verb_kind(test_entry("勉強する"));
        assert!(study.other && !study.godan && !study.ichidan);
        let book = test_entry("本");
        assert!(!godan_only(book) && !ichidan_only(book));
    }

    #[test]
    fn a_form_is_a_kanji_spelling_or_a_reading() {
        let book = test_entry("本");
        assert!(kanji_form(book, "本") && !kanji_form(book, "ほん"));
        assert!(reading_form(book, "ほん") && !reading_form(book, "本"));
        assert!(spelled(book, "本") && spelled(book, "ほん") && !spelled(book, "ぼん"));
        assert!(form_is_reading(book, "ほん") && !form_is_reading(book, "本"));
    }

    #[test]
    fn suru_and_classes() {
        assert!(takes_suru(test_entry("破滅")) && !takes_suru(test_entry("本")));
        assert!(classes(test_entry("本")).contains(Class::Noun));
        // The fixture tags no sense `uk`.
        assert!(!usually_kana(test_entry("本")));
        assert!(usually_kana(test_entry("大して")));
    }
}
