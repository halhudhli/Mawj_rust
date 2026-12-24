//! A drawing context beside the interface's own. Both see the same textures, so a picture drawn on
//! the player's thread is shown by the interface without being copied.

use libloading::Library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::sync::OnceLock;

type Ptr = *mut c_void;

macro_rules! egl {
    ($($field:ident $name:literal: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        pub struct Egl { $($field: unsafe extern "C" fn($($t),*) $(-> $r)?,)* _lib: Library }
        fn load(lib: Library) -> Result<Egl, String> {
            // SAFETY: the shapes are those of the EGL standard.
            unsafe { Ok(Egl { $($field: *lib.get(concat!($name, "\0").as_bytes()).map_err(|e| e.to_string())?,)* _lib: lib }) }
        }
    };
}

egl! {
    current_display "eglGetCurrentDisplay": fn() -> Ptr;
    current_context "eglGetCurrentContext": fn() -> Ptr;
    query_context "eglQueryContext": fn(Ptr, Ptr, c_int, *mut c_int) -> c_uint;
    query_api "eglQueryAPI": fn() -> c_uint;
    query_string "eglQueryString": fn(Ptr, c_int) -> *const c_char;
    bind_api "eglBindAPI": fn(c_uint) -> c_uint;
    choose_config "eglChooseConfig": fn(Ptr, *const c_int, *mut Ptr, c_int, *mut c_int) -> c_uint;
    create_context "eglCreateContext": fn(Ptr, Ptr, Ptr, *const c_int) -> Ptr;
    create_pbuffer "eglCreatePbufferSurface": fn(Ptr, Ptr, *const c_int) -> Ptr;
    make_current "eglMakeCurrent": fn(Ptr, Ptr, Ptr, Ptr) -> c_uint;
    destroy_context "eglDestroyContext": fn(Ptr, Ptr) -> c_uint;
    destroy_surface "eglDestroySurface": fn(Ptr, Ptr) -> c_uint;
    proc_address "eglGetProcAddress": fn(*const c_char) -> Ptr;
    get_error "eglGetError": fn() -> c_int;
}

const NONE: c_int = 0x3038;
const CONFIG_ID: c_int = 0x3028;
const CLIENT_VERSION: c_int = 0x3098;
const EXTENSIONS: c_int = 0x3055;
const OPENGL_ES: c_uint = 0x30A0;

pub fn egl() -> Result<&'static Egl, String> {
    static EGL: OnceLock<Result<Egl, String>> = OnceLock::new();
    EGL.get_or_init(|| {
        let mut why = String::new();
        for name in ["libEGL.so.1", "libEGL.so"] {
            // SAFETY: loading the system's EGL.
            match unsafe { Library::new(name) } {
                Ok(l) => return load(l),
                Err(e) => why = e.to_string(),
            }
        }
        Err(why)
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// The interface's context, as seen from its own thread while it is drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shared {
    display: usize,
    context: usize,
    config: c_int,
    version: c_int,
    api: c_uint,
}

impl Shared {
    /// Must be called on the interface's thread with its context current.
    pub fn here() -> Result<Shared, String> {
        let e = egl()?;
        // SAFETY: plain queries.
        unsafe {
            let (display, context) = ((e.current_display)(), (e.current_context)());
            if display.is_null() || context.is_null() {
                return Err("no current EGL context".into());
            }
            let (mut config, mut version) = (0, 0);
            (e.query_context)(display, context, CONFIG_ID, &mut config);
            (e.query_context)(display, context, CLIENT_VERSION, &mut version);
            Ok(Shared { display: display as usize, context: context as usize, config, version: version.max(2), api: (e.query_api)() })
        }
    }
}

/// The player's own context. It belongs to the thread that made it.
pub struct Context {
    egl: &'static Egl,
    display: Ptr,
    context: Ptr,
    surface: Ptr,
}

impl Context {
    pub fn beside(s: Shared) -> Result<Context, String> {
        let egl = egl()?;
        let display = s.display as Ptr;
        // SAFETY: the display is the interface's and outlives the app's window.
        unsafe {
            (egl.bind_api)(s.api);
            let find = |attrs: &[c_int]| {
                let (mut config, mut n) = (std::ptr::null_mut(), 0);
                (egl.choose_config)(display, attrs.as_ptr(), &mut config, 1, &mut n);
                (n > 0).then_some(config)
            };
            let config = find(&[CONFIG_ID, s.config, NONE]).ok_or("the interface's EGL config was not found")?;
            let wanted: &[c_int] = if s.api == OPENGL_ES { &[CLIENT_VERSION, s.version, NONE] } else { &[NONE] };
            let context = (egl.create_context)(display, config, s.context as Ptr, wanted.as_ptr());
            if context.is_null() {
                return Err(format!("eglCreateContext {:#x}", (egl.get_error)()));
            }
            let ext = (egl.query_string)(display, EXTENSIONS);
            let bare = !ext.is_null() && CStr::from_ptr(ext).to_string_lossy().contains("EGL_KHR_surfaceless_context");
            let surface = if bare { std::ptr::null_mut() } else { (egl.create_pbuffer)(display, config, [0x3057, 1, 0x3056, 1, NONE].as_ptr()) };
            let me = Context { egl, display, context, surface };
            if (egl.make_current)(display, surface, surface, context) == 0 {
                return Err(format!("eglMakeCurrent {:#x}", (egl.get_error)()));
            }
            Ok(me)
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: made by this value and used by no one else.
        unsafe {
            (self.egl.make_current)(self.display, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if !self.surface.is_null() {
                (self.egl.destroy_surface)(self.display, self.surface);
            }
            (self.egl.destroy_context)(self.display, self.context);
        }
    }
}

pub unsafe extern "C" fn address(_: *mut c_void, name: *const c_char) -> *mut c_void {
    match egl() {
        Ok(e) => unsafe { (e.proc_address)(name) },
        Err(_) => std::ptr::null_mut(),
    }
}

macro_rules! gl {
    ($($field:ident $name:literal: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        pub struct Gl { $(pub $field: unsafe extern "C" fn($($t),*) $(-> $r)?,)* }
        impl Gl {
            /// With a context current on this thread.
            pub fn load() -> Result<Gl, String> {
                // SAFETY: each address is checked and has the shape of the OpenGL ES standard.
                unsafe {
                    Ok(Gl { $($field: {
                        let p = address(std::ptr::null_mut(), concat!($name, "\0").as_ptr().cast());
                        if p.is_null() { return Err(concat!($name, " is missing").into()); }
                        std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($t),*) $(-> $r)?>(p)
                    },)* })
                }
            }
        }
    };
}

gl! {
    gen_textures "glGenTextures": fn(c_int, *mut c_uint);
    delete_textures "glDeleteTextures": fn(c_int, *const c_uint);
    bind_texture "glBindTexture": fn(c_uint, c_uint);
    tex_image "glTexImage2D": fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
    tex_parameter "glTexParameteri": fn(c_uint, c_uint, c_int);
    gen_framebuffers "glGenFramebuffers": fn(c_int, *mut c_uint);
    delete_framebuffers "glDeleteFramebuffers": fn(c_int, *const c_uint);
    bind_framebuffer "glBindFramebuffer": fn(c_uint, c_uint);
    framebuffer_texture "glFramebufferTexture2D": fn(c_uint, c_uint, c_uint, c_uint, c_int);
    framebuffer_status "glCheckFramebufferStatus": fn(c_uint) -> c_uint;
    finish "glFinish": fn();
    get_error "glGetError": fn() -> c_uint;
    read_pixels "glReadPixels": fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void);
    blit "glBlitFramebuffer": fn(c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint);
    get_integer "glGetIntegerv": fn(c_uint, *mut c_int);
    is_enabled "glIsEnabled": fn(c_uint) -> u8;
    enable "glEnable": fn(c_uint);
    disable "glDisable": fn(c_uint);
}
