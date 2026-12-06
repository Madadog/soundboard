//! Two-Op FM Keys: a synth (two-operator FM or wavetable) on a multitouch keyboard, with an
//! arpeggiator and a piano roll. The app as a library: `src/main.rs` starts it on the desktop
//! and in the browser, and `crates/android` builds it into the Android app.

use synth::{engine, presets};

#[cfg(target_os = "android")]
mod android;
mod app;
mod audio;
mod files;
mod keyboard;
mod midi;
mod panel;
mod platform;
mod roll;
mod state;
mod theme;
mod widgets;

#[cfg(target_os = "android")]
pub use android::{run as run_android, AndroidApp};

/// Open the app's window and run until it closes.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn run_desktop() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Two-Op FM Keys")
            .with_app_id("two-op-fm-keys")
            .with_inner_size([1180.0, 720.0])
            .with_min_inner_size([360.0, 320.0]),
        ..Default::default()
    };
    eframe::run_native("Two-Op FM Keys", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// Start the app on the page's `#app_canvas`.
#[cfg(target_arch = "wasm32")]
pub fn start_web() {
    use wasm_bindgen::JsCast;
    console_error_panic_hook::set_once();
    platform::install();
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("app_canvas"))
        .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .expect("the page has no #app_canvas");
    wasm_bindgen_futures::spawn_local(async move {
        let result = eframe::WebRunner::new()
            .start(canvas, eframe::WebOptions::default(), Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
            .await;
        if let Err(e) = result {
            log::error!("failed to start: {e:?}");
            if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("loading")) {
                el.set_text_content(Some("Two-Op FM Keys could not start in this browser."));
            }
            return;
        }
        if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("loading")) {
            el.remove();
        }
    });
}
