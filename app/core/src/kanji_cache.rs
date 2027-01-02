//! Kanji entries, each asked of the dictionary once
//! ([`crate::session_cache`]): the kanji screens ask for the whole deck each
//! time they open and after each sync.

use std::sync::LazyLock;

use kanjidic_types::KanjiEntry;

use crate::platform::Platform;
use crate::session_cache::Cache;

/// The server's id covers the mnemonics and part names too. Without one
/// (the entries ship with the app, or an older server), nothing is stored.
static CACHE: LazyLock<Cache<char, KanjiEntry>> =
    LazyLock::new(|| Cache::new("kanji", |ids| ids.kanji));

/// The entries of the kanji of `text`, in order, like
/// [`crate::platform::DictClient::kanji_for`]. Only the chars never seen
/// reach the dictionary; a request that fails keeps nothing.
pub async fn kanji_for(platform: &Platform, text: &str) -> Result<Vec<KanjiEntry>, String> {
    let unseen: String = CACHE
        .unseen(platform, text.chars())
        .await
        .into_iter()
        .collect();
    if !unseen.is_empty() {
        let found = platform.dict.kanji_for(&unseen).await?;
        CACHE.keep(no_entry(&unseen, &found));
        CACHE.keep(found.into_iter().map(|e| (e.literal, Some(e))));
        CACHE.save().await;
    }
    Ok(text.chars().filter_map(|c| CACHE.get(c)).collect())
}

/// The chars `asked` that are no kanji (the kana of a word), not to ask for
/// again. A kanji that wasn't `found` is.
fn no_entry(asked: &str, found: &[KanjiEntry]) -> Vec<(char, Option<KanjiEntry>)> {
    asked
        .chars()
        .filter(|&c| !japanese_utils::is_kanji(c) && found.iter().all(|e| e.literal != c))
        .map(|c| (c, None))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_kana_is_known_to_have_no_entry() {
        // マ has one when it names a part of a kanji.
        let part = KanjiEntry {
            literal: 'マ',
            stroke_count: 0,
            grade: None,
            freq: None,
            jlpt: None,
            on_readings: vec![],
            kun_readings: vec![],
            meanings: vec![],
            parts: vec![],
            mnemonic: None,
        };
        assert_eq!(no_entry("食べマ", &[part]), [('べ', None)]);
    }
}
