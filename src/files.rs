//! Saving and opening files: the system's file dialogs on desktop; on the web, a download for
//! saving and the browser's file picker for opening; on Android, the system's document picker.
//! Results that come later (an opened file, or on Android a save) arrive through [`take_done`].

use std::sync::Mutex;

/// The outcome of a save or an open that finished after its call returned.
pub enum Done {
    Opened(String, Vec<u8>),
    /// Only Android's saves finish later.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Saved(String),
    Failed(String),
}

static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());

pub(crate) fn put(d: Done) {
    if let Ok(mut q) = DONE.lock() {
        q.push(d);
    }
}

#[cfg(not(target_os = "android"))]
fn put_opened(r: Result<(String, Vec<u8>), String>) {
    put(match r {
        Ok((name, bytes)) => Done::Opened(name, bytes),
        Err(e) => Done::Failed(e),
    });
}

/// The oldest outcome not yet taken.
pub fn take_done() -> Option<Done> {
    DONE.lock().ok().and_then(|mut q| if q.is_empty() { None } else { Some(q.remove(0)) })
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod imp {
    use super::*;

    /// Ask where to save, then save. `Ok(None)` if the user cancelled.
    pub fn save(name: &str, kind: &str, exts: &[&str], bytes: &[u8]) -> Result<Option<String>, String> {
        let Some(path) = rfd::FileDialog::new().add_filter(kind, exts).set_file_name(name).save_file() else {
            return Ok(None);
        };
        std::fs::write(&path, bytes).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        Ok(Some(path.file_name().map_or(name.to_string(), |n| n.to_string_lossy().into_owned())))
    }

    pub fn open(kind: &str, exts: &[&str], _repaint: &egui::Context) {
        let Some(path) = rfd::FileDialog::new().add_filter(kind, exts).pick_file() else { return };
        let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        put_opened(std::fs::read(&path).map(|b| (name, b)).map_err(|e| format!("Could not open {}: {e}", path.display())));
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    fn doc() -> Option<web_sys::Document> {
        web_sys::window().and_then(|w| w.document())
    }

    /// Download the bytes as a file.
    pub fn save(name: &str, _kind: &str, _exts: &[&str], bytes: &[u8]) -> Result<Option<String>, String> {
        let fail = |_| "The browser would not save the file.".to_string();
        let arr = js_sys::Uint8Array::from(bytes);
        let opts = web_sys::BlobPropertyBag::new();
        opts.set_type("application/octet-stream");
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&js_sys::Array::of1(&arr), &opts).map_err(fail)?;
        let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(fail)?;
        let a: web_sys::HtmlAnchorElement = doc().ok_or("no document")?.create_element("a").map_err(fail)?.unchecked_into();
        a.set_href(&url);
        a.set_download(name);
        a.click();
        // Let the download start before the URL goes.
        let revoke = Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        });
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 10_000);
        }
        Ok(Some(name.to_string()))
    }

    /// Show the browser's file picker. Runs right after a click, while the page may still open one.
    pub fn open(_kind: &str, exts: &[&str], repaint: &egui::Context) {
        let Some(doc) = doc() else { return };
        let Ok(el) = doc.create_element("input") else { return };
        let input: web_sys::HtmlInputElement = el.unchecked_into();
        input.set_type("file");
        input.set_accept(&exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(","));
        let (inp, repaint) = (input.clone(), repaint.clone());
        let on_change = Closure::once_into_js(move || {
            let Some(file) = inp.files().and_then(|l| l.get(0)) else { return };
            let name = file.name();
            wasm_bindgen_futures::spawn_local(async move {
                let r = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await;
                put_opened(match r {
                    Ok(buf) => Ok((name, js_sys::Uint8Array::new(&buf).to_vec())),
                    Err(_) => Err(format!("Could not read {name}.")),
                });
                repaint.request_repaint();
            });
        });
        input.set_onchange(Some(on_change.unchecked_ref()));
        input.click();
    }
}

#[cfg(target_os = "android")]
mod imp {
    use super::*;

    fn mime(exts: &[&str]) -> &'static str {
        match exts.first() {
            Some(&"mid") | Some(&"midi") => "audio/midi",
            _ => "application/octet-stream",
        }
    }

    /// Show the system's "save as" picker; the result arrives later as [`Done::Saved`].
    pub fn save(name: &str, _kind: &str, exts: &[&str], bytes: &[u8]) -> Result<Option<String>, String> {
        crate::android::save_file(name, mime(exts), bytes)?;
        Ok(None)
    }

    /// Show the system's document picker; the file arrives later as [`Done::Opened`].
    pub fn open(_kind: &str, exts: &[&str], _repaint: &egui::Context) {
        if let Err(e) = crate::android::open_file(mime(exts)) {
            put(Done::Failed(e));
        }
    }
}

pub use imp::{open, save};
