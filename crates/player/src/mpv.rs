//! The few functions of libmpv the player needs, found at run time.

use libloading::Library;
use std::ffi::{c_char, c_double, c_int, c_void, CStr, CString};
use std::sync::OnceLock;

pub type Handle = *mut c_void;
pub type RenderContext = *mut c_void;

#[repr(C)]
pub struct Event {
    pub id: c_int,
    pub error: c_int,
    pub user: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct EventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct EventEndFile {
    pub reason: c_int,
    pub error: c_int,
}

#[repr(C)]
pub struct EventLog {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub level_number: c_int,
}

#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct GlInit {
    pub get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub context: *mut c_void,
}

/// What the next picture is: bit 1 says it is the last one drawn again.
#[repr(C)]
#[derive(Default)]
pub struct FrameInfo {
    pub flags: u64,
    pub target: i64,
}

#[repr(C)]
pub struct GlTarget {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

pub mod event {
    pub const NONE: i32 = 0;
    pub const SHUTDOWN: i32 = 1;
    pub const LOG: i32 = 2;
    pub const START_FILE: i32 = 6;
    pub const END_FILE: i32 = 7;
    pub const FILE_LOADED: i32 = 8;
    pub const PLAYBACK_RESTART: i32 = 21;
    pub const PROPERTY: i32 = 22;
}

pub mod format {
    pub const NONE: i32 = 0;
    pub const STRING: i32 = 1;
    pub const FLAG: i32 = 3;
    pub const DOUBLE: i32 = 5;
}

pub mod param {
    pub const END: i32 = 0;
    pub const API_TYPE: i32 = 1;
    pub const GL_INIT: i32 = 2;
    pub const GL_TARGET: i32 = 3;
    pub const FLIP_Y: i32 = 4;
    pub const NEXT_FRAME_INFO: i32 = 11;
    pub const BLOCK: i32 = 12;
    pub const SW_SIZE: i32 = 17;
    pub const SW_FORMAT: i32 = 18;
    pub const SW_STRIDE: i32 = 19;
    pub const SW_POINTER: i32 = 20;
}

macro_rules! functions {
    ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        pub struct Api { $(pub $name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* _lib: Library }
        fn load(lib: Library) -> Result<Api, String> {
            // SAFETY: the names and shapes below are those of mpv's published client headers.
            unsafe {
                Ok(Api {
                    $($name: *lib.get(concat!("mpv_", stringify!($name), "\0").as_bytes()).map_err(|e| e.to_string())?,)*
                    _lib: lib,
                })
            }
        }
    };
}

functions! {
    create: fn() -> Handle;
    initialize: fn(Handle) -> c_int;
    terminate_destroy: fn(Handle);
    set_option_string: fn(Handle, *const c_char, *const c_char) -> c_int;
    set_property_string: fn(Handle, *const c_char, *const c_char) -> c_int;
    command_async: fn(Handle, u64, *const *const c_char) -> c_int;
    observe_property: fn(Handle, u64, *const c_char, c_int) -> c_int;
    request_log_messages: fn(Handle, *const c_char) -> c_int;
    wait_event: fn(Handle, c_double) -> *mut Event;
    wakeup: fn(Handle);
    error_string: fn(c_int) -> *const c_char;
    render_context_create: fn(*mut RenderContext, Handle, *mut RenderParam) -> c_int;
    render_context_render: fn(RenderContext, *mut RenderParam) -> c_int;
    render_context_get_info: fn(RenderContext, RenderParam) -> c_int;
    render_context_update: fn(RenderContext) -> u64;
    render_context_set_update_callback: fn(RenderContext, unsafe extern "C" fn(*mut c_void), *mut c_void);
    render_context_free: fn(RenderContext);
}

pub fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let mut why = String::new();
        for name in ["libmpv.so", "libmpv.so.2"] {
            // SAFETY: libmpv has no unsafe start-up code.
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

/// Text for mpv; a stray NUL would cut it, so it is taken out.
pub fn text(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// # Safety
/// `p` must be null or a NUL-ended string.
pub unsafe fn read(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}
