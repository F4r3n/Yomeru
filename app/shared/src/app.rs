use std::collections::HashMap;

use dioxus::prelude::*;

use crate::icons::{Icon, IconName};
use crate::platform::Platform;
use crate::routes::{
    grammar_coverage, grammar_search, grammar_train, kanji_coverage, kanji_finder, kanji_list,
    lookup, new_kanji, new_words, privacy, review, section_search, sentence, settings, stats,
    word_coverage, word_list, word_search,
};
use crate::sync::{SyncActivity, SyncGen, SyncHealth};
use crate::theme::{Mode, Palette, ThemeChoice, global_css};
use crate::types::CardKind;

const THEME_KEY: &str = "yomeru.theme";
const PALETTE_KEY: &str = "yomeru.palette";

/// Sets the document title and injects the global stylesheet directly into
/// `<head>`, idempotently. Used instead of Dioxus' `document::*` components,
/// which rely on JS `eval` (blocked by the browser-extension CSP).
#[cfg(target_arch = "wasm32")]
fn install_head() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    doc.set_title("Yomeru");
    if let Some(root) = doc.document_element() {
        let _ = root.set_attribute("lang", "en");
    }
    // Inject once — keyed by id so re-renders/remounts don't duplicate it.
    if doc.get_element_by_id("yomeru-global-css").is_some() {
        return;
    }
    if let Some(head) = doc.head()
        && let Ok(style) = doc.create_element("style")
    {
        if let Err(e) = style.set_attribute("id", "yomeru-global-css") {
            error!("Cannot set attribute: {:?}", e);
        }
        style.set_text_content(Some(&global_css()));
        if let Err(e) = head.append_child(&style) {
            error!("Cannot append child: {:?}", e);
        }
    }
}

/// Natively the page is our own WebView, with no CSP in the way, so the same
/// DOM work goes through `eval`.
#[cfg(not(target_arch = "wasm32"))]
fn install_head() {
    let Ok(css) = serde_json::to_string(&global_css()) else {
        return;
    };
    document::eval(&format!(
        "document.title = 'Yomeru';
         document.documentElement.lang = 'en';
         if (!document.getElementById('yomeru-global-css')) {{
             const s = document.createElement('style');
             s.id = 'yomeru-global-css';
             s.textContent = {css};
             document.head.appendChild(s);
         }}"
    ));
}

pub use route::Route;

// `LookupDetail`'s `word` is a `String`, whose `FromStr` error is
// `Infallible`, so the error branch the `Routable` derive writes for it can
// never run. The lint has to sit on a module: on the enum, it doesn't reach
// the impls the derive generates.
#[allow(unreachable_code)]
mod route {
    use super::*;

    #[derive(Clone, Routable, PartialEq, Debug)]
    #[rustfmt::skip]
    pub enum Route {
        #[layout(Shell)]
            #[route("/")]
            Review {},
            #[layout(WordsLayout)]
                #[route("/new")]
                New {},
                #[route("/words")]
                Words {},
                #[route("/word-coverage")]
                WordCoverage {},
            #[end_layout]
            #[route("/stats")]
            Stats {},
            #[route("/new-kanji")]
            NewKanji {},
            #[route("/kanji")]
            KanjiList {},
            #[route("/kanji-coverage")]
            KanjiCoverage {},
            #[nest("/lookup")]
                #[layout(LookupLayout)]
                    #[route("/")]
                    Lookup {},
                    #[route("/:word")]
                    LookupDetail { word: String },
                #[end_layout]
            #[end_nest]
            #[route("/kanji-finder")]
            KanjiFinder {},
            #[route("/sentence")]
            Sentence {},
            #[layout(GrammarLayout)]
                #[route("/new-grammar")]
                NewGrammar {},
                #[route("/grammar")]
                GrammarList {},
                #[route("/grammar-coverage")]
                GrammarCoverage {},
                #[route("/grammar-train")]
                GrammarTrain {},
            #[end_layout]
            #[route("/settings")]
            Settings {},
            #[route("/privacy")]
            Privacy {},
    }
}

#[component]
pub fn App() -> Element {
    // Reactive generation that route load-effects subscribe to. Bumped once
    // the startup sync below lands so the mounted tab reloads from IDB.
    use_context_provider(|| SyncGen(Signal::new(0)));
    use_context_provider(SyncHealth::new_root);
    use_context_provider(SyncActivity::new_root);

    // Pull remote changes once when the app opens. Previously a sync only ran
    // after a local mutation (debounced) or the manual "Sync now" button, so a
    // freshly opened device showed stale data until the user synced by hand.
    // `sync_now` is a no-op error ("not authenticated") when no server token
    // is configured, so this is safe to fire unconditionally. No reactive
    // reads in the future (bump uses `peek`), so this runs exactly once.
    // Offline dictionaries take a moment to load; start now rather than on
    // the first lookup. A no-op for the HTTP-backed dictionary.
    use_hook(|| consume_context::<Platform>().dict.warm_up());
    // Earlier versions downloaded a grammar dictionary onto the device.
    use_hook(|| spawn(crate::grammar::remove_old_download()));

    use_future(move || async move {
        match crate::sync::sync_now().await {
            Ok(_) => crate::sync::bump_sync_generation(),
            Err(e) => log::debug!("[yomeru] startup sync skipped: {e}"),
        }
    });
    crate::sync::use_sync_on_return();

    // Set the title and inject the global stylesheet via direct DOM calls.
    // Dioxus' `document::Title`/`Link`/`Style` components route through its web
    // `eval` (`new Function(...)`), which a browser-extension CSP blocks
    // (`'wasm-unsafe-eval'` permits wasm but not JS eval) — that panics the
    // popup on load. web_sys mutates the DOM without eval and works on every
    // target.
    use_effect(install_head);

    rsx! {
        // Disable Dioxus' default scroll-to-(0,0) on every navigation so
        // expanding a result card in /lookup doesn't yank the page to the
        // top. Manual scroll restoration on browser back is sacrificed —
        // acceptable trade-off for the SPA flow we have today.
        Routes {}
    }
}

#[cfg(target_arch = "wasm32")]
#[component]
fn Routes() -> Element {
    use dioxus::history::History;
    use dioxus::router::components::HistoryProvider;
    use dioxus::web::WebHistory;
    use std::rc::Rc;
    rsx! {
        HistoryProvider {
            history: |_| Rc::new(WebHistory::new(None, false)) as Rc<dyn History>,
            Router::<Route> {}
        }
    }
}

/// Dioxus mobile installs an in-memory history itself; there's no URL bar.
#[cfg(not(target_arch = "wasm32"))]
#[component]
fn Routes() -> Element {
    rsx! { Router::<Route> {} }
}

fn load_choice() -> ThemeChoice {
    ThemeChoice::from_id(&crate::rt::kv_get::<String>(THEME_KEY).unwrap_or_default())
}

const DARK_QUERY: &str = "(prefers-color-scheme: dark)";

/// The system's mode, kept current. Known at once in a browser.
#[cfg(target_arch = "wasm32")]
fn use_system_mode() -> Signal<Option<Mode>> {
    let query =
        use_hook(|| web_sys::window().and_then(|w| w.match_media(DARK_QUERY).ok().flatten()));
    let from = |dark: bool| if dark { Mode::Dark } else { Mode::Light };
    let mut mode = use_signal(|| query.as_ref().map(|q| from(q.matches())));
    use_hook(move || {
        query.map(|q| {
            let target = q.clone();
            std::rc::Rc::new(gloo_events::EventListener::new(
                &target,
                "change",
                move |_| {
                    mode.set(Some(from(q.matches())));
                },
            ))
        })
    });
    mode
}

/// The system's mode, kept current. Asked of the WebView, so `None` until it
/// answers.
#[cfg(not(target_arch = "wasm32"))]
fn use_system_mode() -> Signal<Option<Mode>> {
    let mut mode = use_signal(|| None);
    use_hook(move || {
        spawn(async move {
            let mut eval = document::eval(&format!(
                "const q = matchMedia('{DARK_QUERY}');
                 dioxus.send(q.matches);
                 q.addEventListener('change', e => dioxus.send(e.matches));
                 await new Promise(() => {{}});"
            ));
            loop {
                match eval.recv::<bool>().await {
                    Ok(dark) => mode.set(Some(if dark { Mode::Dark } else { Mode::Light })),
                    Err(e) => {
                        log::warn!("[yomeru] system colour scheme: {e}");
                        break;
                    }
                }
            }
        })
    });
    mode
}

fn load_palette() -> &'static Palette {
    Palette::by_id(&crate::rt::kv_get::<String>(PALETTE_KEY).unwrap_or_default())
}

/// The mode setting, the mode it shows, and the colour theme, shared by the
/// topbar switch and Settings › Appearance. Provided by `Shell`, which
/// applies and saves them.
#[derive(Clone, Copy)]
pub struct Appearance {
    pub choice: Signal<ThemeChoice>,
    pub mode: Memo<Mode>,
    pub palette: Signal<&'static Palette>,
}

/// What `install_head` and the first `apply_theme_to_dom` do, as HTML for the
/// page's `<head>`, for a host that can put it there before the page loads
/// (Android: Dioxus mobile's `with_custom_head`). The first frame is then
/// styled and in the saved theme. Without it, the stylesheet and the theme
/// only arrive from effects after the first render, and the buttons' colour
/// transitions fade them in from the browser's default white.
///
/// `install_head` and `apply_theme_to_dom` still run afterwards: the first
/// skips the stylesheet it finds already there, the second sets the same
/// theme again.
pub fn startup_head() -> String {
    format!(
        "<style id=\"yomeru-global-css\">{}</style>\
         <script>{}</script>",
        global_css(),
        startup_theme_js(load_choice(), load_palette())
    )
}

/// `theme_attrs_js` for the saved setting, asking the page for the system's
/// mode when it follows it.
fn startup_theme_js(choice: ThemeChoice, palette: &Palette) -> String {
    let mode = match choice {
        ThemeChoice::System => format!("matchMedia('{DARK_QUERY}').matches ? 'dark' : 'light'"),
        c => format!("'{}'", c.resolve(Mode::Dark).id()),
    };
    format!(
        "document.documentElement.setAttribute('data-theme', {mode});\
         document.documentElement.setAttribute('data-palette', '{}');",
        palette.id
    )
}

/// JS setting `data-theme` and `data-palette` on `<html>`. The ids are
/// fixed identifiers, so they go in as plain string literals.
#[cfg(not(target_arch = "wasm32"))]
fn theme_attrs_js(mode: Mode, palette: &Palette) -> String {
    format!(
        "document.documentElement.setAttribute('data-theme', '{}');\
         document.documentElement.setAttribute('data-palette', '{}');",
        mode.id(),
        palette.id
    )
}

#[cfg(target_arch = "wasm32")]
fn apply_theme_to_dom(mode: Mode, palette: &Palette) {
    if let Some(doc) = web_sys::window().and_then(|w| w.document())
        && let Some(root) = doc.document_element()
    {
        let _ = root.set_attribute("data-theme", mode.id());
        let _ = root.set_attribute("data-palette", palette.id);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn apply_theme_to_dom(mode: Mode, palette: &Palette) {
    // On Android, the activity paints behind the WebView in the page's
    // background colour (`YomeruShell`, see app/android/MainActivity.kt), so
    // the strip the keyboard uncovers while the page resizes isn't white.
    document::eval(&format!(
        "{}
         if (window.YomeruShell) {{
           YomeruShell.setBackground(
             getComputedStyle(document.documentElement).getPropertyValue('--bg').trim());
         }}",
        theme_attrs_js(mode, palette)
    ));
}

#[component]
fn Shell() -> Element {
    let mut choice = use_signal(load_choice);
    let system = use_system_mode();
    let mode = use_memo(move || choice().resolve(system().unwrap_or(Mode::Dark)));
    let palette = use_signal(load_palette);
    use_context_provider(|| Appearance {
        choice,
        mode,
        palette,
    });
    let platform = use_context::<Platform>();

    use_effect(move || {
        let (choice, palette) = (*choice.read(), *palette.read());
        let _ = crate::rt::kv_set(THEME_KEY, &choice.id());
        let _ = crate::rt::kv_set(PALETTE_KEY, &palette.id);
        // Until the system's mode is known, the startup head's guess stays.
        if choice == ThemeChoice::System && system.read().is_none() {
            return;
        }
        let mode = mode();
        apply_theme_to_dom(mode, palette);
        // The extension's popup on web pages takes the same colours.
        let platform = platform.clone();
        let vars = palette.colors(mode).css_vars();
        spawn(async move {
            if let Err(e) = platform.settings.set_popup_colors(&vars).await {
                log::warn!("[yomeru] write popup colours failed: {e}");
            }
        });
    });

    use_due_counts();
    let due = DUE.read().iter().sum::<usize>();

    let toggle_theme = move |_| {
        choice.set(match mode() {
            Mode::Light => ThemeChoice::Dark,
            Mode::Dark => ThemeChoice::Light,
        });
    };

    let is_light = *mode.read() == Mode::Light;
    let toggle_label = if is_light {
        "Switch to dark theme"
    } else {
        "Switch to light theme"
    };
    let toggle_icon = if is_light {
        IconName::Sun
    } else {
        IconName::Moon
    };

    rsx! {
        div { class: "app-shell",
            div { class: "topbar",
                Link { to: Route::Review {}, class: "brand",
                    span { class: "mark", "読" }
                    span { class: "name", "Yomeru" }
                    span { class: "tag", "Japanese reader & SRS" }
                }
                div { class: "topbar-actions",
                    SyncSpinner {}
                    SyncWarning {}
                    LookupToggle {}
                    button {
                        class: "icon-btn",
                        title: "{toggle_label}",
                        "aria-label": "{toggle_label}",
                        onclick: toggle_theme,
                        Icon { name: toggle_icon }
                    }
                }
            }
            nav { class: "sidebar",
                NavTab { to: Route::Review {},      icon: IconName::Play, label: "Review", due }
                NavTab { to: Route::Stats {},       icon: IconName::Chart, label: "Stats" }
                NavTab { to: Route::Lookup {},      icon: IconName::Search, label: "Lookup" }
                div { class: "nav-section", "Study" }
                NavTab { to: Route::New {},         glyph: "語", label: "Words" }
                NavTab { to: Route::NewKanji {},    glyph: "字", label: "Kanji" }
                NavTab { to: Route::NewGrammar {},  glyph: "文", label: "Grammar" }
                div { class: "nav-section" }
                NavTab { to: Route::Settings {},    icon: IconName::Settings, label: "Settings" }
            }
            main { class: "content",
                div { class: "content-inner",
                    Outlet::<Route> {}
                }
            }
        }
    }
}

/// Topbar spinner while a sync runs: until it lands, the numbers on screen
/// are this device's and may still change.
#[component]
fn SyncSpinner() -> Element {
    let activity = use_context::<SyncActivity>();
    if !activity.active() {
        return rsx! {};
    }
    rsx! {
        span {
            class: "icon-btn sync-spinner",
            role: "status",
            title: "Syncing…",
            "aria-label": "Syncing",
            span { class: "spin", Icon { name: IconName::Loader } }
        }
    }
}

/// Topbar warning icon shown while sync is failing, so a dead session doesn't
/// go unnoticed while reviews pile up on one device. The tooltip says why;
/// clicking opens Settings, where the user can sign in again or retry.
#[component]
fn SyncWarning() -> Element {
    let health = use_context::<SyncHealth>();
    let msg = if health.session_expired() {
        "Not syncing: your sync sign-in expired. Click to sign in again.".to_string()
    } else if let Some(e) = health.failure() {
        format!("Last sync failed ({e}). Changes are kept on this device.")
    } else {
        return rsx! {};
    };
    rsx! {
        Link {
            to: Route::Settings {},
            class: "icon-btn sync-warning",
            title: "{msg}",
            "aria-label": "{msg}",
            Icon { name: IconName::TriangleAlert }
        }
    }
}

/// Topbar on/off switch for content-script page lookups. Renders nothing on
/// platforms without a content script (web/android). Backed by the global
/// `storage.local.enabled` flag the extension content script watches, so a
/// single toggle here stays in effect across every tab and future page load.
#[component]
fn LookupToggle() -> Element {
    let platform = use_context::<Platform>();
    let supported = platform.settings.supports_lookup_toggle();

    // Every hook runs unconditionally, before any early return. Dioxus
    // identifies hooks by call order within a component, so a `return` above
    // one desyncs all the hooks below it the moment the branch stops being
    // constant — `supported` is fixed per platform today, but the ordering
    // requirement is not something to leave resting on that.
    let mut enabled = use_signal(|| Option::<bool>::None);

    {
        let platform = platform.clone();
        use_future(move || {
            let platform = platform.clone();
            async move {
                if !supported {
                    return;
                }
                match platform.settings.lookups_enabled().await {
                    Ok(v) => enabled.set(Some(v)),
                    Err(e) => {
                        log::warn!("[yomeru] read enabled flag failed: {e}");
                        enabled.set(Some(true));
                    }
                }
            }
        });
    }

    if !supported {
        return rsx! {};
    }

    // Until the stored value lands, render a neutral, inert button rather than
    // guessing. Defaulting to "on" here would show the open eye and then visibly
    // flip to the crossed-out one for anyone who had lookups disabled, and a click landing in that window
    // would write a value derived from the guess rather than from storage.
    let Some(on) = *enabled.read() else {
        return rsx! {
            button {
                class: "icon-btn",
                disabled: true,
                title: "Page lookups",
                "aria-label": "Page lookups (loading)",
                span { class: "spin", Icon { name: IconName::Loader } }
            }
        };
    };

    let toggle = move |_| {
        let next = !on;
        enabled.set(Some(next));
        let platform = platform.clone();
        spawn(async move {
            if let Err(e) = platform.settings.set_lookups_enabled(next).await {
                log::warn!("[yomeru] write enabled flag failed: {e}");
            }
        });
    };

    let (icon, label) = if on {
        (IconName::Eye, "Disable page lookups")
    } else {
        (IconName::EyeOff, "Enable page lookups")
    };
    let class = if on {
        "icon-btn lookups-on"
    } else {
        "icon-btn"
    };

    rsx! {
        button {
            class: "{class}",
            title: "{label}",
            "aria-label": "{label}",
            onclick: toggle,
            Icon { name: icon }
        }
    }
}

#[component]
/// A sidebar entry, with an SVG `icon` or a kanji `glyph` in front.
fn NavTab(
    to: Route,
    icon: Option<IconName>,
    glyph: Option<&'static str>,
    label: &'static str,
    /// Reviews waiting, shown after the label unless 0.
    #[props(default)]
    due: usize,
) -> Element {
    let current = use_route::<Route>();
    let active = nav_active(&to, &current);
    let class = if active { "nav-tab active" } else { "nav-tab" };
    rsx! {
        Link { class: "{class}", to: to,
            if let Some(name) = icon {
                span { class: "nav-icon", Icon { name } }
            } else if let Some(g) = glyph {
                span { class: "nav-icon nav-glyph", "{g}" }
            }
            span { "{label}" }
            if due > 0 {
                span { class: "nav-count", title: "{due} due", "{due}" }
            }
        }
    }
}

fn nav_active(to: &Route, current: &Route) -> bool {
    if std::mem::discriminant(to) == std::mem::discriminant(current) {
        return true;
    }
    // Words, Kanji and Grammar cover all of their tabs.
    if matches!(
        (to, current),
        (Route::New {}, Route::Words {} | Route::WordCoverage {})
            | (
                Route::NewKanji {},
                Route::KanjiList {} | Route::KanjiCoverage {}
            )
            | (
                Route::NewGrammar {},
                Route::GrammarList {} | Route::GrammarCoverage {} | Route::GrammarTrain {}
            )
    ) {
        return true;
    }
    // The Lookup tab stays highlighted on a word's card, in the finder and
    // the sentence breakdown; Settings on the privacy policy it links to.
    matches!(
        (to, current),
        (
            Route::Lookup {},
            Route::LookupDetail { .. } | Route::KanjiFinder {} | Route::Sentence {}
        ) | (Route::Settings {}, Route::Privacy {})
    )
}

#[component]
fn Review() -> Element {
    rsx! { review::ReviewTab {} }
}
/// Items due now, in [`crate::idb::DUE_KINDS`] order: on the sidebar's Review
/// entry and the Review tabs. Kept by [`use_due_counts`].
pub(crate) static DUE: GlobalSignal<[usize; 3]> = Signal::global(|| [0; 3]);

/// How often [`DUE`] is recounted while nothing changes, as cards come due
/// with time.
const DUE_RECOUNT_MS: u32 = 60_000;

/// Keeps [`DUE`] current: recounted after every change to the cards, every
/// sync, and every [`DUE_RECOUNT_MS`].
fn use_due_counts() {
    // A resource, so a change cancels the count or wait under way.
    use_resource(|| async {
        crate::sync::deck_generation();
        loop {
            match crate::idb::count_due(crate::srs::now_ms()).await {
                Ok(due) => {
                    if *DUE.peek() != due {
                        *DUE.write() = due;
                    }
                }
                Err(e) => warn!("counting the due cards failed: {e}"),
            }
            crate::rt::sleep_ms(DUE_RECOUNT_MS).await;
        }
    });
}

/// Items in staging by kind, as last counted: kept here so the count doesn't
/// blink out while switching tabs.
static STAGED: GlobalSignal<HashMap<CardKind, usize>> = Signal::global(HashMap::new);

/// A section's tabs: Staged, List and Coverage, with how many items of `kind`
/// are staged, then Train where there is one.
#[component]
fn SectionTabs(
    kind: CardKind,
    staged: Route,
    list: Route,
    coverage: Route,
    train: Option<Route>,
    current: Route,
    /// What a search finds on each tab, shown instead of the staged count.
    matches: Option<section_search::MatchCounts>,
) -> Element {
    // A resource, so a newer count cancels one still running.
    use_resource(|| async {
        crate::sync::deck_generation();
        match crate::idb::count_staged().await {
            Ok(counts) => *STAGED.write() = counts,
            Err(e) => warn!("counting the staged cards failed: {e}"),
        }
    });
    let (staged_label, list_label, coverage_label) = match matches {
        Some(m) => (
            format!("Staged · {}", m.staged),
            format!("List · {}", m.list),
            format!("Coverage · {}", m.coverage),
        ),
        None => (
            match STAGED.read().get(&kind) {
                Some(n) => format!("Staged · {n}"),
                None => "Staged".to_string(),
            },
            "List".to_string(),
            "Coverage".to_string(),
        ),
    };
    let mut tabs = vec![
        (staged, staged_label),
        (list, list_label),
        (coverage, coverage_label),
    ];
    tabs.extend(train.map(|to| (to, "Train".to_string())));
    rsx! {
        div { class: "page-tabs",
            for (to, label) in tabs {
                Link {
                    class: if to == current { "active" } else { "" },
                    to: to.clone(),
                    "{label}"
                }
            }
        }
    }
}
/// The Words entry: one search box, then the tabs it searches.
#[component]
fn WordsLayout() -> Element {
    let current = use_route::<Route>();
    let matches = word_search::use_match_counts();
    rsx! {
        section_search::SearchBox {
            search: word_search::SEARCH.resolve(),
            label: "Search words",
            placeholder: "Search words by spelling, romaji or meaning…",
        }
        SectionTabs {
            kind: CardKind::Word,
            staged: Route::New {},
            list: Route::Words {},
            coverage: Route::WordCoverage {},
            current,
            matches: matches(),
        }
        Outlet::<Route> {}
    }
}
/// The tabs of the Kanji entry, laid out like [`WordsLayout`].
#[component]
fn KanjiTabs(current: Route) -> Element {
    rsx! {
        SectionTabs {
            kind: CardKind::Kanji,
            staged: Route::NewKanji {},
            list: Route::KanjiList {},
            coverage: Route::KanjiCoverage {},
            current,
        }
    }
}
/// The Grammar entry: one search box, then the tabs it searches, laid out like
/// [`WordsLayout`]. A training session hides both: it has "Stop here" to leave
/// it.
#[component]
fn GrammarLayout() -> Element {
    let current = use_route::<Route>();
    let matches = grammar_search::use_match_counts();
    let in_session = current == Route::GrammarTrain {} && *grammar_train::IN_SESSION.read();
    rsx! {
        if !in_session {
            section_search::SearchBox {
                search: grammar_search::SEARCH.resolve(),
                label: "Search grammar",
                placeholder: "Search grammar by pattern, romaji or meaning…",
                // Train has no list to search.
                leave_to: (current == Route::GrammarTrain {}).then_some(Route::GrammarCoverage {}),
            }
            SectionTabs {
                kind: CardKind::Grammar,
                staged: Route::NewGrammar {},
                list: Route::GrammarList {},
                coverage: Route::GrammarCoverage {},
                train: Route::GrammarTrain {},
                current,
                matches: matches(),
            }
        }
        Outlet::<Route> {}
    }
}
#[component]
fn New() -> Element {
    rsx! {
        new_words::StagedTab { kind: CardKind::Word }
    }
}
#[component]
fn Words() -> Element {
    rsx! {
        word_list::DeckListTab { kind: CardKind::Word }
    }
}
#[component]
fn WordCoverage() -> Element {
    rsx! {
        word_coverage::WordCoverage {}
    }
}
#[component]
fn Stats() -> Element {
    rsx! { stats::StatsTab {} }
}
#[component]
fn NewKanji() -> Element {
    rsx! {
        KanjiTabs { current: Route::NewKanji {} }
        new_kanji::NewKanjiTab {}
    }
}
#[component]
fn KanjiList() -> Element {
    rsx! {
        KanjiTabs { current: Route::KanjiList {} }
        kanji_list::KanjiListTab {}
    }
}
#[component]
fn KanjiCoverage() -> Element {
    rsx! {
        KanjiTabs { current: Route::KanjiCoverage {} }
        kanji_coverage::KanjiCoverageTab {}
    }
}
#[component]
fn LookupLayout() -> Element {
    rsx! { lookup::LookupLayout {} }
}
#[component]
fn Lookup() -> Element {
    rsx! { lookup::LookupEmpty {} }
}
#[component]
fn LookupDetail(word: String) -> Element {
    rsx! { lookup::LookupDetailPane { word } }
}
#[component]
fn KanjiFinder() -> Element {
    rsx! { kanji_finder::KanjiFinder {} }
}
#[component]
fn Sentence() -> Element {
    rsx! { sentence::SentenceBreakdownPage {} }
}
#[component]
fn NewGrammar() -> Element {
    rsx! {
        new_words::StagedTab { kind: CardKind::Grammar }
    }
}
#[component]
fn GrammarList() -> Element {
    rsx! {
        word_list::DeckListTab { kind: CardKind::Grammar }
    }
}
#[component]
fn GrammarCoverage() -> Element {
    rsx! {
        grammar_coverage::GrammarCoverage {}
    }
}
#[component]
fn GrammarTrain() -> Element {
    rsx! {
        grammar_train::GrammarTrain {}
    }
}
#[component]
fn Settings() -> Element {
    rsx! { settings::SettingsTab {} }
}
#[component]
fn Privacy() -> Element {
    rsx! { privacy::PrivacyPage {} }
}
