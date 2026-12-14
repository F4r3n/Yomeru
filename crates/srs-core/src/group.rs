//! Weight groups: card types that remember differently, so each can get its
//! own fitted FSRS weights.

use std::collections::BTreeMap;

use crate::fsrs::valid_weights;

/// A set of cards sharing one FSRS weight set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WeightGroup {
    WordRecognition,
    WordRecall,
    KanjiMeaning,
    KanjiWriting,
    /// Both directions: too few grammar cards to split.
    Grammar,
}

impl WeightGroup {
    pub const ALL: [Self; 5] = [
        Self::WordRecognition,
        Self::WordRecall,
        Self::KanjiMeaning,
        Self::KanjiWriting,
        Self::Grammar,
    ];

    /// The key the group's weights are stored and synced under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WordRecognition => "word_recognition",
            Self::WordRecall => "word_recall",
            Self::KanjiMeaning => "kanji_meaning",
            Self::KanjiWriting => "kanji_writing",
            Self::Grammar => "grammar",
        }
    }

    /// The group's name in the UI.
    pub fn label(self) -> &'static str {
        match self {
            Self::WordRecognition => "word recognition",
            Self::WordRecall => "word recall",
            Self::KanjiMeaning => "kanji meaning",
            Self::KanjiWriting => "kanji writing",
            Self::Grammar => "grammar",
        }
    }

    /// The group of a card id, `"<kind>:<item>:<direction>"`, or `None` for a
    /// kind or direction this build doesn't know.
    pub fn of_card_id(id: &str) -> Option<Self> {
        let (kind, rest) = id.split_once(':')?;
        let (_, direction) = rest.rsplit_once(':')?;
        Some(match (kind, direction) {
            ("word", "recognition") => Self::WordRecognition,
            ("word", "recall") => Self::WordRecall,
            ("kanji", "meaning") => Self::KanjiMeaning,
            ("kanji", "writing") => Self::KanjiWriting,
            ("grammar", _) => Self::Grammar,
            _ => return None,
        })
    }
}

/// Weights for a card in `group`: the group's own when valid, else the global
/// set. `None` means the defaults.
pub fn weights_for<'a>(
    group: Option<WeightGroup>,
    by_group: &'a BTreeMap<String, Vec<f64>>,
    global: Option<&'a [f64]>,
) -> Option<&'a [f64]> {
    group
        .and_then(|g| by_group.get(g.as_str()))
        .map(Vec::as_slice)
        .filter(|w| valid_weights(w).is_some())
        .or(global)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_ids_map_to_their_group() {
        let g = WeightGroup::of_card_id;
        assert_eq!(
            g("word:1467640:recognition"),
            Some(WeightGroup::WordRecognition)
        );
        assert_eq!(g("word:1467640:recall"), Some(WeightGroup::WordRecall));
        assert_eq!(g("kanji:漢:meaning"), Some(WeightGroup::KanjiMeaning));
        assert_eq!(g("kanji:漢:writing"), Some(WeightGroup::KanjiWriting));
        assert_eq!(g("grammar:417:recognition"), Some(WeightGroup::Grammar));
        assert_eq!(g("grammar:417:production"), Some(WeightGroup::Grammar));
        assert_eq!(g("word:1:writing"), None);
        assert_eq!(g("sentence:1:recall"), None);
        assert_eq!(g("nonsense"), None);
    }

    #[test]
    fn a_group_falls_back_to_the_global_weights() {
        let own = vec![0.5; crate::WEIGHT_COUNT];
        let global = vec![1.0; crate::WEIGHT_COUNT];
        let by_group = BTreeMap::from([
            ("kanji_writing".to_string(), own.clone()),
            ("word_recall".to_string(), vec![1.0, 2.0]),
        ]);
        let w = |g| weights_for(Some(g), &by_group, Some(&global));
        assert_eq!(w(WeightGroup::KanjiWriting), Some(own.as_slice()));
        // Missing, or not a valid weight set.
        assert_eq!(w(WeightGroup::KanjiMeaning), Some(global.as_slice()));
        assert_eq!(w(WeightGroup::WordRecall), Some(global.as_slice()));
        assert_eq!(weights_for(None, &by_group, None), None);
    }
}
