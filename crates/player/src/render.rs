//! The drawing thread. mpv draws each picture into the next of a few textures; the interface is told
//! which one is ready. It never writes to a texture the interface may still be showing.

use crate::gl::{address, Context, Gl, Shared};
use crate::mpv::{self, param, FrameInfo, GlInit, GlTarget, Handle, RenderContext, RenderParam};
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

const BUFFERS: usize = 4;
const TEXTURE_2D: u32 = 0x0DE1;
const FRAMEBUFFER: u32 = 0x8D40;
const RGBA8: i32 = 0x8058;

/// A finished picture in the textures the interface can see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub texture: u32,
    pub width: u32,
    pub height: u32,
}

pub type OnFrame = Arc<dyn Fn(Frame) + Send + Sync>;

#[derive(Default)]
struct Wish {
    draw: bool,
    size: (u32, u32),
    quit: bool,
}

struct Signal {
    wish: Mutex<Wish>,
    bell: Condvar,
}

impl Signal {
    fn change(&self, f: impl FnOnce(&mut Wish)) {
        f(&mut self.wish.lock().unwrap_or_else(|e| e.into_inner()));
        self.bell.notify_one();
    }
}

pub struct Renderer {
    signal: Arc<Signal>,
    thread: Option<JoinHandle<()>>,
}

unsafe extern "C" fn new_picture(signal: *mut c_void) {
    // SAFETY: the pointer is the Signal kept alive by the drawing thread until the context is freed.
    unsafe { &*(signal as *const Signal) }.change(|w| w.draw = true);
}

struct Pointer(Handle);
// SAFETY: mpv allows its drawing side to live on another thread.
unsafe impl Send for Pointer {}

impl Renderer {
    /// Returns once the drawing side is attached, so that loading a file right after finds it.
    pub fn start(handle: Handle, shared: Shared, size: (u32, u32), on_frame: OnFrame) -> Result<Renderer, String> {
        let signal = Arc::new(Signal { wish: Mutex::new(Wish { size, ..Default::default() }), bell: Condvar::new() });
        let (told, ready) = std::sync::mpsc::channel();
        let (mine, handle) = (signal.clone(), Pointer(handle));
        let thread = std::thread::Builder::new()
            .name("mawj-picture".into())
            .spawn(move || {
                let handle = handle;
                match Stage::open(handle.0, shared, &mine) {
                    Ok(mut stage) => {
                        let _ = told.send(Ok(()));
                        stage.run(&mine, &on_frame);
                    }
                    Err(e) => {
                        let _ = told.send(Err(e));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        ready.recv().map_err(|e| e.to_string())??;
        Ok(Renderer { signal, thread: Some(thread) })
    }

    pub fn resize(&self, size: (u32, u32)) {
        self.signal.change(|w| {
            w.draw |= w.size != size;
            w.size = size;
        });
    }
}

impl Drop for Renderer {
    /// Waits for the thread: mpv may be closed only after its drawing side is gone.
    fn drop(&mut self) {
        self.signal.change(|w| w.quit = true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Stage {
    api: &'static mpv::Api,
    render: RenderContext,
    gl: Gl,
    framebuffer: u32,
    textures: [u32; BUFFERS],
    size: (u32, u32),
    next: usize,
    /// Textures of the previous size: the interface may show one until the new size arrives.
    old: [u32; BUFFERS],
    drawn: u32,
    _context: Context,
}

impl Stage {
    fn open(handle: Handle, shared: Shared, signal: &Arc<Signal>) -> Result<Stage, String> {
        let api = mpv::api()?;
        let context = Context::beside(shared)?;
        let gl = Gl::load()?;
        let mut render = std::ptr::null_mut();
        let mut init = GlInit { get_proc_address: address, context: std::ptr::null_mut() };
        let mut params = [
            RenderParam { kind: param::API_TYPE, data: c"opengl".as_ptr() as *mut c_void },
            RenderParam { kind: param::GL_INIT, data: (&raw mut init).cast() },
            RenderParam { kind: param::END, data: std::ptr::null_mut() },
        ];
        // SAFETY: the context is current on this thread, and the parameters live through the call.
        unsafe {
            let code = (api.render_context_create)(&mut render, handle, params.as_mut_ptr());
            if code < 0 {
                return Err(mpv::read((api.error_string)(code)));
            }
            (api.render_context_set_update_callback)(render, new_picture, Arc::as_ptr(signal) as *mut c_void);
        }
        let mut stage = Stage { api, render, gl, framebuffer: 0, textures: [0; BUFFERS], size: (0, 0), next: 0, old: [0; BUFFERS], drawn: 0, _context: context };
        // SAFETY: as above.
        unsafe { (stage.gl.gen_framebuffers)(1, &mut stage.framebuffer) };
        Ok(stage)
    }

    fn run(&mut self, signal: &Signal, on_frame: &OnFrame) {
        loop {
            let size = {
                let mut w = signal.wish.lock().unwrap_or_else(|e| e.into_inner());
                while !w.draw && !w.quit {
                    w = signal.bell.wait(w).unwrap_or_else(|e| e.into_inner());
                }
                if w.quit {
                    return;
                }
                w.draw = false;
                w.size
            };
            if size.0 == 0 || size.1 == 0 {
                continue;
            }
            // SAFETY: only this thread uses the drawing context.
            let fresh = unsafe { (self.api.render_context_update)(self.render) } & 1 != 0;
            if fresh || size != self.size {
                let resized = size != self.size;
                self.fit(size);
                let (frame, good) = self.draw();
                // The picture already on screen stays when this one failed, above all in a pause: no
                // other picture would come to cover it.
                if good || resized {
                    on_frame(frame);
                }
            }
        }
    }

    fn fit(&mut self, size: (u32, u32)) {
        if size == self.size {
            return;
        }
        // SAFETY: plain texture set-up on this thread's context.
        unsafe {
            let gl = &self.gl;
            if self.old[0] != 0 {
                (gl.delete_textures)(BUFFERS as i32, self.old.as_ptr());
            }
            self.old = self.textures;
            (gl.gen_textures)(BUFFERS as i32, self.textures.as_mut_ptr());
            for t in self.textures {
                (gl.bind_texture)(TEXTURE_2D, t);
                (gl.tex_image)(TEXTURE_2D, 0, RGBA8, size.0 as i32, size.1 as i32, 0, 0x1908, 0x1401, std::ptr::null());
                for (name, value) in [(0x2801, 0x2601), (0x2800, 0x2601), (0x2802, 0x812F), (0x2803, 0x812F)] {
                    (gl.tex_parameter)(TEXTURE_2D, name, value);
                }
            }
            (gl.bind_texture)(TEXTURE_2D, 0);
        }
        self.size = size;
        self.next = 0;
        self.drawn = 0;
    }

    /// The picture, and whether it was really drawn.
    fn draw(&mut self) -> (Frame, bool) {
        let texture = self.textures[self.next];
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let mut target = GlTarget { fbo: self.framebuffer as i32, w, h, internal_format: RGBA8 };
        let mut flip = 0i32;
        let mut params = [
            RenderParam { kind: param::GL_TARGET, data: (&raw mut target).cast() },
            RenderParam { kind: param::FLIP_Y, data: (&raw mut flip).cast() },
            RenderParam { kind: param::END, data: std::ptr::null_mut() },
        ];
        // SAFETY: the framebuffer and texture belong to this context; the call waits for the moment
        // the picture is due, which is why it is not on the interface's thread.
        let good = unsafe {
            let mut info = FrameInfo::default();
            (self.api.render_context_get_info)(self.render, RenderParam { kind: param::NEXT_FRAME_INFO, data: (&raw mut info).cast() });
            (self.gl.bind_framebuffer)(FRAMEBUFFER, self.framebuffer);
            (self.gl.framebuffer_texture)(FRAMEBUFFER, 0x8CE0, TEXTURE_2D, texture, 0);
            while (self.gl.get_error)() != 0 {}
            (self.api.render_context_render)(self.render, params.as_mut_ptr());
            let again = info.flags & 2 != 0;
            let good = (self.gl.get_error)() == 0 && !(again && self.empty(w, h));
            // The other context may look at the texture only when the drawing is really over.
            (self.gl.finish)();
            self.drawn += 1;
            if self.drawn == 12 && self.old[0] != 0 {
                (self.gl.delete_textures)(BUFFERS as i32, self.old.as_ptr());
                self.old = [0; BUFFERS];
            }
            good
        };
        if good || self.drawn == 1 {
            self.next = (self.next + 1) % BUFFERS;
        }
        (Frame { texture, width: self.size.0, height: self.size.1 }, good)
    }

    /// Nothing but black at every point looked at. Some drivers lose the film's picture when it is
    /// drawn a second time, and leave only its subtitles.
    unsafe fn empty(&self, w: i32, h: i32) -> bool {
        (self.gl.bind_framebuffer)(FRAMEBUFFER, self.framebuffer);
        (0..24).all(|i| {
            let mut dot = [0u8; 4];
            let (x, y) = (w * (2 * (i % 6) + 1) / 12, h * (i / 6 + 3) / 9);
            (self.gl.read_pixels)(x, y, 1, 1, 0x1908, 0x1401, (&raw mut dot).cast());
            dot[..3].iter().all(|c| *c < 4)
        })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // SAFETY: freed on the thread that made it, before its context goes.
        unsafe {
            (self.api.render_context_free)(self.render);
            for set in [&self.textures, &self.old] {
                if set[0] != 0 {
                    (self.gl.delete_textures)(BUFFERS as i32, set.as_ptr());
                }
            }
            (self.gl.delete_framebuffers)(1, &self.framebuffer);
        }
    }
}
