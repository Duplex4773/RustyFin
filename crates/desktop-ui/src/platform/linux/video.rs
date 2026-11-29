use anyhow::{Result, ensure};
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_void},
    ptr,
};

type Pointer = *mut c_void;
const EGL_NONE: c_int = 0x3038;
const EGL_PLATFORM_SURFACELESS_MESA: u32 = 0x31dd;
const EGL_OPENGL_API: u32 = 0x30a2;
const EGL_SURFACE_TYPE: c_int = 0x3033;
const EGL_PBUFFER_BIT: c_int = 1;
const EGL_RENDERABLE_TYPE: c_int = 0x3040;
const EGL_OPENGL_BIT: c_int = 8;
const EGL_RED_SIZE: c_int = 0x3024;
const EGL_GREEN_SIZE: c_int = 0x3023;
const EGL_BLUE_SIZE: c_int = 0x3022;
const EGL_WIDTH: c_int = 0x3057;
const EGL_HEIGHT: c_int = 0x3056;
const GL_BGRA: u32 = 0x80e1;
const GL_UNSIGNED_BYTE: u32 = 0x1401;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetPlatformDisplay(platform: u32, display: Pointer, attributes: *const isize) -> Pointer;
    fn eglInitialize(display: Pointer, major: *mut c_int, minor: *mut c_int) -> u32;
    fn eglBindAPI(api: u32) -> u32;
    fn eglChooseConfig(
        display: Pointer,
        attributes: *const c_int,
        configs: *mut Pointer,
        size: c_int,
        count: *mut c_int,
    ) -> u32;
    fn eglCreateContext(
        display: Pointer,
        config: Pointer,
        share: Pointer,
        attributes: *const c_int,
    ) -> Pointer;
    fn eglCreatePbufferSurface(
        display: Pointer,
        config: Pointer,
        attributes: *const c_int,
    ) -> Pointer;
    fn eglMakeCurrent(display: Pointer, draw: Pointer, read: Pointer, context: Pointer) -> u32;
    fn eglDestroySurface(display: Pointer, surface: Pointer) -> u32;
    fn eglDestroyContext(display: Pointer, context: Pointer) -> u32;
    fn eglTerminate(display: Pointer) -> u32;
    fn eglGetProcAddress(name: *const c_char) -> Pointer;
}

#[link(name = "GL")]
unsafe extern "C" {
    fn glReadPixels(
        x: c_int,
        y: c_int,
        width: c_int,
        height: c_int,
        format: u32,
        kind: u32,
        dest: Pointer,
    );
}

#[repr(C)]
struct Param {
    kind: c_int,
    value: Pointer,
}

impl Param {
    fn end() -> Self {
        Self {
            kind: 0,
            value: ptr::null_mut(),
        }
    }

    fn input<T>(kind: c_int, value: &mut T) -> Self {
        Self {
            kind,
            value: ptr::from_mut(value).cast(),
        }
    }
}

#[repr(C)]
struct GlInit {
    get_proc_address: unsafe extern "C" fn(Pointer, *const c_char) -> Pointer,
    context: Pointer,
}

#[repr(C)]
struct Fbo {
    name: c_int,
    width: c_int,
    height: c_int,
    internal_format: c_int,
}

unsafe extern "C" fn gl_proc(_: Pointer, name: *const c_char) -> Pointer {
    unsafe { eglGetProcAddress(name) }
}

pub(super) struct Video {
    display: Pointer,
    config: Pointer,
    gl: Pointer,
    surface: Pointer,
    size: (u32, u32),
    mpv: Pointer,
    free: unsafe extern "C" fn(Pointer),
    update: unsafe extern "C" fn(Pointer) -> u64,
    render: unsafe extern "C" fn(Pointer, *mut Param) -> c_int,
}

impl Video {
    pub(super) fn new(handle: Pointer, library: &Library) -> Result<Self> {
        unsafe {
            let create = library
                .get::<unsafe extern "C" fn(*mut Pointer, Pointer, *mut Param) -> c_int>(
                    b"mpv_render_context_create\0",
                )?;
            let free = *library.get(b"mpv_render_context_free\0")?;
            let update = *library.get(b"mpv_render_context_update\0")?;
            let render = *library.get(b"mpv_render_context_render\0")?;
            let display =
                eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA, ptr::null_mut(), ptr::null());
            ensure!(
                !display.is_null() && eglInitialize(display, ptr::null_mut(), ptr::null_mut()) != 0,
                "Could not initialize the offscreen EGL display."
            );
            let mut video = Self {
                display,
                config: ptr::null_mut(),
                gl: ptr::null_mut(),
                surface: ptr::null_mut(),
                size: (0, 0),
                mpv: ptr::null_mut(),
                free,
                update,
                render,
            };
            ensure!(eglBindAPI(EGL_OPENGL_API) != 0, "Could not select OpenGL.");
            let attributes = [
                EGL_SURFACE_TYPE,
                EGL_PBUFFER_BIT,
                EGL_RENDERABLE_TYPE,
                EGL_OPENGL_BIT,
                EGL_RED_SIZE,
                8,
                EGL_GREEN_SIZE,
                8,
                EGL_BLUE_SIZE,
                8,
                EGL_NONE,
            ];
            let mut count = 0;
            ensure!(
                eglChooseConfig(
                    display,
                    attributes.as_ptr(),
                    &mut video.config,
                    1,
                    &mut count
                ) != 0
                    && count == 1,
                "Could not choose an EGL framebuffer."
            );
            video.gl =
                eglCreateContext(display, video.config, ptr::null_mut(), [EGL_NONE].as_ptr());
            ensure!(!video.gl.is_null(), "Could not create an EGL context.");
            video.resize(1, 1)?;
            let mut init = GlInit {
                get_proc_address: gl_proc,
                context: ptr::null_mut(),
            };
            let mut params = [
                Param {
                    kind: 1,
                    value: c"opengl".as_ptr().cast_mut().cast(),
                },
                Param::input(2, &mut init),
                Param::end(),
            ];
            let mut context = ptr::null_mut();
            ensure!(
                create(&mut context, handle, params.as_mut_ptr()) >= 0,
                "Could not initialize libmpv's OpenGL renderer."
            );
            video.mpv = context;
            Ok(video)
        }
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let attributes = [
            EGL_WIDTH,
            width.try_into()?,
            EGL_HEIGHT,
            height.try_into()?,
            EGL_NONE,
        ];
        unsafe {
            let next = eglCreatePbufferSurface(self.display, self.config, attributes.as_ptr());
            ensure!(!next.is_null(), "Could not allocate the video framebuffer.");
            if eglMakeCurrent(self.display, next, next, self.gl) == 0 {
                eglDestroySurface(self.display, next);
                anyhow::bail!("Could not bind the video framebuffer.");
            }
            if !self.surface.is_null() {
                eglDestroySurface(self.display, self.surface);
            }
            self.surface = next;
        }
        self.size = (width, height);
        Ok(())
    }

    pub(super) fn frame(&mut self, width: u32, height: u32) -> Result<Option<image::RgbaImage>> {
        let resized = self.size != (width, height);
        if !resized && unsafe { (self.update)(self.mpv) } & 1 == 0 {
            return Ok(None);
        }
        if resized {
            self.resize(width, height)?;
        }
        let mut fbo = Fbo {
            name: 0,
            width: width.try_into()?,
            height: height.try_into()?,
            internal_format: 0,
        };
        let mut flip = 1;
        let mut wait = 0;
        let mut params = [
            Param::input(3, &mut fbo),
            Param::input(4, &mut flip),
            Param::input(12, &mut wait),
            Param::end(),
        ];
        let mut frame = image::RgbaImage::new(width, height);
        unsafe {
            ensure!(
                (self.render)(self.mpv, params.as_mut_ptr()) >= 0,
                "Could not render the video frame."
            );
            glReadPixels(
                0,
                0,
                fbo.width,
                fbo.height,
                GL_BGRA,
                GL_UNSIGNED_BYTE,
                frame.as_mut_ptr().cast(),
            );
        }
        // GPUI's sprite atlas expects opaque BGRA video pixels.
        for pixel in frame.pixels_mut() {
            pixel.0[3] = 255;
        }
        Ok(Some(frame))
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe {
            if !self.mpv.is_null() {
                (self.free)(self.mpv);
            }
            if !self.surface.is_null() {
                eglMakeCurrent(
                    self.display,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
                eglDestroySurface(self.display, self.surface);
            }
            if !self.gl.is_null() {
                eglDestroyContext(self.display, self.gl);
            }
            eglTerminate(self.display);
        }
    }
}
