//! Kanji entries kept in memory for the session and, in the browser, across
//! visits: they only change when the server's data does, and the kanji
//! screens ask for the whole deck each time they open and after each sync.
//! The stored copy is tagged with the server's id of that data, mnemonics
//! included, and dropped once it has another.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use kanjidic_types::KanjiEntry;

use crate::platform::Platform;
use crate::session_cache;

/// The entries' record in [`session_cache`].
const RECORD: &str = "kanji";

/// By char; `None` for a char that is no kanji (the kana of a word). A kanji
/// without an entry isn't kept: it is asked for again.
type Entries = HashMap<char, Option<KanjiEntry>>;

#[derive(Default)]
struct Cache {
    /// Whether the stored copy has been read in.
    loaded: bool,
    /// The server's id of the data the entries come from; `None` when it is
    /// unknown or they ship with the app, and then nothing is stored.
    key: Option<String>,
    entries: Entries,
}

impl Cache {
    /// The chars of `text` not seen yet, each once.
    fn unseen(&self, text: &str) -> String {
        let mut asked = HashSet::new();
        text.chars()
            .filter(|c| !self.entries.contains_key(c) && asked.insert(*c))
            .collect()
    }

    /// Keeps what the dictionary answered for the chars `asked`.
    fn add(&mut self, asked: &str, entries: Vec<KanjiEntry>) {
        self.entries
            .extend(entries.into_iter().map(|e| (e.literal, Some(e))));
        for c in asked.chars().filter(|&c| !japanese_utils::is_kanji(c)) {
            self.entries.entry(c).or_insert(None);
        }
    }

    /// Takes in the stored copy, if there is one for the data in use.
    /// `expected`: the id of that data, `None` when the server can't say.
    fn load(&mut self, expected: Option<String>, stored: Option<(String, Entries)>) {
        self.key = expected;
        if let Some((key, entries)) = stored {
            self.key = Some(key);
            for (c, e) in entries {
                self.entries.entry(c).or_insert(e);
            }
        }
        self.loaded = true;
    }

    /// The entries of the kanji of `text`, in order.
    fn of(&self, text: &str) -> Vec<KanjiEntry> {
        text.chars()
            .filter_map(|c| self.entries.get(&c)?.clone())
            .collect()
    }
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

/// Never held across an `.await`; a poisoned map is still a valid cache.
fn cache() -> MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The entries of the kanji of `text`, in order, like
/// [`crate::platform::DictClient::kanji_for`]. Only the kanji never seen
/// reach the dictionary; a request that fails keeps nothing.
pub async fn kanji_for(platform: &Platform, text: &str) -> Result<Vec<KanjiEntry>, String> {
    if !cache().loaded {
        load_stored(platform).await;
    }
    let unseen = cache().unseen(text);
    if !unseen.is_empty() {
        let found = platform.dict.kanji_for(&unseen).await?;
        let snapshot = {
            let mut c = cache();
            c.add(&unseen, found);
            c.key.clone().map(|key| (key, c.entries.clone()))
        };
        if let Some((key, entries)) = snapshot
            && let Err(e) = session_cache::save(RECORD, &key, &entries).await
        {
            tracing::warn!("kanji entries: storing them failed: {e}");
        }
    }
    Ok(cache().of(text))
}

async fn load_stored(platform: &Platform) {
    let expected = match session_cache::dict_ids(platform).await {
        Ok(ids) => {
            if ids.kanji.is_none() {
                // They ship with the app, or an older server can't tell when
                // they change.
                cache().load(None, None);
                return;
            }
            ids.kanji
        }
        // Offline, say: whatever is stored is used as is.
        Err(e) => {
            tracing::warn!("kanji entries: asking which are in use failed: {e}");
            None
        }
    };
    let stored = session_cache::load(RECORD, expected.as_deref())
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("kanji entries: reading the stored copy failed: {e}");
            None
        });
    cache().load(expected, stored);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn entry(literal: char) -> KanjiEntry {
        KanjiEntry {
            literal,
            stroke_count: 0,
            grade: None,
            freq: None,
            jlpt: None,
            on_readings: vec![],
            kun_readings: vec![],
            meanings: vec![],
            parts: vec![],
            mnemonic: None,
        }
    }

    fn literals(cache: &Cache, text: &str) -> String {
        cache.of(text).iter().map(|e| e.literal).collect()
    }

    #[test]
    fn a_kanji_is_asked_for_once() {
        let mut c = Cache::default();
        assert_eq!(c.unseen("食べ物"), "食べ物");
        c.add("食べ物", vec![entry('食'), entry('物')]);
        // The kana is known to have no entry.
        assert_eq!(c.unseen("食べ物"), "");
        assert_eq!(c.unseen("飲み物と飲む"), "飲みとむ");
    }

    #[test]
    fn entries_follow_the_text() {
        let mut c = Cache::default();
        c.add("人々日", vec![entry('日'), entry('人')]);
        assert_eq!(literals(&c, "人々の日"), "人日");
        // As the dictionary answers: once for each time it's written.
        assert_eq!(literals(&c, "日曜日"), "日日");
    }

    #[test]
    fn a_kanji_not_found_is_asked_for_again() {
        let mut c = Cache::default();
        c.add("食べ", vec![]);
        assert_eq!(c.unseen("食べ"), "食");
    }

    #[test]
    fn a_stored_copy_is_read_back() {
        let mut first = Cache::default();
        first.add("食べ", vec![entry('食')]);
        let json = serde_json::to_string(&first.entries).unwrap();

        let mut c = Cache::default();
        c.add("物", vec![entry('物')]);
        let stored = serde_json::from_str(&json).unwrap();
        c.load(None, Some(("id".into(), stored)));
        assert_eq!(c.unseen("食べ物"), "");
        assert_eq!(literals(&c, "食べ物"), "食物");
        // Offline: what is added goes with the copy it was read from.
        assert_eq!(c.key.as_deref(), Some("id"));
    }
}
