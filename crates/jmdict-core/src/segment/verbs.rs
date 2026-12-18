//! Verb forms: the ones only the lattice reads, and whether a
//! deinflected form fits its verb.

use deinflect::{Reason, Reasons};
use jmdict_types::{ArchivedMisc, ArchivedPartOfSpeech as P, ArchivedWordEntry};

use super::*;

/// A verb form the deinflection rules don't read (see [`extra_forms`]).
pub(super) struct ExtraForm {
    /// The dictionary form: 知る for 知り.
    pub(super) form: String,
    pub(super) reasons: Reasons,
    /// An ichidan verb's form, else a godan one's: the entry must be that
    /// kind.
    pub(super) ichidan: bool,
}

impl ExtraForm {
    /// Whether `e` is a verb of this form's kind.
    pub(super) fn fits(&self, e: &ArchivedWordEntry) -> bool {
        if self.ichidan {
            ichidan_only(e)
        } else {
            godan_only(e)
        }
    }
}

/// Verb forms the deinflection rules don't read: the ます-stem alone
/// (知り → 知る, 食べ → 食べる), and the negatives ん (泣かん → 泣く) and
/// ねば (書かねば → 書く). Each form is `surface`'s first bytes and a
/// kana: `reach(n)` false skips the forms keeping `n` bytes, which no key
/// starts with.
pub(super) fn extra_forms(surface: &str, reach: impl Fn(usize) -> bool) -> Vec<ExtraForm> {
    let mut out = Vec::new();
    // The u-row kana of an i-row or a-row one: 知り → る, 泣か → く.
    let u_of = |c: char| -> Option<char> {
        Some(match c {
            'い' | 'わ' => 'う',
            'き' | 'か' => 'く',
            'ぎ' | 'が' => 'ぐ',
            'し' | 'さ' => 'す',
            'ち' | 'た' => 'つ',
            'に' | 'な' => 'ぬ',
            'び' | 'ば' => 'ぶ',
            'み' | 'ま' => 'む',
            'り' | 'ら' => 'る',
            _ => return None,
        })
    };
    let a_row = |c: char| {
        matches!(
            c,
            'わ' | 'か' | 'が' | 'さ' | 'た' | 'な' | 'ば' | 'ま' | 'ら'
        )
    };
    let godan = |stem: &str, reasons: Reasons, out: &mut Vec<ExtraForm>| {
        if let Some((i, last)) = stem.char_indices().next_back()
            && let Some(u) = u_of(last)
            && reach(i)
        {
            out.push(ExtraForm {
                form: format!("{}{u}", &stem[..i]),
                reasons,
                ichidan: false,
            });
        }
    };
    let masu = Reasons::of(&[Reason::MasuStem]);
    if surface.chars().next_back().is_some_and(|c| !a_row(c)) {
        godan(surface, masu, &mut out);
    }
    if reach(surface.len()) {
        out.push(ExtraForm {
            form: format!("{surface}る"),
            reasons: masu,
            ichidan: true,
        });
    }
    for (ending, reasons) in [
        ("ん", Reasons::of(&[Reason::Negative])),
        (
            "ねば",
            Reasons::of(&[Reason::Negative, Reason::Conditional]),
        ),
    ] {
        let Some(stem) = surface.strip_suffix(ending).filter(|s| !s.is_empty()) else {
            continue;
        };
        if stem.chars().next_back().is_some_and(a_row) {
            godan(stem, reasons, &mut out);
        }
        if reach(stem.len()) {
            out.push(ExtraForm {
                form: format!("{stem}る"),
                reasons,
                ichidan: true,
            });
        }
    }
    out
}

/// The verbs `head` is the ます-stem of, of the kind it fits: 見 (見る),
/// 遊び (遊ぶ), 迎え (迎える). Not 上 (上る is godan, whose stem would be
/// 上り), nor a kana stem of a verb usually written in kanji (うち, 打つ).
pub fn masu_stem_verbs(head: &str) -> Vec<&'static ArchivedWordEntry> {
    let masu = Reasons::of(&[Reason::MasuStem]);
    let mut out: Vec<&'static ArchivedWordEntry> = Vec::new();
    for extra in extra_forms(head, |_| true) {
        if extra.reasons != masu {
            continue;
        }
        let form = extra.form.as_str();
        for e in crate::lookup(form) {
            let spelled = e.kanji_forms.iter().any(|k| k.text.as_str() == form)
                || e.reading_forms.iter().any(|r| r.text.as_str() == form);
            let kind = extra.fits(e);
            // A kana stem of a verb written in kanji is likelier a word of
            // its own: うち isn't 打つ's, とおり 通る's.
            let kana = form.chars().all(japanese_utils::is_kana);
            let usually_kana = e.senses.iter().any(|s| {
                s.misc
                    .iter()
                    .any(|m| matches!(m, ArchivedMisc::UsuallyKana))
            });
            let written = !kana || e.kanji_forms.is_empty() || usually_kana;
            if spelled && kind && written && !out.iter().any(|x| std::ptr::eq(*x, e)) {
                out.push(e);
            }
        }
    }
    out
}

/// Whether `e`, read as `class`, may stand conjugated as `surface` from
/// `base`: a deinflected form only counts for a word that conjugates, so
/// があ|る can't be a noun があ conjugated; and a godan verb only in its
/// own row, so はない isn't 張る (whose negative is はらない), which the
/// ichidan rule ない → る would make it.
pub(super) fn conjugates(
    class: Class,
    e: &ArchivedWordEntry,
    reasons: Reasons,
    base: &str,
    surface: &str,
) -> bool {
    // Verbs of state have no potential: 違えた is 違える, not 違う's.
    const NO_POTENTIAL: [&str; 12] = [
        "違う",
        "ちがう",
        "分かる",
        "わかる",
        "要る",
        "ある",
        "有る",
        "在る",
        "できる",
        "出来る",
        "見える",
        "聞こえる",
    ];
    if reasons.contains(Reason::Potential) && NO_POTENTIAL.contains(&base) {
        return false;
    }
    // てくれた is て + くれる "give": 来る's potential is これる, こられる,
    // not the godan-looking くれる (与えてくれた isn't 与えてくる's).
    if reasons.contains_all(Reasons::of(&[Reason::Potential, Reason::TeKuru]))
        && (surface.contains("てくれ") || surface.contains("でくれ"))
    {
        return false;
    }
    // A verb's imperative doesn't take する: おかけした is お|かけ|した,
    // not 掻く's かけ + した. (勉強しろ, a noun's する in the imperative, is
    // the noun branch below.)
    if class == Class::Verb
        && reasons.contains_all(Reasons::of(&[Reason::SuruStem, Reason::Imperative]))
    {
        return false;
    }
    match class {
        // An auxiliary that is a verb too (成る) in its own row: なよ isn't
        // なる's.
        Class::Verb | Class::Auxiliary => verb_fits(e, base, surface, reasons),
        Class::Adjective | Class::Expression => true,
        // 勉強して → 勉強, a noun taking する.
        Class::Noun | Class::NaAdjective => {
            reasons.contains(Reason::SuruStem)
                && e.senses.iter().any(|s| {
                    s.pos
                        .iter()
                        .any(|p| matches!(p, P::VerbSuru | P::VerbSuruS))
                })
        }
        _ => false,
    }
}

/// Whether `surface` can be the verb `e` conjugated from `base`. A verb
/// that is godan and nothing else must go on from its stem (`base` less
/// its last kana) with a kana of its row; one that is ichidan and nothing
/// else never with っ or り (はめった isn't はめる's past: はめた is), nor
/// ん but in its ん negative (食べん).
pub(super) fn verb_fits(
    e: &ArchivedWordEntry,
    base: &str,
    surface: &str,
    reasons: Reasons,
) -> bool {
    let mut rows = Vec::new();
    let mut ichidan = false;
    for p in e.senses.iter().flat_map(|s| s.pos.iter()) {
        match godan_row(p) {
            Some(row) => rows.push(row),
            None if matches!(p, P::VerbIchidan | P::VerbIchidanS) => ichidan = true,
            // Another verb type (する, くる…): no check.
            None if p.class() == Some(Class::Verb) => return true,
            None => {}
        }
    }
    if rows.is_empty() == !ichidan {
        // Not a verb, or both godan and ichidan: no check.
        return true;
    }
    let Some((last, _)) = base.char_indices().next_back() else {
        return true;
    };
    let stem = &base[..last];
    let Some(next) = surface.strip_prefix(stem).and_then(|r| r.chars().next()) else {
        // Spelled apart from its base (ある → ない), or nothing after the
        // stem: nothing to check.
        return true;
    };
    if ichidan {
        return match next {
            'っ' | 'り' => false,
            'ん' => reasons == Reasons::of(&[Reason::Negative]),
            _ => true,
        };
    }
    rows.iter().any(|row| row.contains(next))
}
