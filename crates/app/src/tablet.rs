//! What only the tablet itself can do. On a computer these are empty.

#[cfg(target_os = "android")]
mod real {
    use slint::android::android_activity::WindowManagerFlags;
    use jni::{jni_sig, jni_str, objects::JObject, refs::Global, JValue};
    use crate::downloads::State;
    use slint::android::AndroidApp;
    use std::ffi::c_void;
    use std::sync::RwLock;

    /// The window the system gave last. Leaving by the back key ends one and the next opening brings
    /// another into the same process, so the first must not be kept for good.
    struct Window(RwLock<Option<&'static AndroidApp>>);

    impl Window {
        fn get(&self) -> Option<&'static AndroidApp> {
            *self.0.read().unwrap_or_else(|e| e.into_inner())
        }
    }

    static APP: Window = Window(RwLock::new(None));

    pub fn meet(app: &AndroidApp) {
        *APP.0.write().unwrap_or_else(|e| e.into_inner()) = Some(Box::leak(Box::new(app.clone())));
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

    static PALE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// On a pale world the system's own signs are dark.
    pub fn pale(on: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        if PALE.swap(on, Relaxed) == on {
            return;
        }
        let Some(app) = APP.get() else { return };
        let inner = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            if let Err(e) = bars(&inner, false) {
                log::error!("bars: {e}");
            }
        }));
    }

    /// Keeps the screen lit and leaves its bars where they are.
    pub fn lit(on: bool) {
        let Some(app) = APP.get() else { return };
        let (flag, none) = (WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
        if on { app.set_window_flags(flag, none) } else { app.set_window_flags(none, flag) }
    }

    /// The country the tablet is set to, in two letters.
    pub fn country() -> String {
        let Some(app) = APP.get() else { return String::new() };
        ask(app, "country", |env, _| {
            let class = env.find_class(jni_str!("java/util/Locale"))?;
            let here = env.call_static_method(&class, jni_str!("getDefault"), jni_sig!("()Ljava/util/Locale;"), &[])?.l()?;
            let code = env.call_method(&here, jni_str!("getCountry"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let code = env.cast_local::<jni::objects::JString>(code)?;
            Ok(code.to_string())
        })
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

    fn service<'a>(env: &mut jni::Env<'a>, activity: &JObject) -> Result<JObject<'a>, Problem> {
        let name = env.new_string("download")?;
        env.call_method(activity, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::Object(&name)])?.l()
    }

    /// Asks the tablet's download service for a file; the number it answers with names the work.
    pub fn download(address: &str, headers: &[(String, String)], file: &str, title: &str, wifi_only: bool) -> Option<i64> {
        let app = APP.get()?;
        ask(app, "download", |env, activity| {
            let manager = service(env, activity)?;
            let words = env.new_string(address)?;
            let class = env.find_class(jni_str!("android/net/Uri"))?;
            let uri = env.call_static_method(&class, jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&words)])?.l()?;
            let class = env.find_class(jni_str!("android/app/DownloadManager$Request"))?;
            let wish = env.new_object(&class, jni_sig!("(Landroid/net/Uri;)V"), &[JValue::Object(&uri)])?;
            for (k, v) in headers {
                let (k, v) = (env.new_string(k)?, env.new_string(v)?);
                env.call_method(&wish, jni_str!("addRequestHeader"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/app/DownloadManager$Request;"), &[JValue::Object(&k), JValue::Object(&v)])?;
            }
            let title = env.new_string(title)?;
            env.call_method(&wish, jni_str!("setTitle"), jni_sig!("(Ljava/lang/CharSequence;)Landroid/app/DownloadManager$Request;"), &[JValue::Object(&title)])?;
            env.call_method(&wish, jni_str!("setNotificationVisibility"), jni_sig!("(I)Landroid/app/DownloadManager$Request;"), &[JValue::Int(1)])?;
            if wifi_only {
                env.call_method(&wish, jni_str!("setAllowedNetworkTypes"), jni_sig!("(I)Landroid/app/DownloadManager$Request;"), &[JValue::Int(2)])?;
            }
            let file = env.new_string(file)?;
            env.call_method(
                &wish,
                jni_str!("setDestinationInExternalFilesDir"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Landroid/app/DownloadManager$Request;"),
                &[JValue::Object(activity), JValue::Object(&JObject::null()), JValue::Object(&file)],
            )?;
            let id = env.call_method(&manager, jni_str!("enqueue"), jni_sig!("(Landroid/app/DownloadManager$Request;)J"), &[JValue::Object(&wish)])?.j()?;
            Ok(Some(id))
        })
    }

    /// How far a download has come: its state, what arrived, and the whole size when known.
    pub fn download_state(id: i64, _file: &str) -> Option<(State, i64, i64)> {
        let app = APP.get()?;
        ask(app, "download state", |env, activity| {
            let manager = service(env, activity)?;
            let class = env.find_class(jni_str!("android/app/DownloadManager$Query"))?;
            let query = env.new_object(&class, jni_sig!("()V"), &[])?;
            let ids = env.new_long_array(1)?;
            ids.set_region(env, 0, &[id])?;
            env.call_method(&query, jni_str!("setFilterById"), jni_sig!("([J)Landroid/app/DownloadManager$Query;"), &[JValue::Object(&ids)])?;
            let lines = env.call_method(&manager, jni_str!("query"), jni_sig!("(Landroid/app/DownloadManager$Query;)Landroid/database/Cursor;"), &[JValue::Object(&query)])?.l()?;
            let mut out = None;
            if env.call_method(&lines, jni_str!("moveToFirst"), jni_sig!("()Z"), &[])?.z()? {
                let mut numbers = [0i64; 3];
                for (n, name) in numbers.iter_mut().zip(["status", "bytes_so_far", "total_size"]) {
                    let name = env.new_string(name)?;
                    let at = env.call_method(&lines, jni_str!("getColumnIndex"), jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&name)])?.i()?;
                    *n = env.call_method(&lines, jni_str!("getLong"), jni_sig!("(I)J"), &[JValue::Int(at)])?.j()?;
                }
                let state = match numbers[0] {
                    1 => State::Waiting,
                    2 => State::Running,
                    4 => State::Paused,
                    8 => State::Done,
                    _ => State::Failed,
                };
                out = Some((state, numbers[1], numbers[2]));
            }
            env.call_method(&lines, jni_str!("close"), jni_sig!("()V"), &[])?;
            Ok(out)
        })
    }

    /// Stops it if it is still running, and removes the file.
    pub fn drop_download(id: i64, file: &str) {
        let Some(app) = APP.get() else { return };
        ask(app, "drop download", |env, activity| {
            let manager = service(env, activity)?;
            let ids = env.new_long_array(1)?;
            ids.set_region(env, 0, &[id])?;
            env.call_method(&manager, jni_str!("remove"), jni_sig!("([J)I"), &[JValue::Object(&ids)])?;
            Ok(())
        });
        if let Some(d) = downloads_folder() {
            let _ = std::fs::remove_file(d.join(file));
        }
    }

    /// Opens a page in the tablet's own browser.
    pub fn open_page(address: &str) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "browser", |env, activity| {
            let words = env.new_string(address)?;
            let class = env.find_class(jni_str!("android/net/Uri"))?;
            let uri = env.call_static_method(&class, jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&words)])?.l()?;
            let view = env.new_string("android.intent.action.VIEW")?;
            let class = env.find_class(jni_str!("android/content/Intent"))?;
            let wish = env.new_object(&class, jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"), &[JValue::Object(&view), JValue::Object(&uri)])?;
            env.call_method(activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&wish)])?;
            Ok(true)
        })
    }

    /// Whether what comes now is counted, as on a mobile network.
    pub fn metered() -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "metered", |env, activity| {
            let name = env.new_string("connectivity")?;
            let net = env.call_method(activity, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::Object(&name)])?.l()?;
            env.call_method(&net, jni_str!("isActiveNetworkMetered"), jni_sig!("()Z"), &[])?.z()
        })
    }

    /// Whether this is a television, which has a remote and no finger.
    pub fn television() -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "television", |env, activity| {
            let name = env.new_string("android.software.leanback")?;
            let store = env.call_method(activity, jni_str!("getPackageManager"), jni_sig!("()Landroid/content/pm/PackageManager;"), &[])?.l()?;
            env.call_method(&store, jni_str!("hasSystemFeature"), jni_sig!("(Ljava/lang/String;)Z"), &[JValue::Object(&name)])?.z()
        })
    }

    /// Hands words to whatever app the owner chooses.
    pub fn share(words: &str) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "share", |env, activity| {
            let (send, kind, extra, words) = (env.new_string("android.intent.action.SEND")?, env.new_string("text/plain")?, env.new_string("android.intent.extra.TEXT")?, env.new_string(words)?);
            let class = env.find_class(jni_str!("android/content/Intent"))?;
            let wish = env.new_object(&class, jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&send)])?;
            env.call_method(&wish, jni_str!("setType"), jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"), &[JValue::Object(&kind)])?;
            env.call_method(&wish, jni_str!("putExtra"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"), &[JValue::Object(&extra), JValue::Object(&words)])?;
            let none = JObject::null();
            let choose = env.call_static_method(&class, jni_str!("createChooser"), jni_sig!("(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;"), &[JValue::Object(&wish), JValue::Object(&none)])?.l()?;
            env.call_method(activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&choose)])?;
            Ok(true)
        })
    }

    /// One of our own Java classes: the activity's loader knows it, and a thread of ours does not.
    fn own_class<'a>(env: &mut jni::Env<'a>, activity: &JObject, name: &str) -> Result<jni::objects::JClass<'a>, Problem> {
        let loader = env.call_method(activity, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
        let name = env.new_string(name)?;
        let class = env.call_method(&loader, jni_str!("loadClass"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"), &[JValue::Object(&name)])?.l()?;
        env.cast_local::<jni::objects::JClass>(class)
    }

    /// A message on that day (2026-12-22), in the evening. The first one asks for the permission.
    pub fn remind(id: i32, day: &str, text: &str) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "remind", |env, activity| {
            let class = own_class(env, activity, "com.mawj.rust.Reminder")?;
            let (day, text) = (env.new_string(day)?, env.new_string(text)?);
            env.call_static_method(&class, jni_str!("set"), jni_sig!("(Landroid/app/Activity;ILjava/lang/String;Ljava/lang/String;)Z"), &[JValue::Object(activity), JValue::Int(id), JValue::Object(&day), JValue::Object(&text)])?.z()
        })
    }

    /// «المشهد» is drawn again; how many of them there are.
    pub fn scene_renew() -> i32 {
        let Some(app) = APP.get() else { return 0 };
        ask(app, "scene", |env, activity| {
            let class = own_class(env, activity, "com.mawj.rust.Scene")?;
            env.call_static_method(&class, jni_str!("renew"), jni_sig!("(Landroid/content/Context;)I"), &[JValue::Object(activity)])?.i()
        })
    }

    pub fn forget(id: i32) {
        let Some(app) = APP.get() else { return };
        ask(app, "forget", |env, activity| {
            let class = own_class(env, activity, "com.mawj.rust.Reminder")?;
            env.call_static_method(&class, jni_str!("drop"), jni_sig!("(Landroid/content/Context;I)V"), &[JValue::Object(activity), JValue::Int(id)])?;
            Ok(())
        })
    }

    /// Asks the screen for as many pictures in a second as the film has; 0 lets it be as it was.
    pub fn frame_rate(rate: f32) {
        static NOW: std::sync::Mutex<f32> = std::sync::Mutex::new(0.0);
        let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
        if *now == rate {
            return;
        }
        let Some(window) = APP.get().and_then(|a| a.native_window()) else { return log::info!("frame rate {rate}: no window") };
        // SAFETY: the function is asked for by its name, for systems before Android 11 do not have it, and
        // its shape is that of the published header.
        unsafe {
            let Ok(l) = libloading::Library::new("libandroid.so") else { return log::info!("frame rate {rate}: no library") };
            if let Ok(set) = l.get::<unsafe extern "C" fn(*mut c_void, f32, i8) -> i32>(b"ANativeWindow_setFrameRate\0") {
                let code = set(window.ptr().as_ptr().cast(), rate, 1);
                log::info!("frame rate {rate}: {code}");
                *now = rate;
            }
        }
    }

    /// How many pictures in a second the screen shows now.
    pub fn refresh() -> f64 {
        let Some(app) = APP.get() else { return 60.0 };
        let rate = ask(app, "refresh", |env, activity| {
            let windows = env.call_method(activity, jni_str!("getWindowManager"), jni_sig!("()Landroid/view/WindowManager;"), &[])?.l()?;
            let display = env.call_method(&windows, jni_str!("getDefaultDisplay"), jni_sig!("()Landroid/view/Display;"), &[])?.l()?;
            Ok(env.call_method(&display, jni_str!("getRefreshRate"), jni_sig!("()F"), &[])?.f()?)
        });
        if rate > 10.0 { f64::from(rate) } else { 60.0 }
    }

    /// Puts a picture behind the home screen (1), the lock screen (2) or both (3).
    pub fn wallpaper(path: &std::path::Path, which: i32) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "wallpaper", |env, activity| {
            let path = env.new_string(path.to_string_lossy())?;
            let picture = env.call_static_method(jni_str!("android/graphics/BitmapFactory"), jni_str!("decodeFile"), jni_sig!("(Ljava/lang/String;)Landroid/graphics/Bitmap;"), &[JValue::Object(&path)])?.l()?;
            if picture.is_null() {
                return Ok(false);
            }
            let keeper = env.call_static_method(jni_str!("android/app/WallpaperManager"), jni_str!("getInstance"), jni_sig!("(Landroid/content/Context;)Landroid/app/WallpaperManager;"), &[JValue::Object(activity)])?.l()?;
            let none = JObject::null();
            env.call_method(&keeper, jni_str!("setBitmap"), jni_sig!("(Landroid/graphics/Bitmap;Landroid/graphics/Rect;ZI)I"), &[JValue::Object(&picture), JValue::Object(&none), JValue::Bool(true.into()), JValue::Int(which)])?;
            Ok(true)
        })
    }

    /// What was copied last, when it is words. Read only when the owner presses «لصق».
    pub fn clipboard() -> String {
        let Some(app) = APP.get() else { return String::new() };
        ask(app, "clipboard", |env, activity| {
            let name = env.new_string("clipboard")?;
            let board = env.call_method(activity, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::Object(&name)])?.l()?;
            let clip = env.call_method(&board, jni_str!("getPrimaryClip"), jni_sig!("()Landroid/content/ClipData;"), &[])?.l()?;
            if clip.is_null() || env.call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])?.i()? == 0 {
                return Ok(String::new());
            }
            let item = env.call_method(&clip, jni_str!("getItemAt"), jni_sig!("(I)Landroid/content/ClipData$Item;"), &[JValue::Int(0)])?.l()?;
            let words = env.call_method(&item, jni_str!("coerceToText"), jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"), &[JValue::Object(activity)])?.l()?;
            if words.is_null() {
                return Ok(String::new());
            }
            let words = env.call_method(&words, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let words = env.cast_local::<jni::objects::JString>(words)?;
            Ok(words.to_string())
        })
    }

    /// Opens the system's own file window. What is picked lands in «picked» in the app's folder.
    pub fn pick_file(into: &std::path::Path) -> bool {
        pick(into, "file")
    }

    /// The same for a picture («image»), or for words that are spoken («speech»).
    pub fn pick(_into: &std::path::Path, what: &str) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "pick a file", |env, activity| {
            let class = env.find_class(jni_str!("android/content/Intent"))?;
            let intent = env.new_object(&class, jni_sig!("()V"), &[])?;
            let own = env.call_method(activity, jni_str!("getPackageName"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let name = env.new_string("com.mawj.rust.PickActivity")?;
            env.call_method(&intent, jni_str!("setClassName"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"), &[JValue::Object(&own), JValue::Object(&name)])?;
            let (word, what) = (env.new_string("what")?, env.new_string(what)?);
            env.call_method(&intent, jni_str!("putExtra"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"), &[JValue::Object(&word), JValue::Object(&what)])?;
            env.call_method(activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&intent)])?;
            Ok(true)
        })
    }

    /// Whether there is a system behind the app that hears and speaks.
    pub fn can_hear() -> bool {
        true
    }

    /// Reads words aloud; nothing is silence.
    pub fn speak(words: &str) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "speak", |env, activity| {
            // Our own class is known to the activity's loader, and not to a thread of ours.
            let class = env.call_method(activity, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
            let name = env.new_string("com.mawj.rust.Voice")?;
            let class = env.call_method(&class, jni_str!("loadClass"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"), &[JValue::Object(&name)])?.l()?;
            let class = env.cast_local::<jni::objects::JClass>(class)?;
            let words = env.new_string(words)?;
            env.call_static_method(&class, jni_str!("say"), jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"), &[JValue::Object(activity), JValue::Object(&words)])?;
            Ok(true)
        })
    }

    pub fn downloads_folder() -> Option<std::path::PathBuf> {
        APP.get()?.external_data_path()
    }

    /// Where a file of the owner's may be put to be found again, the best first.
    pub fn public_downloads() -> Vec<std::path::PathBuf> {
        ["/storage/emulated/0/Download".into()].into_iter().chain(gallery()).chain(downloads_folder()).collect()
    }

    // ------------------------------------------------------------ sounds

    struct Voices {
        pool: Global<JObject<'static>>,
        ids: Vec<i32>,
        sea: Option<Global<JObject<'static>>>,
    }

    static VOICES: std::sync::Mutex<Option<Voices>> = std::sync::Mutex::new(None);

    /// Makes the short sounds ready.
    pub fn sounds(files: &[std::path::PathBuf]) {
        let Some(app) = APP.get() else { return };
        let mut all = VOICES.lock().unwrap_or_else(|e| e.into_inner());
        if all.is_some() {
            return;
        }
        *all = ask(app, "sounds", |env, _| {
            // They follow the loudness of the system's own signs, not that of films.
            let looks = env.new_object(jni_str!("android/media/AudioAttributes$Builder"), jni_sig!("()V"), &[])?;
            env.call_method(&looks, jni_str!("setUsage"), jni_sig!("(I)Landroid/media/AudioAttributes$Builder;"), &[JValue::Int(13)])?;
            env.call_method(&looks, jni_str!("setContentType"), jni_sig!("(I)Landroid/media/AudioAttributes$Builder;"), &[JValue::Int(4)])?;
            let looks = env.call_method(&looks, jni_str!("build"), jni_sig!("()Landroid/media/AudioAttributes;"), &[])?.l()?;
            let maker = env.new_object(jni_str!("android/media/SoundPool$Builder"), jni_sig!("()V"), &[])?;
            env.call_method(&maker, jni_str!("setMaxStreams"), jni_sig!("(I)Landroid/media/SoundPool$Builder;"), &[JValue::Int(3)])?;
            env.call_method(&maker, jni_str!("setAudioAttributes"), jni_sig!("(Landroid/media/AudioAttributes;)Landroid/media/SoundPool$Builder;"), &[JValue::Object(&looks)])?;
            let pool = env.call_method(&maker, jni_str!("build"), jni_sig!("()Landroid/media/SoundPool;"), &[])?.l()?;
            let mut ids = Vec::new();
            for f in files {
                let path = env.new_string(f.to_string_lossy())?;
                ids.push(env.call_method(&pool, jni_str!("load"), jni_sig!("(Ljava/lang/String;I)I"), &[JValue::Object(&path), JValue::Int(1)])?.i()?);
            }
            log::info!("sounds {ids:?}");
            Ok(Some(Voices { pool: env.new_global_ref(&pool)?, ids, sea: None }))
        });
    }

    pub fn chime(which: usize, loud: f32) {
        let Some(app) = APP.get() else { return };
        let all = VOICES.lock().unwrap_or_else(|e| e.into_inner());
        let Some((v, id)) = all.as_ref().and_then(|v| Some((v, *v.ids.get(which)?))) else { return };
        ask(app, "chime", |env, _| {
            let l = JValue::Float(loud);
            let n = env.call_method(v.pool.as_ref(), jni_str!("play"), jni_sig!("(IFFIIF)I"), &[JValue::Int(id), l, l, JValue::Int(1), JValue::Int(0), JValue::Float(1.0)])?.i()?;
            log::info!("sound {which}: {n}");
            Ok(())
        })
    }

    /// The calm sea begins or ends; asked for again and again, it does nothing.
    pub fn sea(on: bool, file: &std::path::Path, loud: f32) {
        let Some(app) = APP.get() else { return };
        let mut all = VOICES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(v) = all.as_mut() else { return };
        match (on, v.sea.take()) {
            (false, Some(old)) => ask(app, "sea ends", |env, _| {
                env.call_method(old.as_ref(), jni_str!("release"), jni_sig!("()V"), &[])?;
                Ok(())
            }),
            (true, None) => {
                v.sea = ask(app, "sea", |env, _| {
                    let p = env.new_object(jni_str!("android/media/MediaPlayer"), jni_sig!("()V"), &[])?;
                    let path = env.new_string(file.to_string_lossy())?;
                    env.call_method(&p, jni_str!("setDataSource"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&path)])?;
                    env.call_method(&p, jni_str!("setLooping"), jni_sig!("(Z)V"), &[JValue::Bool(true.into())])?;
                    env.call_method(&p, jni_str!("setVolume"), jni_sig!("(FF)V"), &[JValue::Float(loud), JValue::Float(loud)])?;
                    env.call_method(&p, jni_str!("prepare"), jni_sig!("()V"), &[])?;
                    env.call_method(&p, jni_str!("start"), jni_sig!("()V"), &[])?;
                    log::info!("the sea is heard");
                    Ok(Some(env.new_global_ref(&p)?))
                });
            }
            (_, same) => v.sea = same,
        }
    }

    // ------------------------------------------------------------ fingers and evenings

    /// Whether this tablet knows a finger.
    pub fn has_finger() -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "finger", |env, activity| {
            let class = own_class(env, activity, "com.mawj.rust.Finger")?;
            env.call_static_method(&class, jni_str!("ready"), jni_sig!("(Landroid/app/Activity;)Z"), &[JValue::Object(activity)])?.z()
        })
    }

    /// Asks for a finger; the answer is picked up by `finger_said`.
    pub fn ask_finger(title: &str) -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "ask for a finger", |env, activity| {
            let class = own_class(env, activity, "com.mawj.rust.Finger")?;
            let title = env.new_string(title)?;
            env.call_static_method(&class, jni_str!("ask"), jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)Z"), &[JValue::Object(activity), JValue::Object(&title)])?.z()
        })
    }

    pub fn finger_said() -> Option<bool> {
        let app = APP.get()?;
        let said = ask(app, "finger said", |env, activity| {
            let class = own_class(env, activity, "com.mawj.rust.Finger")?;
            env.call_static_method(&class, jni_str!("said"), jni_sig!("()I"), &[])?.i()
        });
        (said != 0).then_some(said == 1)
    }

    /// Whether the owner has allowed words outside of the app; asking for that is left to when it is wanted.
    pub fn may_tell() -> bool {
        let Some(app) = APP.get() else { return false };
        ask(app, "may tell", |env, activity| {
            let name = env.new_string("notification")?;
            let board = env.call_method(activity, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::Object(&name)])?.l()?;
            env.call_method(&board, jni_str!("areNotificationsEnabled"), jni_sig!("()Z"), &[])?.z()
        })
    }

    // ------------------------------------------------------------ the film of an opening scene

    #[derive(Default)]
    struct Reel {
        /// The picture it fills, what it is drawn on, and the system's player.
        picture: Option<Global<JObject<'static>>>,
        player: Option<Global<JObject<'static>>>,
        runs: bool,
        gone: bool,
    }

    /// A short film from the package itself, played by the system into a picture of ours.
    pub struct Film(std::sync::Arc<std::sync::Mutex<Reel>>);

    impl Film {
        pub const OUTSIDE: bool = true;

        pub fn begin(rt: &tokio::runtime::Handle, name: &str, loud: f32) -> Film {
            let reel: std::sync::Arc<std::sync::Mutex<Reel>> = Default::default();
            let (mine, name) = (reel.clone(), name.to_string());
            rt.spawn_blocking(move || {
                let Some(app) = APP.get() else { return };
                let made = ask(app, "opening film", |env, activity| {
                    let picture = env.new_object(jni_str!("android/graphics/SurfaceTexture"), jni_sig!("(Z)V"), &[JValue::Bool(false.into())])?;
                    let surface = env.new_object(jni_str!("android/view/Surface"), jni_sig!("(Landroid/graphics/SurfaceTexture;)V"), &[JValue::Object(&picture)])?;
                    let looks = env.new_object(jni_str!("android/media/AudioAttributes$Builder"), jni_sig!("()V"), &[])?;
                    env.call_method(&looks, jni_str!("setUsage"), jni_sig!("(I)Landroid/media/AudioAttributes$Builder;"), &[JValue::Int(13)])?;
                    let looks = env.call_method(&looks, jni_str!("build"), jni_sig!("()Landroid/media/AudioAttributes;"), &[])?.l()?;
                    let assets = env.call_method(activity, jni_str!("getAssets"), jni_sig!("()Landroid/content/res/AssetManager;"), &[])?.l()?;
                    let able = Film::able(env).unwrap_or(false);
                    env.exception_clear();
                    log::info!("opening film: {}", if able { "whole" } else { "small" });
                    let name = env.new_string(format!("openers/{}{name}.mp4", if able { "" } else { "small/" }))?;
                    let file = env.call_method(&assets, jni_str!("openFd"), jni_sig!("(Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;"), &[JValue::Object(&name)])?.l()?;
                    let player = env.new_object(jni_str!("android/media/MediaPlayer"), jni_sig!("()V"), &[])?;
                    env.call_method(&player, jni_str!("setAudioAttributes"), jni_sig!("(Landroid/media/AudioAttributes;)V"), &[JValue::Object(&looks)])?;
                    env.call_method(&player, jni_str!("setDataSource"), jni_sig!("(Landroid/content/res/AssetFileDescriptor;)V"), &[JValue::Object(&file)])?;
                    env.call_method(&file, jni_str!("close"), jni_sig!("()V"), &[])?;
                    env.call_method(&player, jni_str!("setSurface"), jni_sig!("(Landroid/view/Surface;)V"), &[JValue::Object(&surface)])?;
                    env.call_method(&player, jni_str!("setVolume"), jni_sig!("(FF)V"), &[JValue::Float(loud), JValue::Float(loud)])?;
                    env.call_method(&player, jni_str!("prepare"), jni_sig!("()V"), &[])?;
                    Ok(Some((env.new_global_ref(&picture)?, env.new_global_ref(&player)?)))
                });
                let mut r = mine.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((picture, player)) = made {
                    r.picture = Some(picture);
                    r.player = Some(player);
                }
                if r.gone {
                    Film::drop_reel(app, &mut r);
                }
            });
            Film(reel)
        }

        /// Whether the tablet's own film decoder takes the large pictures sixty times a second.
        fn able(env: &mut jni::Env) -> Result<bool, Problem> {
            let list = env.new_object(jni_str!("android/media/MediaCodecList"), jni_sig!("(I)V"), &[JValue::Int(0)])?;
            let all = env.call_method(&list, jni_str!("getCodecInfos"), jni_sig!("()[Landroid/media/MediaCodecInfo;"), &[])?.l()?;
            let all = env.cast_local::<jni::objects::JObjectArray>(all)?;
            let kind = env.new_string("video/avc")?;
            for i in 0..all.len(env)? {
                let one = all.get_element(env, i)?;
                if env.call_method(&one, jni_str!("isEncoder"), jni_sig!("()Z"), &[])?.z()? {
                    continue;
                }
                let name = env.call_method(&one, jni_str!("getName"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
                let name = env.cast_local::<jni::objects::JString>(name)?.to_string().to_lowercase();
                // Those are the system's own, without any help from the machine.
                if ["c2.android.", "omx.google.", "goldfish", "secure", "low_latency"].iter().any(|w| name.contains(w)) {
                    continue;
                }
                let can = env.call_method(&one, jni_str!("getCapabilitiesForType"), jni_sig!("(Ljava/lang/String;)Landroid/media/MediaCodecInfo$CodecCapabilities;"), &[JValue::Object(&kind)]);
                let Ok(can) = can.and_then(|c| c.l()) else {
                    env.exception_clear();
                    continue;
                };
                let can = env.call_method(&can, jni_str!("getVideoCapabilities"), jni_sig!("()Landroid/media/MediaCodecInfo$VideoCapabilities;"), &[])?.l()?;
                if !can.is_null() && env.call_method(&can, jni_str!("areSizeAndRateSupported"), jni_sig!("(IID)Z"), &[JValue::Int(1920), JValue::Int(1504), JValue::Double(60.0)])?.z()? {
                    return Ok(true);
                }
            }
            Ok(false)
        }

        /// The newest picture, now in the texture of this number: its time, 0 before the first, and how it lies.
        pub fn look(&self, texture: u32) -> (i64, [f32; 16]) {
            let mut lies = [0.0; 16];
            (0..4).for_each(|i| lies[i * 5] = 1.0);
            let (Some(app), Ok(mut r)) = (APP.get(), self.0.try_lock()) else { return (0, lies) };
            let Some(picture) = r.picture.as_ref() else { return (0, lies) };
            let first = !r.runs;
            let player = if first { r.player.as_ref() } else { None };
            let time = ask(app, "opening picture", |env, _| {
                if first {
                    env.call_method(picture.as_ref(), jni_str!("attachToGLContext"), jni_sig!("(I)V"), &[JValue::Int(texture as i32)])?;
                    if let Some(p) = player {
                        env.call_method(p.as_ref(), jni_str!("start"), jni_sig!("()V"), &[])?;
                    }
                    return Ok(0);
                }
                env.call_method(picture.as_ref(), jni_str!("updateTexImage"), jni_sig!("()V"), &[])?;
                let m = env.new_float_array(16)?;
                env.call_method(picture.as_ref(), jni_str!("getTransformMatrix"), jni_sig!("([F)V"), &[JValue::Object(&m)])?;
                m.get_region(env, 0, &mut lies)?;
                env.call_method(picture.as_ref(), jni_str!("getTimestamp"), jni_sig!("()J"), &[])?.j()
            });
            r.runs = true;
            (time, lies)
        }

        pub fn hush(&self) {
            let (Some(app), Ok(r)) = (APP.get(), self.0.try_lock()) else { return };
            if let Some(p) = &r.player {
                ask(app, "hush", |env, _| {
                    env.call_method(p.as_ref(), jni_str!("setVolume"), jni_sig!("(FF)V"), &[JValue::Float(0.0), JValue::Float(0.0)])?;
                    Ok(())
                });
            }
        }

        pub fn still(&self, _: f32) -> Option<(i32, i32, Vec<u8>)> {
            None
        }

        pub fn end(self) {
            let Some(app) = APP.get() else { return };
            let mut r = self.0.lock().unwrap_or_else(|e| e.into_inner());
            r.gone = true;
            Film::drop_reel(app, &mut r);
        }

        fn drop_reel(app: &AndroidApp, r: &mut Reel) {
            let (picture, player) = (r.picture.take(), r.player.take());
            ask(app, "opening film ends", |env, _| {
                for one in [player, picture].into_iter().flatten() {
                    env.call_method(one.as_ref(), jni_str!("release"), jni_sig!("()V"), &[])?;
                }
                Ok(())
            })
        }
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
            let flags = if hidden { 0x0002 | 0x0004 | 0x0100 | 0x0200 | 0x0400 | 0x1000 } else { 0x0100 | 0x0400 | if PALE.load(std::sync::atomic::Ordering::Relaxed) { 0x2000 | 0x0010 } else { 0 } };
            env.call_method(&view, jni_str!("setSystemUiVisibility"), jni_sig!("(I)V"), &[JValue::Int(flags)])?;
            Ok(())
        })
    }
}

#[cfg(target_os = "android")]
pub use real::{brightness, can_hear, pick, speak, download, download_state, downloads_folder, drop_download, float, gallery, meet, clipboard, country, lit, open_elsewhere, open_page, pick_file, share, metered, pale, television, remind, forget, set_brightness, set_volume, volume, watching, frame_rate, refresh, wallpaper, public_downloads, sounds, chime, sea, has_finger, ask_finger, finger_said, may_tell, scene_renew, Film};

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
    /// On a computer the pictures of a film lie in a folder, for looking at the scenes while they are made.
    pub struct Film(Option<std::path::PathBuf>, std::time::Instant);
    impl Film {
        pub const OUTSIDE: bool = false;
        pub fn begin(_: &tokio::runtime::Handle, name: &str, _: f32) -> Film {
            Film(std::env::var("MAWJ_FILM").ok().map(|d| std::path::Path::new(&d).join(name)), std::time::Instant::now())
        }
        pub fn look(&self, _: u32) -> (i64, [f32; 16]) {
            let mut lies = [0.0; 16];
            (0..4).for_each(|i| lies[i * 5] = 1.0);
            (if self.0.is_some() { self.1.elapsed().as_nanos() as i64 } else { 0 }, lies)
        }
        pub fn hush(&self) {}
        pub fn still(&self, at: f32) -> Option<(i32, i32, Vec<u8>)> {
            let folder = self.0.as_ref()?;
            let bytes = (0..12).find_map(|back| std::fs::read(folder.join(format!("{:04}.jpg", ((at * 60.0) as i32 - back).max(1)))).ok())?;
            let p = mawj_core::picture::cover(&bytes, 960, 752, 0.0).ok()?;
            let line = 960 * 4;
            Some((960, 752, p.rgba.chunks(line).rev().flatten().copied().collect()))
        }
        pub fn end(self) {}
    }
    pub fn frame_rate(_: f32) {}
    pub fn refresh() -> f64 {
        60.0
    }
    pub fn wallpaper(path: &std::path::Path, _: i32) -> bool {
        path.exists()
    }
    pub fn watching(_: bool) {}
    pub fn public_downloads() -> Vec<std::path::PathBuf> {
        vec![std::env::temp_dir().join("mawj-shots").join("Download")]
    }
    pub fn sounds(_: &[std::path::PathBuf]) {}
    pub fn chime(which: usize, loud: f32) {
        log::info!("sound {which} at {loud}");
    }
    pub fn sea(_: bool, _: &std::path::Path, _: f32) {}
    pub fn has_finger() -> bool {
        std::env::var("MAWJ_FINGER").is_ok()
    }
    pub fn ask_finger(_: &str) -> bool {
        has_finger()
    }
    pub fn finger_said() -> Option<bool> {
        Some(true)
    }
    pub fn may_tell() -> bool {
        true
    }
    pub fn lit(_: bool) {}
    pub fn scene_renew() -> i32 {
        0
    }
    pub fn country() -> String {
        "SA".into()
    }

    use crate::downloads::State;

    pub fn downloads_folder() -> Option<std::path::PathBuf> {
        Some(std::env::temp_dir().join("mawj-downloads"))
    }
    /// On a computer curl plays the part of the tablet's service.
    pub fn download(address: &str, headers: &[(String, String)], file: &str, _title: &str, _wifi: bool) -> Option<i64> {
        let folder = downloads_folder()?;
        std::fs::create_dir_all(&folder).ok()?;
        let mut c = std::process::Command::new("curl");
        c.args(["-sfL", "--limit-rate", "12M", "-o"]).arg(folder.join(format!("{file}.part"))).arg(address);
        for (k, v) in headers {
            c.args(["-H", &format!("{k}: {v}")]);
        }
        let mut child = c.spawn().ok()?;
        let id = child.id() as i64;
        let (from, to) = (folder.join(format!("{file}.part")), folder.join(file));
        std::thread::spawn(move || {
            if child.wait().is_ok_and(|s| s.success()) {
                let _ = std::fs::rename(from, to);
            } else {
                let _ = std::fs::remove_file(from);
            }
        });
        Some(id)
    }
    pub fn download_state(_: i64, file: &str) -> Option<(State, i64, i64)> {
        let folder = downloads_folder()?;
        let size = |p: std::path::PathBuf| std::fs::metadata(p).ok().map(|m| m.len() as i64);
        if let Some(n) = size(folder.join(file)) {
            return Some((State::Done, n, n));
        }
        size(folder.join(format!("{file}.part"))).map(|n| (State::Running, n, 0))
    }
    pub fn drop_download(_: i64, file: &str) {
        if let Some(d) = downloads_folder() {
            let _ = std::fs::remove_file(d.join(file));
        }
    }
    pub fn float(_: bool, _: bool) {}
    pub fn open_elsewhere(_: &str) -> bool {
        false
    }
    pub fn metered() -> bool {
        false
    }
    pub fn pale(_: bool) {}
    pub fn television() -> bool {
        std::env::var("MAWJ_TV").is_ok()
    }
    pub fn share(_: &str) -> bool {
        false
    }
    pub fn remind(_: i32, _: &str, _: &str) -> bool {
        true
    }
    pub fn forget(_: i32) {}
    pub fn open_page(_: &str) -> bool {
        false
    }
    pub fn clipboard() -> String {
        std::env::var("MAWJ_CLIPBOARD").unwrap_or_default()
    }
    /// The preview takes the file named in MAWJ_PICK.
    pub fn can_hear() -> bool {
        true
    }
    pub fn speak(_: &str) -> bool {
        true
    }
    pub fn pick(into: &std::path::Path, _: &str) -> bool {
        pick_file(into)
    }
    pub fn pick_file(into: &std::path::Path) -> bool {
        let Ok(from) = std::env::var("MAWJ_PICK") else { return false };
        // A moment later, as when someone looks for it.
        let into = into.to_path_buf();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let _ = std::fs::create_dir_all(&into).and_then(|_| std::fs::copy(from, into.join("file"))).and_then(|_| std::fs::write(into.join("done"), ""));
        });
        true
    }
    pub fn gallery() -> Option<std::path::PathBuf> {
        Some(std::env::temp_dir().join("mawj-shots"))
    }
}

#[cfg(not(target_os = "android"))]
pub use pretend::*;

/// The clock on the wall at a moment that many seconds from now; it may be past.
pub fn clock_at(from_now: i64) -> String {
    told(from_now as f64)
}

/// The clock on the wall, `ahead` seconds from now: «10:45 م».
pub fn clock(ahead: f64) -> String {
    told(ahead.max(0.0))
}

fn told(ahead: f64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let at = (now as f64 + ahead) as libc::time_t;
    // SAFETY: localtime_r writes only into `t`.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&at, &mut t);
        t
    };
    let hour = if t.tm_hour % 12 == 0 { 12 } else { t.tm_hour % 12 };
    format!("{hour}:{:02} {}", t.tm_min, if t.tm_hour < 12 { "ص" } else { "م" })
}
