//! A scene that lies over the page while the app opens. The page is drawn first, as always; it is then
//! copied from the screen and handed to the scene, which gives it back at its end, untouched.

use crate::gl::address;
use std::ffi::{c_char, c_int, c_uint, c_void, CString};

type Ptr = *mut c_void;

macro_rules! gl {
    ($($field:ident $name:literal: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        struct Gl { $($field: unsafe extern "C" fn($($t),*) $(-> $r)?,)* }
        impl Gl {
            fn load() -> Result<Gl, String> {
                // SAFETY: each address is checked and has the shape of the OpenGL ES 3 standard.
                unsafe {
                    Ok(Gl { $($field: {
                        let p = address(std::ptr::null_mut(), concat!($name, "\0").as_ptr().cast());
                        if p.is_null() { return Err(concat!($name, " is missing").into()); }
                        std::mem::transmute::<Ptr, unsafe extern "C" fn($($t),*) $(-> $r)?>(p)
                    },)* })
                }
            }
        }
    };
}

gl! {
    create_shader "glCreateShader": fn(c_uint) -> c_uint;
    shader_source "glShaderSource": fn(c_uint, c_int, *const *const c_char, *const c_int);
    compile_shader "glCompileShader": fn(c_uint);
    shader_said "glGetShaderiv": fn(c_uint, c_uint, *mut c_int);
    shader_log "glGetShaderInfoLog": fn(c_uint, c_int, *mut c_int, *mut c_char);
    delete_shader "glDeleteShader": fn(c_uint);
    create_program "glCreateProgram": fn() -> c_uint;
    attach "glAttachShader": fn(c_uint, c_uint);
    link "glLinkProgram": fn(c_uint);
    program_said "glGetProgramiv": fn(c_uint, c_uint, *mut c_int);
    delete_program "glDeleteProgram": fn(c_uint);
    use_program "glUseProgram": fn(c_uint);
    place "glGetUniformLocation": fn(c_uint, *const c_char) -> c_int;
    set_i "glUniform1i": fn(c_int, c_int);
    set_f "glUniform1f": fn(c_int, f32);
    set_2f "glUniform2f": fn(c_int, f32, f32);
    set_m "glUniformMatrix4fv": fn(c_int, c_int, u8, *const f32);
    gen_textures "glGenTextures": fn(c_int, *mut c_uint);
    delete_textures "glDeleteTextures": fn(c_int, *const c_uint);
    active "glActiveTexture": fn(c_uint);
    bind_texture "glBindTexture": fn(c_uint, c_uint);
    bind_sampler "glBindSampler": fn(c_uint, c_uint);
    tex_image "glTexImage2D": fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
    tex_parameter "glTexParameteri": fn(c_uint, c_uint, c_int);
    copy_tex "glCopyTexSubImage2D": fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_int, c_int);
    mipmap "glGenerateMipmap": fn(c_uint);
    gen_arrays "glGenVertexArrays": fn(c_int, *mut c_uint);
    delete_arrays "glDeleteVertexArrays": fn(c_int, *const c_uint);
    bind_array "glBindVertexArray": fn(c_uint);
    draw "glDrawArrays": fn(c_uint, c_int, c_int);
    viewport "glViewport": fn(c_int, c_int, c_int, c_int);
    get "glGetIntegerv": fn(c_uint, *mut c_int);
    is_enabled "glIsEnabled": fn(c_uint) -> u8;
    enable "glEnable": fn(c_uint);
    disable "glDisable": fn(c_uint);
    color_mask "glColorMask": fn(u8, u8, u8, u8);
    masks "glGetBooleanv": fn(c_uint, *mut u8);
    pixel_store "glPixelStorei": fn(c_uint, c_int);
    bind_buffer "glBindBuffer": fn(c_uint, c_uint);
    bind_framebuffer "glBindFramebuffer": fn(c_uint, c_uint);
    get_error "glGetError": fn() -> c_uint;
}

const FLAT: c_uint = 0x0DE1;
/// A picture that comes straight from the tablet's film decoder.
const OUTSIDE: c_uint = 0x8D65;
const UNITS: c_uint = 4;
const NOISE: usize = 256;

/// What the interface's own painter has set, given back to it when the scene is drawn.
struct Before {
    program: c_int,
    unit: c_int,
    textures: [(c_int, c_int, c_int); UNITS as usize],
    array: c_int,
    buffer: c_int,
    unpack: [c_int; 5],
    unpack_buffer: c_int,
    view: [c_int; 4],
    on: [(c_uint, bool); 5],
    colors: [u8; 4],
    read: c_int,
}

const UNPACK: [c_uint; 5] = [0x0CF5, 0x0CF2, 0x0CF3, 0x0CF4, 0x806E];

pub struct Veil {
    gl: Gl,
    program: c_uint,
    array: c_uint,
    /// The film, the page, the noise and the posters.
    textures: [c_uint; 4],
    page: (i32, i32),
    outside: bool,
    posters: i32,
    shrink: bool,
}

/// One moment of the scene.
pub struct Moment {
    pub time: f32,
    /// How far the page itself has come through, from 0 to 1.
    pub page: f32,
    /// From 0 in the dark to 1.
    pub light: f32,
    pub matrix: [f32; 16],
}

impl Veil {
    /// On the interface's thread with its context current. `outside`: the film comes from the tablet's decoder.
    /// `shrink`: the scene asks for the colours of the page as a whole.
    pub fn new(scene: &str, outside: bool, shrink: bool) -> Result<Veil, String> {
        let gl = Gl::load()?;
        // SAFETY: a context is current, and everything made here is deleted in `end`.
        unsafe {
            while (gl.get_error)() != 0 {}
            let before = Veil::before(&gl);
            let made = Veil::make(gl, scene, outside, shrink);
            match made {
                Ok(v) => {
                    Veil::restore(&v.gl, &before);
                    Ok(v)
                }
                Err((gl, e)) => {
                    Veil::restore(&gl, &before);
                    Err(e)
                }
            }
        }
    }

    unsafe fn make(gl: Gl, scene: &str, outside: bool, shrink: bool) -> Result<Veil, (Gl, String)> {
        unsafe {
            let head = if outside { "#version 300 es\n#extension GL_OES_EGL_image_external_essl3 : require\nprecision highp float;\nuniform samplerExternalOES V;\n" } else { "#version 300 es\nprecision highp float;\nuniform sampler2D V;\n" };
            let points = "#version 300 es\nvoid main() { vec2 p = vec2(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1.); gl_Position = vec4(p, 0., 1.); }";
            let program = (gl.create_program)();
            for (kind, text) in [(0x8B31, points.to_string()), (0x8B30, format!("{head}{scene}"))] {
                let shader = (gl.create_shader)(kind);
                let text = CString::new(text).unwrap_or_default();
                (gl.shader_source)(shader, 1, &text.as_ptr(), std::ptr::null());
                (gl.compile_shader)(shader);
                let mut ok = 0;
                (gl.shader_said)(shader, 0x8B81, &mut ok);
                if ok == 0 {
                    let mut said = vec![0u8; 2000];
                    let mut n = 0;
                    (gl.shader_log)(shader, 2000, &mut n, said.as_mut_ptr().cast());
                    said.truncate(n.max(0) as usize);
                    (gl.delete_shader)(shader);
                    (gl.delete_program)(program);
                    return Err((gl, String::from_utf8_lossy(&said).into_owned()));
                }
                (gl.attach)(program, shader);
                (gl.delete_shader)(shader);
            }
            (gl.link)(program);
            let mut ok = 0;
            (gl.program_said)(program, 0x8B82, &mut ok);
            if ok == 0 {
                (gl.delete_program)(program);
                return Err((gl, "the scene was not put together".into()));
            }
            let (mut array, mut textures) = (0, [0; 4]);
            (gl.gen_arrays)(1, &mut array);
            (gl.gen_textures)(4, textures.as_mut_ptr());
            let film = if outside { OUTSIDE } else { FLAT };
            for (i, kind) in [film, FLAT, FLAT, FLAT].into_iter().enumerate() {
                (gl.active)(0x84C0 + i as c_uint);
                (gl.bind_texture)(kind, textures[i]);
                let wrap = if i == 2 { 0x2901 } else { 0x812F };
                for (k, v) in [(0x2801, if i == 1 && shrink { 0x2703 } else { 0x2601 }), (0x2800, 0x2601), (0x2802, wrap), (0x2803, wrap)] {
                    (gl.tex_parameter)(kind, k, v);
                }
            }
            Veil::plain(&gl);
            // The second value of each place is the first of another, so that noise in space is one look.
            let mut s = 90210u32;
            let one: Vec<f32> = (0..NOISE * NOISE)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    s as f32 / u32::MAX as f32
                })
                .collect();
            let two: Vec<f32> = (0..NOISE * NOISE).flat_map(|i| [one[i], one[((i / NOISE + NOISE - 239) % NOISE) * NOISE + (i % NOISE + NOISE - 37) % NOISE]]).collect();
            (gl.active)(0x84C2);
            (gl.tex_image)(FLAT, 0, 0x822F, NOISE as c_int, NOISE as c_int, 0, 0x8227, 0x1406, two.as_ptr().cast());
            Ok(Veil { gl, program, array, textures, page: (0, 0), outside, posters: 0, shrink })
        }
    }

    unsafe fn plain(gl: &Gl) {
        unsafe {
            (gl.bind_buffer)(0x88EC, 0);
            for (k, v) in UNPACK.into_iter().zip([1, 0, 0, 0, 0]) {
                (gl.pixel_store)(k, v);
            }
        }
    }

    unsafe fn before(gl: &Gl) -> Before {
        unsafe {
            let get = |what: c_uint| {
                let mut v = 0;
                (gl.get)(what, &mut v);
                v
            };
            let (program, unit, array, buffer, unpack_buffer, read) = (get(0x8B8D), get(0x84E0), get(0x85B5), get(0x8894), get(0x88EF), get(0x8CAA));
            let mut textures = [(0, 0, 0); UNITS as usize];
            for (i, t) in textures.iter_mut().enumerate() {
                (gl.active)(0x84C0 + i as c_uint);
                *t = (get(0x8069), get(0x8D67), get(0x8919));
                (gl.bind_sampler)(i as c_uint, 0);
            }
            // The desktop knows no pictures from outside and says so.
            while (gl.get_error)() != 0 {}
            let mut view = [0; 4];
            (gl.get)(0x0BA2, view.as_mut_ptr());
            let on = [0x0BE2, 0x0C11, 0x0B71, 0x0B90, 0x0B44].map(|k| (k, (gl.is_enabled)(k) != 0));
            let mut colors = [1; 4];
            (gl.masks)(0x0C23, colors.as_mut_ptr());
            Before { program, unit, textures, array, buffer, unpack: UNPACK.map(get), unpack_buffer, view, on, colors, read }
        }
    }

    unsafe fn restore(gl: &Gl, b: &Before) {
        unsafe {
            for (i, t) in b.textures.iter().enumerate() {
                (gl.active)(0x84C0 + i as c_uint);
                (gl.bind_texture)(FLAT, t.0 as c_uint);
                (gl.bind_texture)(OUTSIDE, t.1 as c_uint);
                (gl.bind_sampler)(i as c_uint, t.2 as c_uint);
            }
            (gl.active)(b.unit as c_uint);
            (gl.use_program)(b.program as c_uint);
            (gl.bind_array)(b.array as c_uint);
            (gl.bind_buffer)(0x8892, b.buffer as c_uint);
            (gl.bind_buffer)(0x88EC, b.unpack_buffer as c_uint);
            for (k, v) in UNPACK.into_iter().zip(b.unpack) {
                (gl.pixel_store)(k, v);
            }
            (gl.viewport)(b.view[0], b.view[1], b.view[2], b.view[3]);
            for (k, on) in b.on {
                if on { (gl.enable)(k) } else { (gl.disable)(k) }
            }
            (gl.color_mask)(b.colors[0], b.colors[1], b.colors[2], b.colors[3]);
            (gl.bind_framebuffer)(0x8CA8, b.read as c_uint);
            while (gl.get_error)() != 0 {}
        }
    }

    /// The number of the film's picture, for whoever fills it.
    pub fn film(&self) -> u32 {
        self.textures[0]
    }

    /// Pictures of the same size laid side by side, or one picture of the film where the tablet has no hand in it.
    pub fn picture(&mut self, film: bool, width: i32, height: i32, rgba: &[u8], posters: i32) {
        if rgba.len() != (width * height * 4) as usize || film && self.outside {
            return;
        }
        // SAFETY: the size of the picture was checked.
        unsafe {
            let before = Veil::before(&self.gl);
            Veil::plain(&self.gl);
            (self.gl.active)(0x84C3);
            (self.gl.bind_texture)(FLAT, self.textures[if film { 0 } else { 3 }]);
            (self.gl.tex_image)(FLAT, 0, 0x8058, width, height, 0, 0x1908, 0x1401, rgba.as_ptr().cast());
            Veil::restore(&self.gl, &before);
        }
        if !film {
            self.posters = posters;
        }
    }

    /// Draws over the page that has just been drawn. `now` is asked with the film's picture at hand, and says
    /// what the moment is and whether the page is seen in it.
    pub fn draw(&mut self, width: u32, height: u32, now: impl FnOnce() -> (Moment, bool)) {
        let (w, h, gl) = (width as i32, height as i32, &self.gl);
        // SAFETY: the interface's context is current and its frame is whole.
        unsafe {
            let before = Veil::before(gl);
            for (k, _) in before.on {
                (gl.disable)(k);
            }
            (gl.color_mask)(1, 1, 1, 1);
            (gl.active)(0x84C0);
            let (now, look) = now();
            let film = if self.outside { OUTSIDE } else { FLAT };
            for (i, kind) in [film, FLAT, FLAT, FLAT].into_iter().enumerate() {
                (gl.active)(0x84C0 + i as c_uint);
                (gl.bind_texture)(kind, self.textures[i]);
            }
            (gl.active)(0x84C1);
            if self.page != (w, h) {
                self.page = (w, h);
                Veil::plain(gl);
                // Without its transparency: some screens have none, and it could not be copied from them.
                (gl.tex_image)(FLAT, 0, 0x8051, w, h, 0, 0x1907, 0x1401, std::ptr::null());
            }
            if look {
                // Read from where the page was drawn.
                let mut drawn = 0;
                (gl.get)(0x8CA6, &mut drawn);
                (gl.bind_framebuffer)(0x8CA8, drawn as c_uint);
                (gl.copy_tex)(FLAT, 0, 0, 0, 0, 0, w, h);
                if self.shrink {
                    (gl.mipmap)(FLAT);
                }
            }
            (gl.use_program)(self.program);
            let at = |name: &str| (gl.place)(self.program, name.as_ptr().cast());
            (gl.set_i)(at("V\0"), 0);
            (gl.set_i)(at("H\0"), 1);
            (gl.set_i)(at("N\0"), 2);
            (gl.set_i)(at("A\0"), 3);
            (gl.set_i)(at("posters\0"), self.posters);
            (gl.set_2f)(at("R\0"), w as f32, h as f32);
            (gl.set_f)(at("t\0"), now.time);
            (gl.set_f)(at("F\0"), now.page);
            (gl.set_f)(at("black\0"), now.light);
            (gl.set_m)(at("M\0"), 1, 0, now.matrix.as_ptr());
            (gl.bind_array)(self.array);
            (gl.viewport)(0, 0, w, h);
            (gl.draw)(4, 0, 3);
            Veil::restore(gl, &before);
        }
    }

    /// On the thread that made it.
    pub fn end(self) {
        // SAFETY: made by this value and used by no one else.
        unsafe {
            (self.gl.delete_textures)(4, self.textures.as_ptr());
            (self.gl.delete_arrays)(1, &self.array);
            (self.gl.delete_program)(self.program);
        }
    }
}
