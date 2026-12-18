//! The Android app ([`app`]). Only built for Android: elsewhere the binary
//! is empty, so a host build of the workspace doesn't pull in Dioxus
//! mobile (and dioxus-desktop's libxdo) for the crates built with it.

#[cfg(target_os = "android")]
mod app;

#[cfg(target_os = "android")]
fn main() {
    app::launch();
}

#[cfg(not(target_os = "android"))]
fn main() {}
