//! What a list row shows of an entry: which headword and reading, a short
//! gloss, how common it is. [`WordLabel`] carries just that, so long lists
//! don't ship whole entries.

use serde::{Deserialize, Serialize};

use crate::{Freq, FreqKind, KanjiInf, Misc, WordEntry};

pub fn primary_headword(e: &WordEntry) -> &str {
    e.kanji_forms
        .first()
        .map(|k| k.text.as_str())
        .or_else(|| e.reading_forms.first().map(|r| r.text.as_str()))
        .unwrap_or_default()
}

/// A one-line reminder of what a word means: the first two glosses of its
/// first two senses.
pub fn short_gloss(e: &WordEntry) -> String {
    e.senses
        .iter()
        .take(2)
        .flat_map(|s| s.glosses.iter().take(2).map(|g| g.text.as_str()))
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn primary_reading(e: &WordEntry) -> &str {
    e.reading_forms
        .first()
        .map(|r| r.text.as_str())
        .unwrap_or_default()
}

/// Headword to display as the title of the entry card.
///
/// Returns the first kana reading instead of the kanji form when:
///   1. the first (main) sense carries the `uk` misc tag (usually written in
///      kana) — a `uk` on a later, minor sense doesn't count: 猫 has one on
///      "shamisen", 行く on its auxiliary uses, yet both are written in kanji, or
///   2. the only kanji form is tagged `rK`/`sK` (rare/search-only), or
///   3. the highest-priority reading outranks the highest-priority kanji form
///      under `priority_score`.
///
/// Otherwise returns the first kanji form (matching `primary_headword`).
pub fn preferred_headword(e: &WordEntry) -> &str {
    let Some(kanji) = e.kanji_forms.first() else {
        return primary_headword(e);
    };
    let Some(reading) = e.reading_forms.first() else {
        return kanji.text.as_str();
    };

    let usually_kana = e
        .senses
        .first()
        .is_some_and(|s| s.misc.contains(&Misc::UsuallyKana));
    let only_rare_kanji = e.kanji_forms.iter().all(|k| {
        k.info
            .iter()
            .any(|i| *i == KanjiInf::RareKanji || *i == KanjiInf::SearchOnlyKanji)
    });

    if usually_kana || only_rare_kanji {
        return reading.text.as_str();
    }

    if priority_score(&reading.priorities) < priority_score(&kanji.priorities) {
        return reading.text.as_str();
    }
    kanji.text.as_str()
}

/// Lower is more common. `u32::MAX` means no priority tags at all.
///
/// `nfXX` buckets are 500 words each: `nf01` = top 500, `nf48` = ranks
/// 23,501–24,000. Tier-1 tags (`news1`, `ichi1`, `spec1`, `gai1`) are scored
/// as 1; tier-2 (`news2`, `ichi2`, `spec2`, `gai2`) as 24 — i.e. roughly
/// "outside the top 12k".
pub fn priority_score(tags: &[Freq]) -> u32 {
    let mut best = u32::MAX;
    for t in tags {
        best = match t.kind {
            //1-48
            FreqKind::Nf => best.min(u32::from(t.value)),
            //1-2
            FreqKind::News | FreqKind::Gai | FreqKind::Ichi | FreqKind::Spec => {
                if t.value == 1 {
                    best.min(1)
                } else {
                    best.min(24)
                }
            }
        };
    }
    best
}

/// The best [`priority_score`] of any of the entry's forms.
pub fn entry_priority(e: &WordEntry) -> u32 {
    e.kanji_forms
        .iter()
        .map(|k| priority_score(&k.priorities))
        .chain(
            e.reading_forms
                .iter()
                .map(|r| priority_score(&r.priorities)),
        )
        .min()
        .unwrap_or(u32::MAX)
}

/// Human-readable frequency band of an [`entry_priority`]; `None` when the
/// entry carries no priority tags at all.
pub fn priority_label(priority: u32) -> Option<&'static str> {
    match priority {
        u32::MAX => None,
        0..=2 => Some("Top 1k"),
        3..=10 => Some("Top 5k"),
        11..=24 => Some("Common"),
        _ => Some("Uncommon"),
    }
}

/// Human-readable frequency band derived from the entry's JMdict priority
/// tags (`nfXX` buckets of 500 words + the tier-1/tier-2 corpus tags).
pub fn frequency_label(e: &WordEntry) -> Option<&'static str> {
    priority_label(entry_priority(e))
}

/// An entry as a list row shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordLabel {
    pub sequence: u32,
    /// [`preferred_headword`].
    pub headword: String,
    /// [`primary_reading`], even when it is the headword.
    pub reading: String,
    /// [`short_gloss`].
    pub gloss: String,
    /// [`entry_priority`].
    pub priority: u32,
}

impl WordLabel {
    pub fn of(e: &WordEntry) -> Self {
        Self {
            sequence: e.sequence,
            headword: preferred_headword(e).to_owned(),
            reading: primary_reading(e).to_owned(),
            gloss: short_gloss(e),
            priority: entry_priority(e),
        }
    }

    pub fn frequency_label(&self) -> Option<&'static str> {
        priority_label(self.priority)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Gloss, KanjiElement, ReadingElement, Sense};

    #[test]
    fn label_keeps_what_a_row_shows() {
        let mut kanji = KanjiElement::from_text("学校");
        kanji.priorities = vec![Freq {
            kind: FreqKind::Nf,
            value: 2,
        }];
        let entry = WordEntry {
            classes: 0,
            sequence: 1_206_600,
            kanji_forms: vec![kanji],
            reading_forms: vec![ReadingElement::from_reading("がっこう")],
            senses: vec![Sense {
                glosses: ["school", "academy", "college"]
                    .iter()
                    .map(|g| Gloss::new(*g, None))
                    .collect(),
                ..Default::default()
            }],
        };
        let label = WordLabel::of(&entry);
        assert_eq!(label.sequence, 1_206_600);
        assert_eq!(label.headword, "学校");
        assert_eq!(label.reading, "がっこう");
        assert_eq!(label.gloss, "school; academy");
        assert_eq!(label.frequency_label(), Some("Top 1k"));
    }

    #[test]
    fn no_priority_tags_means_no_frequency_label() {
        assert_eq!(priority_label(u32::MAX), None);
        assert_eq!(priority_label(24), Some("Common"));
        assert_eq!(priority_label(25), Some("Uncommon"));
    }
}
