//! The ending of a conjugated word no match shows: ます of 散歩しませんか,
//! ている of 読んでる, たい of すみたい. The dictionary returns only the
//! longest point at a place (ませんか), and a longer point (にかかっている)
//! holds these forms whole.

use super::around::Around;
use crate::*;

/// Each form, its point and its endings as written, longest first.
const ENDINGS: [(Reason, PointId, &[&str]); 8] = [
    (
        Reason::Polite,
        PointId::Masu,
        &["ませんでした", "ません", "ました", "ます"],
    ),
    (
        Reason::Progressive,
        PointId::TeIru,
        &[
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
        ],
    ),
    (
        Reason::Desiderative,
        PointId::Tai,
        &["たかった", "たくない", "たくて", "たい", "たく"],
    ),
    (
        Reason::TeIku,
        PointId::TeIku,
        &[
            "ていっ",
            "て行っ",
            "ていき",
            "て行き",
            "ていく",
            "て行く",
            "ていか",
            "ていけ",
            "でいっ",
            "で行っ",
            "でいき",
            "で行き",
            "でいく",
            "で行く",
            "でいか",
            "でいけ",
        ],
    ),
    (
        Reason::TeKuru,
        PointId::TeKuru,
        &[
            "てきた",
            "て来た",
            "てくる",
            "て来る",
            "てきて",
            "て来て",
            "てきま",
            "て来ま",
            "てこな",
            "て来な",
            "できた",
            "で来た",
            "でくる",
            "で来る",
            "できて",
            "で来て",
            "できま",
            "で来ま",
            "でこな",
            "で来な",
        ],
    ),
    (
        Reason::Completion,
        PointId::TeShimau,
        &[
            "てしまった",
            "でしまった",
            "てしまう",
            "でしまう",
            "てしまい",
            "でしまい",
            "てしまっ",
            "でしまっ",
            "ちゃった",
            "じゃった",
            "ちゃう",
            "じゃう",
            "ちゃっ",
            "じゃっ",
        ],
    ),
    (
        Reason::TryDoing,
        PointId::TeMiru,
        &["てみた", "でみた", "てみる", "でみる", "てみて", "でみて"],
    ),
    (
        Reason::TeOku,
        PointId::TeOku,
        &[
            "ておいた",
            "でおいた",
            "ておく",
            "でおく",
            "ておき",
            "でおき",
            "ておい",
            "でおい",
        ],
    ),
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
        for w in self.words {
            // する's passive written apart from its noun (創設|され,
            // 立件は|されなかった): される is the passive.
            if w.base == "される"
                && self.text.slice(w.start, w.start + 2) == Some("され")
                && !shown(added, w.start, PointId::Passive)
                && let Some(e) = self.entry(PointId::Passive)
            {
                added.push(GrammarMatch::new(w.start, 2, vec![e], MatchKind::Text));
            }
            for &(reason, id, endings) in &ENDINGS {
                let Some((start, len, id)) = ending_in(self.text, w, reason, id, endings) else {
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

/// Where the ending of the form `reason` lies in `w`, as `(start, len)`,
/// and the point it shows: ていた is ていた's own point.
fn ending_in(
    text: &Text<'_>,
    w: &Word,
    reason: Reason,
    id: PointId,
    endings: &[&str],
) -> Option<(usize, usize, PointId)> {
    // ていった is ていく's: no ている in it.
    if !w.reasons.contains(reason)
        || (reason == Reason::Progressive && w.reasons.contains(Reason::TeIku))
    {
        return None;
    }
    let spelled = text.word(w);
    let (byte, ending) = endings
        .iter()
        .find_map(|e| spelled.rfind(e).map(|b| (b, *e)))?;
    let start = w.start + spelled.get(..byte)?.chars().count();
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
    let id = if id == PointId::TeIru && w.reasons.contains(Reason::Past) && ending.contains('た') {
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
        let (reason, id, endings) = ENDINGS[form];
        ending_in(&text, w, reason, id, endings)
    }

    #[test]
    fn a_passives_te_shimau_is_an_ending() {
        let form = ENDINGS
            .iter()
            .position(|(r, ..)| *r == Reason::Completion)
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
