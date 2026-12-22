//! What only the tablet itself can do. On a computer these are empty.

#[cfg(target_os = "android")]
mod real {
    use slint::android::android_activity::WindowManagerFlags;
    use slint::android::AndroidApp;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    static APP: OnceLock<AndroidApp> = OnceLock::new();

    pub fn meet(app: &AndroidApp) {
        let _ = APP.set(app.clone());
        // The decoder and the sound go through Java, so mpv has to be told where it lives.
        // SAFETY: the shape is that of FFmpeg's published header.
        unsafe {
            match libloading::Library::new("libavcodec.so") {
                Ok(l) => {
                    match l.get::<unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32>(b"av_jni_set_java_vm\0") {
                        Ok(f) => {
                            f(app.vm_as_ptr(), std::ptr::null_mut());
                        }
                        Err(e) => log::error!("av_jni_set_java_vm: {e}"),
                    }
                    std::mem::forget(l);
                }
                Err(e) => log::error!("libavcodec: {e}"),
            }
        }
    }

    /// While a film is on: the screen stays lit and the system's bars step aside.
    pub fn watching(on: bool) {
        let Some(app) = APP.get() else { return };
        let flag = WindowManagerFlags::KEEP_SCREEN_ON;
        let none = WindowManagerFlags::empty();
        if on { app.set_window_flags(flag, none) } else { app.set_window_flags(none, flag) }
        let inner = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            if let Err(e) = bars(&inner, on) {
                log::error!("bars: {e}");
            }
        }));
    }

    fn bars(app: &AndroidApp, hidden: bool) -> Result<(), jni::errors::Error> {
        use jni::{jni_sig, jni_str, objects::JObject, refs::Global, JValue};
        // SAFETY: both pointers are the running app's own.
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as _) };
        vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            let raw = app.activity_as_ptr() as jni::sys::jobject;
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
            let window = env.call_method(activity.as_ref(), jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
            let view = env.call_method(&window, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
            // Hidden, laid out behind the bars, and shown for a moment by a swipe from the edge.
            let flags = if hidden { 0x0002 | 0x0004 | 0x0100 | 0x0200 | 0x0400 | 0x1000 } else { 0x0100 | 0x0400 };
            env.call_method(&view, jni_str!("setSystemUiVisibility"), jni_sig!("(I)V"), &[JValue::Int(flags)])?;
            Ok(())
        })
    }
}

#[cfg(target_os = "android")]
pub use real::{meet, watching};

#[cfg(not(target_os = "android"))]
pub fn watching(_: bool) {}

/// The clock on the wall, `ahead` seconds from now: «10:45 م».
pub fn clock(ahead: f64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let at = (now as f64 + ahead.max(0.0)) as libc::time_t;
    // SAFETY: localtime_r writes only into `t`.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&at, &mut t);
        t
    };
    let hour = if t.tm_hour % 12 == 0 { 12 } else { t.tm_hour % 12 };
    format!("{hour}:{:02} {}", t.tm_min, if t.tm_hour < 12 { "ص" } else { "م" })
}
