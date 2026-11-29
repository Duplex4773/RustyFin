//! Low-level libmpv render bindings shared by desktop and mobile adapters.
use anyhow::{Result, ensure};
use libloading::Library;
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    ptr::{self, NonNull},
};

type Pointer = *mut c_void;
const API_TYPE: c_int = 1;
const OPENGL_INIT_PARAMS: c_int = 2;
const OPENGL_FBO: c_int = 3;
const FLIP_Y: c_int = 4;
const BLOCK_FOR_TARGET_TIME: c_int = 12;
const SW_SIZE: c_int = 17;
const SW_FORMAT: c_int = 18;
const SW_STRIDE: c_int = 19;
const SW_POINTER: c_int = 20;
const FRAME_CHANGED: u64 = 1;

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

    fn text(kind: c_int, value: &CStr) -> Self {
        Self {
            kind,
            value: value.as_ptr().cast_mut().cast(),
        }
    }
}

#[repr(C)]
pub struct GlInit {
    pub get_proc_address: unsafe extern "C" fn(Pointer, *const c_char) -> Pointer,
    pub context: Pointer,
}

#[repr(C)]
pub struct Framebuffer {
    pub name: c_int,
    pub width: c_int,
    pub height: c_int,
    pub internal_format: c_int,
}

/// Owns one libmpv render context. The host supplies the GL thread and video
/// target and keeps the underlying libmpv client alive until this is dropped.
pub struct RenderContext {
    context: NonNull<c_void>,
    free: unsafe extern "C" fn(Pointer),
    update: unsafe extern "C" fn(Pointer) -> u64,
    render: unsafe extern "C" fn(Pointer, *mut Param) -> c_int,
}

impl RenderContext {
    /// # Safety
    /// The initialized client and its library must outlive the returned context.
    pub unsafe fn software(handle: Pointer, library: &Library) -> Result<Self> {
        unsafe {
            Self::create(
                handle,
                library,
                &mut [Param::text(API_TYPE, c"sw"), Param::end()],
                "Could not initialize libmpv's software renderer.",
            )
        }
    }

    /// # Safety
    /// The initialized client and library must outlive the returned context.
    /// The caller must make the same GL context current for creation, rendering and destruction.
    /// The GL callback and its data must remain valid for the lifetime of the context.
    pub unsafe fn opengl(handle: Pointer, library: &Library, mut init: GlInit) -> Result<Self> {
        unsafe {
            Self::create(
                handle,
                library,
                &mut [
                    Param::text(API_TYPE, c"opengl"),
                    Param::input(OPENGL_INIT_PARAMS, &mut init),
                    Param::end(),
                ],
                "Could not initialize libmpv's OpenGL renderer.",
            )
        }
    }

    unsafe fn create(
        handle: Pointer,
        library: &Library,
        params: &mut [Param],
        message: &'static str,
    ) -> Result<Self> {
        unsafe {
            let create = library
                .get::<unsafe extern "C" fn(*mut Pointer, Pointer, *mut Param) -> c_int>(
                    b"mpv_render_context_create\0",
                )?;
            let free = *library.get(b"mpv_render_context_free\0")?;
            let update = *library.get(b"mpv_render_context_update\0")?;
            let render = *library.get(b"mpv_render_context_render\0")?;
            let mut context = ptr::null_mut();
            ensure!(
                create(&mut context, handle, params.as_mut_ptr()) >= 0,
                "{message}"
            );
            let context = NonNull::new(context).ok_or_else(|| anyhow::anyhow!("{message}"))?;
            Ok(Self {
                context,
                free,
                update,
                render,
            })
        }
    }

    pub fn frame_changed(&mut self) -> bool {
        unsafe { (self.update)(self.context.as_ptr()) & FRAME_CHANGED != 0 }
    }

    /// # Safety
    /// This must be the OpenGL renderer, on the current host GL context with a valid framebuffer.
    pub unsafe fn render_gl(
        &mut self,
        fbo: &mut Framebuffer,
        flip: bool,
        block: bool,
    ) -> Result<()> {
        let mut flip = c_int::from(flip);
        let mut block = c_int::from(block);
        unsafe {
            self.render_frame(&mut [
                Param::input(OPENGL_FBO, fbo),
                Param::input(FLIP_Y, &mut flip),
                Param::input(BLOCK_FOR_TARGET_TIME, &mut block),
                Param::end(),
            ])
        }
    }

    /// # Safety
    /// This must be the software renderer. The host must provide enough memory
    /// for the chosen format, stride and size and satisfy libmpv's alignment requirements.
    pub unsafe fn render_software(
        &mut self,
        mut size: [c_int; 2],
        mut stride: usize,
        format: &CStr,
        buffer: Pointer,
        block: bool,
    ) -> Result<()> {
        let mut block = c_int::from(block);
        unsafe {
            self.render_frame(&mut [
                Param::input(SW_SIZE, &mut size),
                Param::text(SW_FORMAT, format),
                Param::input(SW_STRIDE, &mut stride),
                Param {
                    kind: SW_POINTER,
                    value: buffer,
                },
                Param::input(BLOCK_FOR_TARGET_TIME, &mut block),
                Param::end(),
            ])
        }
    }

    unsafe fn render_frame(&mut self, params: &mut [Param]) -> Result<()> {
        ensure!(
            unsafe { (self.render)(self.context.as_ptr(), params.as_mut_ptr()) } >= 0,
            "Could not render the video frame."
        );
        Ok(())
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        unsafe {
            (self.free)(self.context.as_ptr());
        }
    }
}
