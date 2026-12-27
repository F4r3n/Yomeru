//! The Yomeru UI (Dioxus), shared by the website, the extension and the
//! Android app. The logic underneath is `yomeru-core`; its modules are
//! re-exported here so routes keep writing `crate::types::…` and the entry
//! crates `yomeru_shared::platform::…`. The modules defined here wrap core
//! functions that need the [`Platform`] with versions that read it from
//! Dioxus context.

pub use yomeru_core::{
    activity, grammar, idb, kanji_groups, platform, romaji, srs, types, word_groups, word_patterns,
};

pub mod api;
pub mod audio;
pub mod cards_io;
pub mod dict;
pub mod drill_log;
pub mod icons;
pub mod kanji_deck;
/// Offline dictionary for native builds that bundle the data.
#[cfg(not(target_arch = "wasm32"))]
pub mod local_dict;
pub mod rt;
pub mod settings;
pub mod studied;
pub mod sync;
pub mod theme;

mod app;
mod components;
mod draw_pad;
mod example_words;
mod routes;

pub use app::App;
pub use platform::{Platform, default_http_platform, platform_with_dict};

/// Mounts the app with the given platform installed via Dioxus context.
/// `routes/*` reach the platform implicitly through `use_context::<Platform>()`
/// inside their `dict::lookup` / `settings::load` / `sync::schedule_sync`
/// call sites.
///
/// Used by `app/web/src/main.rs` and `app/extension/src/lib.rs`; the Android
/// app goes through [`launch_with_config`]. Each builds a `Platform`
/// appropriate for its target.
pub fn launch_with(platform: Platform) {
    launch_builder(platform).launch(App);
}

/// [`launch_with`], plus a platform-specific Dioxus config and root: the
/// Android app passes its mobile `Config`, carrying [`startup_head`], and a
/// root around [`App`] that reports the app's lifecycle.
pub fn launch_with_config(
    platform: Platform,
    config: impl dioxus::core::LaunchConfig,
    root: fn() -> dioxus::prelude::Element,
) {
    launch_builder(platform).with_cfg(config).launch(root);
}

pub use app::startup_head;

// `LaunchBuilder::new` is deprecated while no renderer feature is on. The
// renderer comes from the app crate (`web` for the website and the
// extension, `mobile` for Android), so checking this crate alone on the host
// would warn here for nothing.
#[allow(deprecated)]
fn launch_builder(platform: Platform) -> dioxus::LaunchBuilder {
    // Natively, core has no task runner of its own: detached tasks (auto-sync,
    // settings saves) run on the root scope so leaving a page can't cancel
    // them.
    #[cfg(not(target_arch = "wasm32"))]
    yomeru_core::rt::set_spawner(|fut| {
        dioxus::core::spawn_forever(fut);
    });
    yomeru_core::sync::set_observer(Box::new(sync::SignalObserver));
    dioxus::LaunchBuilder::new().with_context(platform)
}
