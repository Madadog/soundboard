//! Two-Op FM Keys: a two-operator FM synth on a multitouch keyboard, with an arpeggiator and a
//! piano roll. Runs as a desktop app and, built for wasm32, in the browser.

#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

use synth::{engine, presets};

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

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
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

#[cfg(target_arch = "wasm32")]
fn main() {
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
