//! Two-Op FM Keys on the desktop and, built for wasm32, in the browser. The app itself is the
//! library (`src/lib.rs`).

#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn main() -> eframe::Result {
    fm_keys::run_desktop()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    fm_keys::start_web();
}

/// On Android the app is `crates/android`'s library.
#[cfg(target_os = "android")]
fn main() {}
