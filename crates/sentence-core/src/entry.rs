//! Questions about JMdict entries.

use crate::*;

/// Whether `e` has the spelling `t`, in kanji or kana.
pub(crate) fn spelled(e: &segment::Entry, t: &str) -> bool {
    e.kanji_forms.iter().any(|f| f.text.as_str() == t)
        || e.reading_forms.iter().any(|f| f.text.as_str() == t)
}

/// The entries with the spelling `t`, not just under its key.
pub(crate) fn entries_spelled(t: &str) -> impl Iterator<Item = &'static segment::Entry> + '_ {
    jmdict_core::lookup(t)
        .into_iter()
        .filter(move |e| spelled(e, t))
}

/// Whether a gloss of `e`'s first sense holds one of `words`, lowercase.
pub(crate) fn first_gloss_has(e: &segment::Entry, words: &[&str]) -> bool {
    e.senses.first().is_some_and(|s| {
        s.glosses.iter().any(|g| {
            let g = g.text.as_str().to_lowercase();
            words.iter().any(|k| g.contains(k))
        })
    })
}
