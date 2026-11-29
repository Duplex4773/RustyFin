use anyhow::{Result, ensure};

#[path = "video/software.rs"]
mod software;
use libloading::Library;
use rustyfin_mpv::render::{Framebuffer, GlInit, OpenGlRenderer, RenderContext};
use software::SoftwareVideo;
use std::{
    ffi::{CStr, c_char, c_int, c_void},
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
const GL_FRAMEBUFFER: u32 = 0x8d40;
const GL_RENDERBUFFER: u32 = 0x8d41;
const GL_COLOR_ATTACHMENT0: u32 = 0x8ce0;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8cd5;
const GL_RGBA8: u32 = 0x8058;
const GL_PACK_ROW_LENGTH: u32 = 0x0d02;
const GL_RENDERER: u32 = 0x1f01;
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
    fn glGetString(name: u32) -> *const u8;
    fn glGenFramebuffers(count: c_int, names: *mut u32);
    fn glDeleteFramebuffers(count: c_int, names: *const u32);
    fn glBindFramebuffer(target: u32, name: u32);
    fn glGenRenderbuffers(count: c_int, names: *mut u32);
    fn glDeleteRenderbuffers(count: c_int, names: *const u32);
    fn glBindRenderbuffer(target: u32, name: u32);
    fn glRenderbufferStorage(target: u32, format: u32, width: c_int, height: c_int);
    fn glFramebufferRenderbuffer(target: u32, attachment: u32, kind: u32, buffer: u32);
    fn glCheckFramebufferStatus(target: u32) -> u32;
    fn glReadBuffer(value: u32);
    fn glGetError() -> u32;
    fn glPixelStorei(name: u32, value: c_int);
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

unsafe extern "C" fn gl_proc(_: Pointer, name: *const c_char) -> Pointer {
    unsafe { eglGetProcAddress(name) }
}

pub(super) struct GlVideo {
    display: Pointer,
    config: Pointer,
    gl: Pointer,
    surface: Pointer,
    size: (u32, u32),
    framebuffer: u32,
    renderer: String,
    color: u32,
    mpv: Option<RenderContext>,
    gpu_next: bool,
    frame_pending: bool,
}

impl GlVideo {
    pub(super) fn new(
        handle: Pointer,
        library: &Library,
        wake: async_channel::Sender<()>,
        dolby: DolbyRendering,
    ) -> Result<Self> {
        unsafe {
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
                framebuffer: 0,
                renderer: String::new(),
                color: 0,
                mpv: None,
                gpu_next: false,
                frame_pending: false,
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
            let attributes = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
            video.surface = eglCreatePbufferSurface(display, video.config, attributes.as_ptr());
            ensure!(
                !video.surface.is_null(),
                "Could not create the EGL surface."
            );
            ensure!(
                eglMakeCurrent(display, video.surface, video.surface, video.gl) != 0,
                "Could not bind the EGL surface."
            );
            let renderer = glGetString(GL_RENDERER);
            ensure!(
                !renderer.is_null(),
                "OpenGL did not identify the video renderer."
            );
            video.renderer = CStr::from_ptr(renderer.cast())
                .to_string_lossy()
                .into_owned();
            let renderer = video.renderer.to_ascii_lowercase();
            ensure!(
                ![
                    "llvmpipe",
                    "softpipe",
                    "swrast",
                    "software rasterizer",
                    "basic render driver"
                ]
                .iter()
                .any(|name| renderer.contains(name)),
                "OpenGL uses software rasterization."
            );
            glGenFramebuffers(1, &mut video.framebuffer);
            glGenRenderbuffers(1, &mut video.color);
            let attach = |renderer| {
                let wake = wake.clone();
                RenderContext::opengl_with_renderer(
                    handle,
                    library,
                    GlInit {
                        get_proc_address: gl_proc,
                        context: ptr::null_mut(),
                    },
                    renderer,
                    move || {
                        let _ = wake.try_send(());
                    },
                )
            };
            if dolby != DolbyRendering::None
                && let Ok(context) = attach(OpenGlRenderer::GpuNext)
            {
                video.mpv = Some(context);
                video.gpu_next = true;
            } else if dolby == DolbyRendering::RequiresReshaping {
                return Err(NeedsSdrStream.into());
            } else {
                video.mpv = Some(attach(OpenGlRenderer::Legacy)?);
            }
            Ok(video)
        }
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let w = width.try_into()?;
        let h = height.try_into()?;
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, self.framebuffer);
            glBindRenderbuffer(GL_RENDERBUFFER, self.color);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, h);
            glFramebufferRenderbuffer(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_RENDERBUFFER,
                self.color,
            );
            let result = glCheckFramebufferStatus(GL_FRAMEBUFFER);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glBindRenderbuffer(GL_RENDERBUFFER, 0);
            ensure!(
                result == GL_FRAMEBUFFER_COMPLETE,
                "Could not allocate the video framebuffer."
            );
        }
        self.size = (width, height);
        Ok(())
    }

    pub(super) fn frame(&mut self, width: u32, height: u32) -> Result<Option<image::RgbaImage>> {
        let resized = self.size != (width, height);
        let changed = std::mem::take(&mut self.frame_pending);
        if !resized && !changed {
            return Ok(None);
        }
        if resized {
            self.resize(width, height)?;
        }
        let mut fbo = Framebuffer {
            name: self.framebuffer.try_into()?,
            width: width.try_into()?,
            height: height.try_into()?,
            internal_format: GL_RGBA8 as c_int,
        };
        let mut frame = image::RgbaImage::new(width, height);
        unsafe {
            self.mpv
                .as_mut()
                .unwrap()
                .render_gl(&mut fbo, true, false)?;
            glBindFramebuffer(GL_FRAMEBUFFER, self.framebuffer);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            glPixelStorei(GL_PACK_ROW_LENGTH, 0);
            glReadPixels(
                0,
                0,
                fbo.width,
                fbo.height,
                GL_BGRA,
                GL_UNSIGNED_BYTE,
                frame.as_mut_ptr().cast(),
            );
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            let err = glGetError();
            ensure!(err == 0, "OpenGL video transfer failed (0x{err:x}).");
        }
        // OpenGL reads back from the bottom row. GPUI expects the top row first.
        image::imageops::flip_vertical_in_place(&mut frame);
        // GPUI's sprite atlas expects opaque BGRA video pixels.
        for pixel in frame.pixels_mut() {
            pixel.0[3] = 255;
        }
        Ok(Some(frame))
    }

    fn render_update(&mut self) -> bool {
        self.frame_pending |= self.mpv.as_mut().unwrap().frame_changed();
        self.frame_pending
    }
}

impl Drop for GlVideo {
    fn drop(&mut self) {
        unsafe {
            drop(self.mpv.take());
            if !self.surface.is_null() {
                glDeleteFramebuffers(1, &self.framebuffer);
                glDeleteRenderbuffers(1, &self.color);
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

pub(super) struct Video(Renderer);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DolbyRendering {
    None,
    CompatibleBase,
    RequiresReshaping,
}

#[derive(Debug)]
pub(crate) struct NeedsSdrStream;

impl std::fmt::Display for NeedsSdrStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The embedded renderer cannot reshape this Dolby Vision source.")
    }
}
impl std::error::Error for NeedsSdrStream {}

enum Renderer {
    Gl(GlVideo),
    Software(SoftwareVideo),
}

impl Video {
    pub(super) fn new(
        handle: Pointer,
        library: &Library,
        wake: async_channel::Sender<()>,
        dolby: DolbyRendering,
    ) -> Result<Self> {
        match GlVideo::new(handle, library, wake, dolby) {
            Ok(video) => Ok(Self(Renderer::Gl(video))),
            Err(_) if dolby != DolbyRendering::None => Err(NeedsSdrStream.into()),
            Err(error) => {
                eprintln!("RustyFin video uses software rendering: {error}");
                Ok(Self(Renderer::Software(SoftwareVideo::new(
                    handle, library,
                )?)))
            }
        }
    }

    pub(super) fn supports_shaders(&self) -> bool {
        matches!(self.0, Renderer::Gl(_))
    }

    pub(super) fn reshapes_dolby(&self) -> bool {
        matches!(&self.0, Renderer::Gl(video) if video.gpu_next)
    }

    pub(super) fn label(&self) -> String {
        match &self.0 {
            Renderer::Gl(video) => format!(
                "mpv · {} · {}",
                if video.gpu_next { "gpu-next" } else { "OpenGL" },
                video.renderer
            ),
            Renderer::Software(_) => "mpv · software".into(),
        }
    }

    pub(super) fn frame(&mut self, width: u32, height: u32) -> Result<Option<image::RgbaImage>> {
        match &mut self.0 {
            Renderer::Gl(video) => video.frame(width, height),
            Renderer::Software(video) => video.frame(width, height),
        }
    }

    pub(super) fn render_update(&mut self) -> bool {
        match &mut self.0 {
            Renderer::Gl(video) => video.render_update(),
            Renderer::Software(_) => false,
        }
    }
}
