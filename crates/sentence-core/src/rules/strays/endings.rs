//! The ending of a conjugated word no match shows: ます of 散歩しませんか,
//! ている of 読んでる, たい of すみたい. The dictionary returns only the
//! longest point at a place (ませんか), and a longer point (にかかっている)
//! holds these forms whole.

use super::around::Around;
use crate::*;

/// A form a conjugated word holds, and the point it shows.
struct Ending {
    reason: Reason,
    point: PointId,
    /// How it is written, the first found winning.
    spelled: &'static [&'static str],
    /// `spelled` are the helper verb's stems, and the match goes on to the
    /// word's end: てみ is the てみたい of 食べさせてみたい.
    to_end: bool,
}

const ENDINGS: [Ending; 8] = [
    Ending {
        reason: Reason::Polite,
        point: PointId::Masu,
        spelled: &["ませんでした", "ません", "ました", "ます"],
        to_end: false,
    },
    Ending {
        reason: Reason::Progressive,
        point: PointId::TeIru,
        spelled: &[
            "ていた",
            "でいた",
            "ている",
            "でいる",
            "ていま",
            "でいま",
            "ていな",
            "でいな",
            "てた",
            "でた",
            "てる",
            "でる",
            "てい",
            "でい",
            "てなかった",
            "でなかった",
            "てない",
            "でない",
            "てま",
            "でま",
            "とった",
            "どった",
            "とって",
            "どって",
            "とる",
            "どる",
            "とり",
            "どり",
            "とら",
            "どら",
        ],
        to_end: false,
    },
    Ending {
        reason: Reason::Desiderative,
        point: PointId::Tai,
        spelled: &["たかった", "たくない", "たくて", "たい", "たく"],
        to_end: false,
    },
    Ending {
        reason: Reason::TeIku,
        point: PointId::TeIku,
        spelled: &[
            "ていっ",
            "ていき",
            "ていく",
            "ていか",
            "ていけ",
            "ていこ",
            "て行",
            "でいっ",
            "でいき",
            "でいく",
            "でいか",
            "でいけ",
            "でいこ",
            "で行",
        ],
        to_end: true,
    },
    Ending {
        reason: Reason::TeKuru,
        point: PointId::TeKuru,
        spelled: &[
            "てき", "てく", "てこ", "て来", "でき", "でく", "でこ", "で来",
        ],
        to_end: true,
    },
    Ending {
        reason: Reason::Completion,
        point: PointId::TeShimau,
        spelled: &["てしま", "でしま", "ちゃ", "じゃ", "ちま", "じま"],
        to_end: true,
    },
    Ending {
        reason: Reason::TryDoing,
        point: PointId::TeMiru,
        spelled: &["てみ", "でみ"],
        to_end: true,
    },
    Ending {
        reason: Reason::TeOku,
        point: PointId::TeOku,
        spelled: &[
            "てお", "でお", "とい", "とく", "とか", "とこ", "どい", "どく",
        ],
        to_end: true,
    },
];

impl Around<'_> {
    /// Adds to `added` the endings of the words no point of `grammar` or
    /// `added` shows, and される's passive.
    pub(super) fn hidden_endings(&self, grammar: &[GrammarMatch], added: &mut Vec<GrammarMatch>) {
        let shown = |added: &[GrammarMatch], at: usize, id: PointId| {
            grammar
                .iter()
                .chain(added)
                .any(|m| m.start <= at && at < m.end() && m.entries.iter().any(|e| kin(id, e.id)))
        };
        for w in self.text.words {
            // する's passive written apart from its noun (創設|され,
            // 立件は|されなかった): される is the passive.
            if w.base == "される"
                && self.text.slice(w.start, w.start + 2) == Some("され")
                && !shown(added, w.start, PointId::Passive)
                && let Some(e) = self.entry(PointId::Passive)
            {
                added.push(GrammarMatch::new(w.start, 2, vec![e], MatchKind::Text));
            }
            for form in &ENDINGS {
                let Some((start, len, id)) = ending_in(self.text, w, form) else {
                    continue;
                };
                if !shown(added, start, id)
                    && let Some(e) = self.entry(id)
                {
                    added.push(GrammarMatch::new(start, len, vec![e], MatchKind::Text));
                }
            }
        }
    }
}

/// Where the ending of `form` lies in `w`, as `(start, len)`,
/// and the point it shows: ていた and western とる have points of their own.
fn ending_in(text: &Text<'_>, w: &Word, form: &Ending) -> Option<(usize, usize, PointId)> {
    let (reason, id) = (form.reason, form.point);
    // ていった is ていく's: no ている in it.
    if !w.reasons.contains(reason)
        || (reason == Reason::Progressive && w.reasons.contains(Reason::TeIku))
    {
        return None;
    }
    let spelled = text.word(w);
    let (byte, ending) = form
        .spelled
        .iter()
        .find_map(|e| spelled.rfind(e).map(|b| (b, *e)))?;
    let start = w.start + spelled.get(..byte)?.chars().count();
    // The とっ of とっちゃってた is the verb's own.
    if ending.starts_with(['と', 'ど']) && reason == Reason::Progressive && start < w.start + w.stem
    {
        return None;
    }
    if form.to_end {
        return Some((start, w.end() - start, id));
    }
    let len = ending.chars().count();
    // てい of たどっていった is ていく's.
    if reason == Reason::Progressive
        && len == 2
        && text
            .chars
            .get(start + len)
            .is_some_and(|c| "っくきけこ".contains(*c))
    {
        return None;
    }
    let id = if id == PointId::TeIru && ending.starts_with(['と', 'ど']) {
        PointId::TeToru
    } else if id == PointId::TeIru && w.reasons.contains(Reason::Past) && ending.contains('た') {
        PointId::TeIta
    } else {
        id
    };
    Some((start, len, id))
}

/// Whether the point `other` shows the ending of `id`'s form.
fn kin(id: PointId, other: PointId) -> bool {
    match id {
        PointId::Masu => matches!(other, PointId::Masu | PointId::Mashou),
        PointId::TeIru | PointId::TeIta => matches!(other, PointId::TeIru | PointId::TeIta),
        _ => other == id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A word of `sentence` from `start`, `len` chars, with `reasons`.
    fn word(start: usize, len: usize, reasons: &[Reason]) -> Word {
        Word {
            start,
            len,
            entry: None,
            base: String::new(),
            reasons: Reasons::of(reasons),
            class: Class::Verb,
            stem: 0,
            attach: 0,
            phrase: false,
        }
    }

    fn ending(sentence: &str, w: &Word, form: usize) -> Option<(usize, usize, PointId)> {
        let text = Text::new(sentence, &[]);
        ending_in(&text, w, &ENDINGS[form])
    }

    #[test]
    fn a_passives_te_shimau_is_an_ending() {
        let form = ENDINGS
            .iter()
            .position(|e| e.reason == Reason::Completion)
            .unwrap();
        let w = word(0, 7, &[Reason::Passive, Reason::Completion]);
        assert_eq!(
            ending("殴られてしまう", &w, form),
            Some((3, 4, PointId::TeShimau))
        );
        let w = word(0, 4, &[Reason::Passive]);
        assert_eq!(ending("殴られる", &w, form), None);
    }

    #[test]
    fn a_helper_goes_on_to_the_words_end() {
        let form = |r: Reason| ENDINGS.iter().position(|e| e.reason == r).unwrap();
        // てみたい, not てみた.
        let w = word(0, 8, &[Reason::Causative, Reason::TryDoing]);
        assert_eq!(
            ending("食べさせてみたい", &w, form(Reason::TryDoing)),
            Some((4, 4, PointId::TeMiru))
        );
        let w = word(0, 5, &[Reason::Progressive, Reason::Negative]);
        assert_eq!(
            ending("読んでない", &w, form(Reason::Progressive)),
            Some((2, 3, PointId::TeIru))
        );
    }

    #[test]
    fn the_verbs_own_toru_is_not_western() {
        let polite = [Reason::Progressive, Reason::Polite];
        let w = |sentence: &str, stem, reasons: &[Reason]| Word {
            stem,
            ..word(0, sentence.chars().count(), reasons)
        };
        for (sentence, stem, found) in [
            ("もどってます", 2, Some((3, 2, PointId::TeIru))),
            ("とらえてます", 3, Some((3, 2, PointId::TeIru))),
            ("もどっとる", 2, Some((3, 2, PointId::TeToru))),
        ] {
            assert_eq!(ending(sentence, &w(sentence, stem, &polite), 1), found);
        }
        // とって of とって, with no ending spelled after it.
        assert_eq!(ending("とって", &w("とって", 1, &polite), 1), None);
    }

    #[test]
    fn the_ending_is_found_from_the_words_end() {
        let w = word(1, 4, &[Reason::Polite]);
        assert_eq!(ending("本食べます", &w, 0), Some((3, 2, PointId::Masu)));
        let w = word(0, 5, &[Reason::Polite, Reason::Negative]);
        assert_eq!(ending("食べません", &w, 0), Some((2, 3, PointId::Masu)));
        // Not the word's form, or not spelled.
        assert_eq!(ending("食べます", &word(0, 4, &[]), 0), None);
        assert_eq!(ending("食べる", &word(0, 3, &[Reason::Polite]), 0), None);
    }

    #[test]
    fn te_ita_is_its_own_point() {
        let w = word(0, 4, &[Reason::Progressive, Reason::Past]);
        assert_eq!(ending("読んでた", &w, 1), Some((2, 2, PointId::TeIta)));
        assert_eq!(
            ending(
                "読んどった",
                &word(0, 5, &[Reason::Progressive, Reason::Past]),
                1
            ),
            Some((2, 3, PointId::TeToru))
        );
        let w = word(0, 4, &[Reason::Progressive]);
        assert_eq!(ending("読んでる", &w, 1), Some((2, 2, PointId::TeIru)));
    }

    #[test]
    fn te_iku_holds_no_te_iru() {
        let w = word(0, 6, &[Reason::Progressive, Reason::TeIku]);
        assert_eq!(ending("食べていった", &w, 1), None);
        // てい before っ is ていく's, even without its form.
        let w = word(0, 4, &[Reason::Progressive]);
        assert_eq!(ending("食べていっ", &w, 1), None);
    }

    #[test]
    fn kin_points_show_each_others_ending() {
        assert!(kin(PointId::Masu, PointId::Mashou));
        assert!(kin(PointId::TeIta, PointId::TeIru) && kin(PointId::TeIru, PointId::TeIta));
        assert!(kin(PointId::Tai, PointId::Tai) && !kin(PointId::Tai, PointId::Masu));
    }
}
