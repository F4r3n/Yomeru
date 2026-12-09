//! Grammar example audio, served by the sync server (`/api/grammar-audio`).
//! A tap mounts an `<audio autoplay>`: no JS to call, which the extension's
//! CSP would block, and the browser caches the file for good.

use dioxus::logger::tracing::warn;
use dioxus::prelude::*;

use crate::icons::{Icon, IconName};
use crate::settings::{default_server_url, load};

/// Where example audio `file` is served, if the example has one and a
/// server is known (the extension's own origin serves none).
pub fn example_audio_url(file: &str) -> Option<String> {
    let configured = load().server_url.trim().to_owned();
    let base = if configured.is_empty() {
        default_server_url()
    } else {
        configured
    };
    (!file.is_empty() && base.starts_with("http"))
        .then(|| format!("{}/api/grammar-audio/{file}", base.trim_end_matches('/')))
}

/// A speaker button playing `url`; a tap while it plays starts it over.
#[component]
pub fn AudioButton(url: String) -> Element {
    // The url played and a count, so a replay mounts a fresh element and a
    // review's next card doesn't play by itself.
    let mut playing = use_signal(|| Option::<(String, u32)>::None);
    let mut failed = use_signal(|| Option::<String>::None);
    let now = playing.read().clone().filter(|(u, _)| *u == url);
    let broken = failed.read().as_deref() == Some(url.as_str());
    let class = if now.is_some() {
        "audio-btn playing"
    } else {
        "audio-btn"
    };
    rsx! {
        button {
            r#type: "button",
            class,
            title: if broken { "Couldn't play the audio" } else { "Listen" },
            "aria-label": "Listen",
            onclick: {
                let url = url.clone();
                move |e: MouseEvent| {
                    e.stop_propagation();
                    failed.set(None);
                    let n = playing.peek().as_ref().map_or(0, |(_, n)| n + 1);
                    playing.set(Some((url.clone(), n)));
                }
            },
            Icon { name: if broken { IconName::TriangleAlert } else { IconName::Volume }, size: 16 }
        }
        if let Some((src, n)) = now {
            audio {
                key: "{n}",
                src: "{src}",
                autoplay: true,
                onended: move |_| playing.set(None),
                onerror: move |_| {
                    warn!("couldn't play example audio {src}");
                    failed.set(Some(src.clone()));
                    playing.set(None);
                },
            }
        }
    }
}
