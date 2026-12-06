//! The Android side: starting the app inside the NativeActivity, keeping the screen on, the
//! screen's orientation, and the system's document pickers for MIDI files. The pickers live in
//! `android/MainActivity.java` (only Java can receive their results); it hands each result back
//! through `fileResult`, a native method registered here.

use std::ffi::c_void;
use std::sync::OnceLock;

pub use android_activity::AndroidApp;
use android_activity::WindowManagerFlags;
use jni::objects::{JByteArray, JObject, JString, JValue};
use jni::sys::jboolean;
use jni::{JNIEnv, JavaVM, NativeMethod};

use crate::files::{put, Done};

static APP: OnceLock<AndroidApp> = OnceLock::new();
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// Run the app until the activity ends.
pub fn run(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("fmkeys"),
    );
    let _ = APP.set(app.clone());
    if let Err(e) = with_env(|env, activity| {
        let class = env.get_object_class(activity)?;
        let methods = [NativeMethod {
            name: "fileResult".into(),
            sig: "(ZLjava/lang/String;[BLjava/lang/String;)V".into(),
            fn_ptr: file_result as *mut c_void,
        }];
        env.register_native_methods(&class, &methods)
    }) {
        log::warn!("file pickers unavailable: {e}");
    }
    let options = eframe::NativeOptions {
        android_app: Some(app.clone()),
        // A file, despite the field's docs.
        persistence_path: app.internal_data_path().map(|d| d.join("app.ron")),
        ..Default::default()
    };
    let r = eframe::run_native(
        "Two-Op FM Keys",
        options,
        Box::new(|cc| {
            let _ = CTX.set(cc.egui_ctx.clone());
            Ok(Box::new(crate::app::App::new(cc)))
        }),
    );
    if let Err(e) = r {
        log::error!("the app stopped: {e}");
    }
}

/// Keep the screen on while the song plays.
pub fn keep_awake(on: bool) {
    if let Some(app) = APP.get() {
        let (add, remove) = if on {
            (WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty())
        } else {
            (WindowManagerFlags::empty(), WindowManagerFlags::KEEP_SCREEN_ON)
        };
        app.set_window_flags(add, remove);
    }
}

/// Whether the screen is taller than wide, which picks the first keyboard layout.
pub fn portrait() -> bool {
    APP.get().is_some_and(|app| app.config().orientation() == ndk::configuration::Orientation::Port)
}

/// Run `f` with a JNI environment for this thread and the activity object. A Java exception
/// it leaves behind is logged and cleared.
fn with_env<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Result<T, String> {
    let app = APP.get().ok_or("The app has not started.")?;
    // SAFETY: android-activity hands out the process's JavaVM and a global reference to the
    // activity, both valid for as long as the activity lives.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let r = f(&mut env, &activity);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    r.map_err(|e| e.to_string())
}

/// Ask where to save `bytes`; the outcome arrives as [`Done::Saved`] or [`Done::Failed`].
pub fn save_file(name: &str, mime: &str, bytes: &[u8]) -> Result<(), String> {
    with_env(|env, activity| {
        let name = env.new_string(name)?;
        let mime = env.new_string(mime)?;
        let data = env.byte_array_from_slice(bytes)?;
        env.call_method(
            activity,
            "saveFile",
            "(Ljava/lang/String;Ljava/lang/String;[B)V",
            &[JValue::Object(&name), JValue::Object(&mime), JValue::Object(&data)],
        )?;
        Ok(())
    })
    .map_err(|e| format!("Could not save: {e}"))
}

/// Show the document picker; the file arrives as [`Done::Opened`].
pub fn open_file(mime: &str) -> Result<(), String> {
    with_env(|env, activity| {
        let mime = env.new_string(mime)?;
        env.call_method(activity, "openFile", "(Ljava/lang/String;)V", &[JValue::Object(&mime)])?;
        Ok(())
    })
    .map_err(|e| format!("Could not open a file: {e}"))
}

/// `MainActivity.fileResult(save, name, data, error)`: a picker finished. A null name with no
/// error means the user cancelled.
extern "system" fn file_result<'l>(
    mut env: JNIEnv<'l>,
    _this: JObject<'l>,
    save: jboolean,
    name: JString<'l>,
    data: JByteArray<'l>,
    error: JString<'l>,
) {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut string = |s: &JString| if s.is_null() { None } else { env.get_string(s).ok().map(String::from) };
        let (name, error) = (string(&name), string(&error));
        let done = match (error, name) {
            (Some(e), _) => Some(Done::Failed(e)),
            (None, None) => None,
            (None, Some(n)) if save != 0 => Some(Done::Saved(n)),
            (None, Some(n)) => Some(match env.convert_byte_array(&data) {
                Ok(bytes) => Done::Opened(n, bytes),
                Err(e) => Done::Failed(format!("Could not read {n}: {e}")),
            }),
        };
        if let Some(d) = done {
            put(d);
            if let Some(ctx) = CTX.get() {
                ctx.request_repaint();
            }
        }
    }));
    if r.is_err() {
        log::error!("fileResult panicked");
    }
}
