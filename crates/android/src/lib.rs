//! The Android app's native library (`libfmkeys.so`). The NativeActivity in
//! `android/MainActivity.java` loads it and calls [`android_main`] on its own thread.

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: fm_keys::AndroidApp) {
    fm_keys::run_android(app);
}
