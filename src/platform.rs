//! Small platform helpers: a clock, and on the web the DOM hooks that need a real user
//! gesture (starting and resuming audio, full screen) or that egui does not report
//! (whether a pointer is a finger).

use std::sync::OnceLock;
use web_time::Instant;

static START: OnceLock<Instant> = OnceLock::new();

/// Seconds since the app started.
pub fn now() -> f64 {
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::{Cell, RefCell};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use web_sys::AudioContext;

    thread_local! {
        static TOUCH_POINTER: Cell<bool> = const { Cell::new(false) };
        static CTX: RefCell<Option<AudioContext>> = const { RefCell::new(None) };
        static WANT_FS: Cell<bool> = const { Cell::new(false) };
        static WAKE: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    }

    fn make_ctx() -> Option<AudioContext> {
        let opts = web_sys::AudioContextOptions::new();
        opts.set_latency_hint(&JsValue::from_str("interactive"));
        AudioContext::new_with_context_options(&opts).or_else(|_| AudioContext::new()).ok()
    }

    /// The page's one audio context, created on demand.
    pub fn audio_context() -> Option<AudioContext> {
        CTX.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = make_ctx();
            }
            c.clone()
        })
    }

    fn on_gesture() {
        // Creating or resuming audio only works inside a user gesture on some browsers.
        CTX.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = make_ctx();
            }
            if let Some(ctx) = c.as_ref() {
                if ctx.state() == web_sys::AudioContextState::Suspended {
                    let _ = ctx.resume();
                }
            }
        });
        if WANT_FS.with(|w| w.replace(false)) {
            toggle_fullscreen_now();
        }
    }

    fn toggle_fullscreen_now() {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
        if doc.fullscreen_element().is_some() {
            doc.exit_fullscreen();
        } else if let Some(el) = doc.document_element() {
            let _ = el.request_fullscreen();
        }
    }

    pub fn install() {
        let Some(win) = web_sys::window() else { return };
        let opts = web_sys::AddEventListenerOptions::new();
        opts.set_capture(true);
        opts.set_passive(true);
        let down = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(|e: web_sys::PointerEvent| {
            TOUCH_POINTER.with(|t| t.set(e.pointer_type() == "touch"));
        });
        let _ = win.add_event_listener_with_callback_and_add_event_listener_options("pointerdown", down.as_ref().unchecked_ref(), &opts);
        down.forget();
        for name in ["pointerdown", "pointerup", "touchend", "keydown", "click"] {
            let cb = Closure::<dyn FnMut(web_sys::Event)>::new(|_e: web_sys::Event| on_gesture());
            let _ = win.add_event_listener_with_callback_and_add_event_listener_options(name, cb.as_ref().unchecked_ref(), &opts);
            cb.forget();
        }
        // The page is never scrolled or zoomed by gestures.
        let prevent = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| e.prevent_default());
        let _ = win.add_event_listener_with_callback("gesturestart", prevent.as_ref().unchecked_ref());
        prevent.forget();
    }

    pub fn last_pointer_is_touch() -> bool {
        TOUCH_POINTER.with(|t| t.get())
    }

    pub fn request_fullscreen_toggle() {
        WANT_FS.with(|w| w.set(true));
    }

    pub fn fullscreen_available() -> bool {
        web_sys::window().and_then(|w| w.document()).map(|d| d.fullscreen_enabled()).unwrap_or(false)
    }

    pub fn coarse_pointer() -> bool {
        web_sys::window()
            .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
            .map(|m| m.matches())
            .unwrap_or(false)
    }

    pub fn portrait() -> bool {
        let Some(w) = web_sys::window() else { return false };
        let iw = w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1.0);
        let ih = w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(1.0);
        ih > iw * 1.05
    }

    /// Keep the screen on (while the piano roll plays).
    pub fn keep_awake(on: bool) {
        let Some(win) = web_sys::window() else { return };
        let nav = win.navigator();
        if on {
            if WAKE.with(|w| w.borrow().is_some()) {
                return;
            }
            let Ok(wl) = js_sys::Reflect::get(&nav, &JsValue::from_str("wakeLock")) else { return };
            if wl.is_undefined() {
                return;
            }
            let Ok(req) = js_sys::Reflect::get(&wl, &JsValue::from_str("request")) else { return };
            let Ok(req) = req.dyn_into::<js_sys::Function>() else { return };
            let Ok(p) = req.call1(&wl, &JsValue::from_str("screen")) else { return };
            let Ok(p) = p.dyn_into::<js_sys::Promise>() else { return };
            WAKE.with(|w| *w.borrow_mut() = Some(JsValue::NULL));
            wasm_bindgen_futures::spawn_local(async move {
                match wasm_bindgen_futures::JsFuture::from(p).await {
                    Ok(lock) => WAKE.with(|w| {
                        let mut w = w.borrow_mut();
                        if w.is_some() {
                            *w = Some(lock);
                        } else {
                            release(&lock);
                        }
                    }),
                    Err(_) => WAKE.with(|w| *w.borrow_mut() = None),
                }
            });
        } else if let Some(lock) = WAKE.with(|w| w.borrow_mut().take()) {
            release(&lock);
        }
    }

    fn release(lock: &JsValue) {
        if let Ok(f) = js_sys::Reflect::get(lock, &JsValue::from_str("release")) {
            if let Ok(f) = f.dyn_into::<js_sys::Function>() {
                let _ = f.call0(lock);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{audio_context, coarse_pointer, fullscreen_available, install, keep_awake, last_pointer_is_touch, portrait, request_fullscreen_toggle};

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod native {
    pub fn last_pointer_is_touch() -> bool {
        false
    }
    pub fn coarse_pointer() -> bool {
        false
    }
    pub fn keep_awake(_on: bool) {}
    /// Desktop windows open landscape.
    pub fn portrait() -> bool {
        false
    }
}
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub use native::*;

/// On Android every pointer is a finger (a mouse arrives as a touch too).
#[cfg(target_os = "android")]
mod native {
    pub fn last_pointer_is_touch() -> bool {
        true
    }
    pub fn coarse_pointer() -> bool {
        true
    }
    pub use crate::android::{keep_awake, portrait};
}
#[cfg(target_os = "android")]
pub use native::*;
