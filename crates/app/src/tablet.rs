//! What only the tablet itself can do. On a computer these are empty.

#[cfg(target_os = "android")]
mod real {
    use slint::android::android_activity::WindowManagerFlags;
    use jni::{jni_sig, jni_str, objects::JObject, refs::Global, JValue};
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

    type Problem = jni::errors::Error;

    /// Runs `work` with the app's own activity; a Java problem is noted and goes no further.
    fn ask<T: Default>(app: &AndroidApp, what: &str, work: impl FnOnce(&mut jni::Env, &JObject) -> Result<T, Problem>) -> T {
        // SAFETY: both pointers are the running app's own.
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as _) };
        let done = vm.attach_current_thread(|env| -> Result<T, Problem> {
            let raw = app.activity_as_ptr() as jni::sys::jobject;
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
            let done = work(env, activity.as_ref());
            if done.is_err() {
                env.exception_clear();
            }
            done
        });
        done.unwrap_or_else(|e| {
            log::error!("{what}: {e}");
            T::default()
        })
    }

    const MUSIC: i32 = 3;

    /// How bright the screen is while a film is on, from 0 to 1.
    pub fn brightness() -> f32 {
        let Some(app) = APP.get() else { return 0.5 };
        let own: f32 = ask(app, "brightness", |env, activity| {
            let window = env.call_method(activity, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
            let looks = env.call_method(&window, jni_str!("getAttributes"), jni_sig!("()Landroid/view/WindowManager$LayoutParams;"), &[])?.l()?;
            env.get_field(&looks, jni_str!("screenBrightness"), jni_sig!("F"))?.f()
        });
        // Below zero the tablet's own setting rules, and its scale is not ours to read exactly.
        if own < 0.0 { 0.5 } else { own }
    }

    /// Below zero gives the screen back to the tablet's own setting.
    pub fn set_brightness(to: f32) {
        let Some(app) = APP.get() else { return };
        let inner = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            ask(&inner, "set brightness", |env, activity| {
                let window = env.call_method(activity, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
                let looks = env.call_method(&window, jni_str!("getAttributes"), jni_sig!("()Landroid/view/WindowManager$LayoutParams;"), &[])?.l()?;
                env.set_field(&looks, jni_str!("screenBrightness"), jni_sig!("F"), JValue::Float(to))?;
                env.call_method(&window, jni_str!("setAttributes"), jni_sig!("(Landroid/view/WindowManager$LayoutParams;)V"), &[JValue::Object(&looks)])?;
                Ok(())
            })
        }));
    }

    fn sound<'a>(env: &mut jni::Env<'a>, activity: &JObject) -> Result<(JObject<'a>, i32), Problem> {
        let name = env.new_string("audio")?;
        let manager = env.call_method(activity, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::Object(&name)])?.l()?;
        let most = env.call_method(&manager, jni_str!("getStreamMaxVolume"), jni_sig!("(I)I"), &[JValue::Int(MUSIC)])?.i()?;
        Ok((manager, most.max(1)))
    }

    pub fn volume() -> f32 {
        let Some(app) = APP.get() else { return 0.5 };
        ask(app, "volume", |env, activity| {
            let (manager, most) = sound(env, activity)?;
            let now = env.call_method(&manager, jni_str!("getStreamVolume"), jni_sig!("(I)I"), &[JValue::Int(MUSIC)])?.i()?;
            Ok(now as f32 / most as f32)
        })
    }

    pub fn set_volume(to: f32) {
        let Some(app) = APP.get() else { return };
        ask(app, "set volume", |env, activity| {
            let (manager, most) = sound(env, activity)?;
            let step = (to.clamp(0.0, 1.0) * most as f32).round() as i32;
            env.call_method(&manager, jni_str!("setStreamVolume"), jni_sig!("(III)V"), &[JValue::Int(MUSIC), JValue::Int(step), JValue::Int(0)])?;
            Ok(())
        })
    }

    /// The floating window: at once when `now`, and by itself on leaving the app when `alone`.
    pub fn float(now: bool, alone: bool) {
        let Some(app) = APP.get() else { return };
        let inner = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            ask(&inner, "float", |env, activity| {
                let class = env.find_class(jni_str!("android/app/PictureInPictureParams$Builder"))?;
                let made = env.new_object(&class, jni_sig!("()V"), &[])?;
                let class = env.find_class(jni_str!("android/util/Rational"))?;
                let shape = env.new_object(&class, jni_sig!("(II)V"), &[JValue::Int(16), JValue::Int(9)])?;
                env.call_method(&made, jni_str!("setAspectRatio"), jni_sig!("(Landroid/util/Rational;)Landroid/app/PictureInPictureParams$Builder;"), &[JValue::Object(&shape)])?;
                // Known from Android 12 on; before that the button is the only way.
                let class = env.find_class(jni_str!("android/os/Build$VERSION"))?;
                let version = env.get_static_field(&class, jni_str!("SDK_INT"), jni_sig!("I"))?.i()?;
                if version >= 31 {
                    env.call_method(&made, jni_str!("setAutoEnterEnabled"), jni_sig!("(Z)Landroid/app/PictureInPictureParams$Builder;"), &[JValue::Bool(alone)])?;
                }
                let how = env.call_method(&made, jni_str!("build"), jni_sig!("()Landroid/app/PictureInPictureParams;"), &[])?.l()?;
                if now {
                    env.call_method(activity, jni_str!("enterPictureInPictureMode"), jni_sig!("(Landroid/app/PictureInPictureParams;)Z"), &[JValue::Object(&how)])?;
                } else {
                    env.call_method(activity, jni_str!("setPictureInPictureParams"), jni_sig!("(Landroid/app/PictureInPictureParams;)V"), &[JValue::Object(&how)])?;
                }
                Ok(())
            })
        }));
    }

    /// Hands the address to another player on the tablet. False when there is none.
    pub fn open_elsewhere(address: &str) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "another player", |env, activity| {
            let words = env.new_string(address)?;
            let class = env.find_class(jni_str!("android/net/Uri"))?;
            let uri = env.call_static_method(&class, jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&words)])?.l()?;
            let (view, kind) = (env.new_string("android.intent.action.VIEW")?, env.new_string("video/*")?);
            let class = env.find_class(jni_str!("android/content/Intent"))?;
            let wish = env.new_object(&class, jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&view)])?;
            env.call_method(&wish, jni_str!("setDataAndType"), jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;"), &[JValue::Object(&uri), JValue::Object(&kind)])?;
            env.call_method(activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&wish)])?;
            Ok(true)
        })
    }

    /// The app's own folder among the tablet's pictures: the gallery sees it, and no permission is needed.
    pub fn gallery() -> Option<std::path::PathBuf> {
        let app = APP.get()?;
        ask(app, "gallery", |env, activity| {
            let list = env.call_method(activity, jni_str!("getExternalMediaDirs"), jni_sig!("()[Ljava/io/File;"), &[])?.l()?;
            let list = env.cast_local::<jni::objects::JObjectArray>(list)?;
            let first = list.get_element(env, 0)?;
            let path = env.call_method(&first, jni_str!("getAbsolutePath"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let path = env.cast_local::<jni::objects::JString>(path)?;
            Ok(Some(std::path::PathBuf::from(path.to_string())))
        })
    }

    fn bars(app: &AndroidApp, hidden: bool) -> Result<(), jni::errors::Error> {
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
pub use real::{brightness, float, gallery, meet, open_elsewhere, set_brightness, set_volume, volume, watching};

#[cfg(not(target_os = "android"))]
mod pretend {
    //! A computer has no such dials of ours; these keep the numbers, so the gestures can be tried.
    use std::sync::Mutex;
    static DIALS: Mutex<(f32, f32)> = Mutex::new((0.5, 0.5));

    pub fn brightness() -> f32 {
        DIALS.lock().map_or(0.5, |d| d.0)
    }
    pub fn set_brightness(to: f32) {
        if let (Ok(mut d), true) = (DIALS.lock(), to >= 0.0) {
            d.0 = to;
        }
    }
    pub fn volume() -> f32 {
        DIALS.lock().map_or(0.5, |d| d.1)
    }
    pub fn set_volume(to: f32) {
        if let Ok(mut d) = DIALS.lock() {
            d.1 = to;
        }
    }
    pub fn watching(_: bool) {}
    pub fn float(_: bool, _: bool) {}
    pub fn open_elsewhere(_: &str) -> bool {
        false
    }
    pub fn gallery() -> Option<std::path::PathBuf> {
        Some(std::env::temp_dir().join("mawj-shots"))
    }
}

#[cfg(not(target_os = "android"))]
pub use pretend::*;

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
