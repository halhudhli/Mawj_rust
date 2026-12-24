//! What stands on the interface's own window now, much smaller. For glass: the page behind it is
//! only a blur, so a few thousand dots are enough and cost next to nothing.

use crate::gl::Gl;
use std::cell::OnceCell;

pub struct Peek {
    pub width: usize,
    pub height: usize,
    /// RGBA, from the top down.
    pub dots: Vec<u8>,
}

const READ: u32 = 0x8CA8;
const DRAW: u32 = 0x8CA9;
const TEXTURE_2D: u32 = 0x0DE1;
const SCISSOR: u32 = 0x0C11;

thread_local! {
    static GL: OnceCell<Option<Gl>> = const { OnceCell::new() };
}

/// On the interface's thread, right after it drew and before it shows it.
pub fn take(width: u32, height: u32, smaller: u32) -> Option<Peek> {
    GL.with(|g| {
        let gl = g.get_or_init(|| Gl::load().ok()).as_ref()?;
        let (w, h) = ((width / smaller).max(1) as i32, (height / smaller).max(1) as i32);
        let mut dots = vec![0u8; (w * h * 4) as usize];
        // SAFETY: the interface's context is current; all that is bound here is put back.
        let good = unsafe {
            while (gl.get_error)() != 0 {}
            let (mut read, mut draw, mut bound) = (0, 0, 0);
            (gl.get_integer)(0x8CAA, &mut read);
            (gl.get_integer)(0x8CA6, &mut draw);
            (gl.get_integer)(0x8069, &mut bound);
            let cut = (gl.is_enabled)(SCISSOR) != 0;
            if cut {
                (gl.disable)(SCISSOR);
            }
            let (mut texture, mut frame) = (0, 0);
            (gl.gen_textures)(1, &mut texture);
            (gl.bind_texture)(TEXTURE_2D, texture);
            (gl.tex_image)(TEXTURE_2D, 0, 0x8058, w, h, 0, 0x1908, 0x1401, std::ptr::null());
            (gl.gen_framebuffers)(1, &mut frame);
            (gl.bind_framebuffer)(DRAW, frame);
            (gl.framebuffer_texture)(DRAW, 0x8CE0, TEXTURE_2D, texture, 0);
            (gl.blit)(0, 0, width as i32, height as i32, 0, 0, w, h, 0x4000, 0x2601);
            (gl.bind_framebuffer)(READ, frame);
            (gl.read_pixels)(0, 0, w, h, 0x1908, 0x1401, dots.as_mut_ptr().cast());
            let good = (gl.get_error)() == 0;
            (gl.bind_framebuffer)(READ, read as u32);
            (gl.bind_framebuffer)(DRAW, draw as u32);
            (gl.bind_texture)(TEXTURE_2D, bound as u32);
            (gl.delete_framebuffers)(1, &frame);
            (gl.delete_textures)(1, &texture);
            if cut {
                (gl.enable)(SCISSOR);
            }
            good
        };
        // The first line of a drawing is its lowest.
        let line = w as usize * 4;
        let dots: Vec<u8> = dots.chunks_exact(line).rev().flatten().copied().collect();
        good.then_some(Peek { width: w as usize, height: h as usize, dots })
    })
}
