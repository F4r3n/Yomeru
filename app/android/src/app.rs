//! The Android app: the shared UI on the dictionaries shipped in the APK.

use std::sync::Arc;

use dioxus::prelude::*;
use yomeru_shared::local_dict::{DictAssets, LocalDict};
use yomeru_shared::sync::AppReturns;
use yomeru_shared::{launch_with_config, platform_with_dict, startup_head, App};

// The dictionaries ship inside the APK, so lookups work offline. The files
// are hard-linked into assets/dict/ from extension/data/ by
// `podman-build.sh` (they're build output of `cargo xtask build-all`, not
// checked in). `asset!` needs them present at compile time.
static JMDICT: Asset = asset!("/assets/dict/jmdict.bin");
static KANJIDIC: Asset = asset!("/assets/dict/kanjidic.bin");
static EXAMPLES: Asset = asset!("/assets/dict/examples.bin");
static GRAMMAR: Asset = asset!("/assets/dict/grammar.bin");
static MNEMONICS: Asset = asset!("/assets/dict/kanji-mnemonics.tsv");
static PART_NAMES: Asset = asset!("/assets/dict/part-names.tsv");

/// Keeps the WebView's Copy / Select all toolbar on selected text. In release
/// builds Dioxus cancels every `contextmenu` event from a listener on
/// `document` (its `disable_context_menu`, meant for the desktop right-click
/// menu), and a long press on text fires one: cancelled, the text is selected
/// but the toolbar never shows. This listener runs first, capturing on
/// `window`, and stops the event before it reaches Dioxus's. Not
/// `with_disable_context_menu(false)`: that also turns on WebView debugging
/// in release.
const KEEP_TEXT_MENU: &str = "<script>window.addEventListener('contextmenu', \
     function (e) { e.stopImmediatePropagation(); }, true);</script>";

/// Starts the app on the dictionaries shipped in the APK.
pub fn launch() {
    let dict = LocalDict::new(Arc::new(DictAssets {
        jmdict: JMDICT,
        kanjidic: KANJIDIC,
        examples: EXAMPLES,
        grammar: GRAMMAR,
        mnemonics: Some(MNEMONICS),
        part_names: Some(PART_NAMES),
    }));
    // The stylesheet and the saved theme go into the page's <head>, so its
    // first frame is already styled: no white buttons fading in at start-up.
    let config = dioxus::mobile::Config::new().with_custom_head(startup_head() + KEEP_TEXT_MENU);
    launch_with_config(platform_with_dict(Arc::new(dict)), config, Root);
}

/// [`App`], told each time Android resumes the activity: the process outlives
/// being backgrounded, so coming back is when to sync.
#[component]
fn Root() -> Element {
    let mut returns = use_context_provider(|| AppReturns(Signal::new(0))).0;
    dioxus::mobile::use_wry_event_handler(move |event, _| {
        if let dioxus::mobile::tao::event::Event::Resumed = event {
            returns += 1;
        }
    });
    rsx! { App {} }
}
