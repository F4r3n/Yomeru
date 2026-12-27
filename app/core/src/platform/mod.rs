//! Platform abstraction: traits that swap between the web/android (HTTP-
//! backed) flavor of dict lookup + settings storage and an extension flavor
//! that messages a background script.
//!
//! Core functions that need the dictionary or the settings store take a
//! [`Platform`]. The Dioxus UI keeps one in context and calls them through
//! thin shims (`yomeru_shared::dict`, `yomeru_shared::settings`, …), so its
//! routes still see `dict::lookup(word)` etc.

use std::sync::Arc;

use examples_types::ExampleEntry;
use grammar_core::{GrammarEntry, GrammarSummary, Jlpt, Verdict};
use jmdict_types::WordEntry;
use jmdict_types::label::WordLabel;
use kanjidic_types::{KanjiEntry, PartInfo, PartSearch, Stroke};
use serde::{Deserialize, Serialize};

use crate::settings::SrsSettings;
use async_trait::async_trait;

mod account;
mod fsrs;
mod http_dict;
mod settings;

pub use account::{PrivacyInfo, delete_account, privacy_info, request_account_deletion};
pub use fsrs::{OptimizedParams, optimize_fsrs};
use http_dict::HttpDict;
use settings::LocalSettings;

// Threads: the platform objects are `Send + Sync` on every target, so
// a `Platform` can be shared across threads (and handed to Dioxus' launch
// context). Their futures are `Send` natively, where a host may poll them on
// any thread; in the browser they can't be (they wrap JS promises), and
// there's only one thread anyway.

/// Read-only dictionary surface. Web/android use `HttpDict`, which posts
/// JSON to the yomeru-server; the extension implements this against
/// `browser.runtime.sendMessage` so its in-WASM dicts service the request.
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
pub trait DictClient: Send + Sync {
    /// Start any expensive one-time setup in the background, so the first
    /// lookup doesn't pay for it. Called once at app start.
    fn warm_up(&self) {}
    async fn lookup(&self, word: &str) -> Result<Vec<WordEntry>, String>;
    async fn lookup_many(&self, words: &[String]) -> Result<Vec<Vec<WordEntry>>, String>;
    async fn lookup_by_sequence(&self, sequences: &[u32])
    -> Result<Vec<Option<WordEntry>>, String>;
    /// What a list row shows of each entry, aligned with `sequences`; far
    /// smaller than [`Self::lookup_by_sequence`] for a whole deck.
    async fn word_labels(&self, sequences: &[u32]) -> Result<Vec<Option<WordLabel>>, String> {
        let entries = self.lookup_by_sequence(sequences).await?;
        Ok(entries
            .iter()
            .map(|e| e.as_ref().map(WordLabel::of))
            .collect())
    }
    /// An id of the dictionary answering, when it can change apart from
    /// the app (the server's); `None` when it ships with the app.
    async fn dict_id(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    async fn lookup_prefix(&self, text: &str, max: u8) -> Result<Vec<WordEntry>, String>;
    /// All the search box shows for `texts`, the spellings of what was typed
    /// (たべる and タベル for "taberu"): at most `max` words per prefix and
    /// `grammar_max` grammar points. Over HTTP this is one request.
    async fn search(
        &self,
        texts: &[String],
        max: u8,
        grammar_max: u8,
    ) -> Result<WordSearch, String> {
        let bases = deinflect::base_forms(texts);
        let words: Vec<String> = texts.iter().chain(&bases).cloned().collect();
        let mut exact = self.lookup_many(&words).await?;
        let conjugated = exact.split_off(exact.len().min(texts.len()));
        let mut prefix = Vec::with_capacity(texts.len());
        for t in texts {
            prefix.push(self.lookup_prefix(t, max).await.unwrap_or_else(|e| {
                tracing::warn!("prefix search: {e}");
                Vec::new()
            }));
        }
        let grammar = match texts.first() {
            Some(t) => self
                .grammar_search(t, grammar_max)
                .await
                .unwrap_or_else(|e| {
                    tracing::warn!("grammar search: {e}");
                    Vec::new()
                }),
            None => Vec::new(),
        };
        Ok(WordSearch {
            exact,
            conjugated: conjugated.into_iter().flatten().collect(),
            prefix,
            grammar,
        })
    }
    async fn kanji_for(&self, word: &str) -> Result<Vec<KanjiEntry>, String>;
    async fn examples_for(&self, word: &str, max: u8) -> Result<Vec<ExampleEntry>, String>;
    /// The strokes of `kanji` in writing order, from KanjiVG; `None` for one
    /// it doesn't draw (see `kanjidic_core::strokes_for`).
    async fn kanji_strokes(&self, kanji: char) -> Result<Option<Vec<Stroke>>, String>;
    /// Every part the kanji finder offers (see `kanjidic_core::parts`).
    async fn kanji_parts(&self) -> Result<Vec<PartInfo>, String>;
    /// The kanji holding all of `parts`, at most `max` of them.
    async fn kanji_with_parts(&self, parts: &str, max: u8) -> Result<PartSearch, String>;
    /// The grammar points a search box shows for `text`, at most `max`
    /// (see `grammar_core::GrammarDict::search`).
    async fn grammar_search(&self, text: &str, max: u8) -> Result<Vec<GrammarEntry>, String>;
    /// The points grammar cards with these `sequence`s review, aligned with
    /// `sequences`; `None` for a point that left the dictionary (see
    /// `grammar_core::GrammarDict::by_seq`).
    async fn grammar_by_seq(&self, sequences: &[u32]) -> Result<Vec<Option<GrammarEntry>>, String>;
    /// The points of `level` in study order, for the Grammar page (see
    /// `grammar_core::GrammarDict::level`).
    async fn grammar_level(&self, level: Jlpt) -> Result<Vec<GrammarSummary>, String>;
    /// Whether a typed production `answer` uses the point `id` (see
    /// `grammar_core::GrammarDict::check_answer`). Only a help for the
    /// user's own rating, so nothing checks it again.
    async fn grammar_check(&self, id: &str, answer: &str) -> Result<Verdict, String>;
    /// The words of `sentence` in order, for a production card's
    /// vocabulary hint (see `jmdict_core::vocab::sentence_words`).
    async fn sentence_words(&self, sentence: &str) -> Result<Vec<SentenceWord>, String>;
    /// Whether [`Self::sentence_breakdown`] works here. Not yet in the
    /// extension, whose JMdict and grammar live in separate WASM modules.
    fn has_sentence_breakdown(&self) -> bool {
        false
    }
    /// `sentence` read into its words and the grammar they make up
    /// (`sentence_core::Analyzer::analyze`), for the Lookup page's
    /// Sentence tab.
    async fn sentence_breakdown(&self, _sentence: &str) -> Result<SentenceBreakdown, String> {
        Err("sentence breakdown isn't available here".to_owned())
    }
}

/// What a search finds (see [`DictClient::search`]).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct WordSearch {
    /// The words spelled as typed, aligned with the texts.
    pub exact: Vec<Vec<WordEntry>>,
    /// The words the texts may be conjugated from, whatever their class.
    pub conjugated: Vec<WordEntry>,
    /// The words starting with each text, aligned with the texts.
    pub prefix: Vec<Vec<WordEntry>>,
    /// The grammar points for the first text: patterns are kana, and seldom
    /// katakana.
    pub grammar: Vec<GrammarEntry>,
}

/// A sentence read into words and grammar.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SentenceBreakdown {
    pub words: Vec<BreakdownWord>,
    pub grammar: Vec<BreakdownGrammar>,
    /// The expressions JMdict lists whole that `words` shows split
    /// (と言った as と|言った). An older server sends none.
    #[serde(default)]
    pub phrases: Vec<BreakdownWord>,
}

/// One word of a [`SentenceBreakdown`]: where it is, in chars, its
/// dictionary form, how it is conjugated from it (`deinflect::Reason`
/// names: `past`, `te-form`) and its entry, if it has one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BreakdownWord {
    pub start: usize,
    pub len: usize,
    pub base: String,
    pub reasons: Vec<String>,
    pub entry: Option<WordEntry>,
}

/// One grammar point of a [`SentenceBreakdown`]: where it is, in chars,
/// its pattern's own text as `(start, len)` pieces (ければ and ほど of
/// 早ければ早いほど), and the points spelled that way.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BreakdownGrammar {
    pub start: usize,
    pub len: usize,
    pub pieces: Vec<(usize, usize)>,
    pub entries: Vec<GrammarEntry>,
}

/// Whether the breakdown often misreads grammar point `id` on new text
/// ([`grammar_core::UNSURE`]): the page marks it rather than hiding it.
pub fn unsure_point(id: grammar_core::PointId) -> bool {
    grammar_core::unsure(id)
}

/// One word of a sentence: where it is, in chars, and its entry.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SentenceWord {
    pub start: usize,
    pub len: usize,
    /// How the text is conjugated from the entry (`deinflect::Reason`
    /// names: `past`, `polite`), empty for the dictionary form. `None` from
    /// an older server, which doesn't say.
    #[serde(default)]
    pub reasons: Option<Vec<String>>,
    pub entry: WordEntry,
}

/// Settings persistence + sync orchestration. `load()` is intentionally
/// synchronous so existing call sites (event handlers, derive-during-render
/// snippets) stay tight; implementations back it with a cached snapshot of
/// the actual store. Async [`Self::load_async`] is for one-shot hydration at
/// startup.
///

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
pub trait SettingsStore: Send + Sync {
    /// Synchronous read off the in-process cache.
    fn load(&self) -> SrsSettings;
    /// Async refresh from the underlying store. Web/android tail this on
    /// startup; the extension uses it to re-hydrate when the background
    /// pushes a `storage.onChanged` event.
    async fn load_async(&self) -> Result<SrsSettings, String>;
    async fn save(&self, s: SrsSettings) -> Result<(), String>;
    /// Arm a debounced auto-sync. No-op in cores that have no server
    /// configured.
    fn schedule_sync(&self);
    /// Force an immediate sync, bypassing the debounce. Used by the "Sync
    /// now" button.
    async fn sync_now(&self) -> Result<String, String>;
    /// One-shot auth: ask the server to email an OTP. `Ok(Some(token))`
    /// means dev mode — server skipped the email and handed back a token.
    async fn request_otp(&self, server_url: &str, email: &str) -> Result<Option<String>, String>;
    async fn verify_otp(&self, server_url: &str, email: &str, code: &str)
    -> Result<String, String>;

    /// Whether sync may send the email and sign-in data off the device. Only
    /// the extension has a separate grant (Firefox's built-in data consent);
    /// elsewhere, signing in is the user's choice to sync.
    async fn sync_consent(&self) -> bool {
        true
    }

    /// Shows the platform's consent prompt for sync, returning whether it was
    /// granted. Firefox only shows it during a click: call it from a click
    /// handler's task with nothing awaited before it.
    async fn request_sync_consent(&self) -> bool {
        true
    }

    /// Whether this platform has a page-lookup on/off switch. Only the
    /// extension (which injects a content script) does; web/android have no
    /// page to enable lookups on, so the toggle UI is hidden there.
    fn supports_lookup_toggle(&self) -> bool {
        false
    }

    /// Read the global "page lookups enabled" flag. Defaults to `true` so a
    /// fresh install is active out of the box.
    async fn lookups_enabled(&self) -> Result<bool, String> {
        Ok(true)
    }

    /// Persist the global "page lookups enabled" flag. The extension content
    /// script watches `storage.local` for this key, so flipping it here takes
    /// effect on every open tab and every page loaded afterwards.
    async fn set_lookups_enabled(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }

    /// Hands the app's current colours to the popup the extension shows on
    /// web pages, as CSS declarations (`--bg:#…;--text:#…;…`). A no-op where
    /// there is no such popup.
    async fn set_popup_colors(&self, _css_vars: &str) -> Result<(), String> {
        Ok(())
    }
}

/// The host services a UI hands to core. Cheap to clone — both fields
/// are `Arc`-counted trait objects.
#[derive(Clone)]
pub struct Platform {
    pub dict: Arc<dyn DictClient>,
    pub settings: Arc<dyn SettingsStore>,
}

// ── Default (HTTP) implementation ─────────────────────────────────────

/// The web + android flavor: dict and settings via HTTP and [`crate::rt`]'s
/// key-value store (localStorage in the browser), auto-sync via an
/// in-process debouncer.
pub fn default_http_platform() -> Platform {
    Platform {
        dict: Arc::new(HttpDict),
        settings: Arc::new(LocalSettings::new()),
    }
}

/// The default settings/sync store with a different dictionary — the
/// Android app's offline [`crate::local_dict::LocalDict`]. Sync still goes
/// to the configured server.
pub fn platform_with_dict(dict: Arc<dyn DictClient>) -> Platform {
    Platform {
        dict,
        settings: Arc::new(LocalSettings::new()),
    }
}

pub(crate) fn join_url(base: &str, path: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    format!("{trimmed}{path}")
}
