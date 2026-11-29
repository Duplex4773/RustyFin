use anyhow::{Result, ensure};
use libloading::Library;
use std::{
    ffi::{c_int, c_void},
    ptr,
};

type Pointer = *mut c_void;

// libmpv render API parameters from mpv/render.h.
const API_TYPE: c_int = 1;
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
}

// Align both the buffer and the start of each row for libmpv's software scaler.
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct PixelBlock([u8; 64]);

pub(super) struct Video {
    size: (u32, u32),
    pixels: Vec<PixelBlock>,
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
            let mut params = [
                Param {
                    kind: API_TYPE,
                    value: c"sw".as_ptr().cast_mut().cast(),
                },
                Param::end(),
            ];
            let mut mpv = ptr::null_mut();
            ensure!(
                create(&mut mpv, handle, params.as_mut_ptr()) >= 0,
                "Could not initialize libmpv's software renderer."
            );
            Ok(Self {
                size: (0, 0),
                pixels: Vec::new(),
                mpv,
                free,
                update,
                render,
            })
        }
    }

    pub(super) fn frame(&mut self, width: u32, height: u32) -> Result<Option<image::RgbaImage>> {
        let flags = unsafe { (self.update)(self.mpv) };
        if self.size == (width, height) && flags & FRAME_CHANGED == 0 {
            return Ok(None);
        }

        let row_bytes = width as usize * 4;
        let mut stride = row_bytes.next_multiple_of(64);
        if self.size != (width, height) {
            self.pixels
                .resize(stride / 64 * height as usize, PixelBlock([0; 64]));
            self.size = (width, height);
        }
        let mut size = [i32::try_from(width)?, i32::try_from(height)?];
        let mut block = 0;
        let buffer = self.pixels.as_mut_ptr().cast::<u8>();
        let mut params = [
            Param::input(SW_SIZE, &mut size),
            Param {
                kind: SW_FORMAT,
                value: c"bgr0".as_ptr().cast_mut().cast(),
            },
            Param::input(SW_STRIDE, &mut stride),
            Param {
                kind: SW_POINTER,
                value: buffer.cast(),
            },
            Param::input(BLOCK_FOR_TARGET_TIME, &mut block),
            Param::end(),
        ];
        unsafe {
            ensure!(
                (self.render)(self.mpv, params.as_mut_ptr()) >= 0,
                "Could not render the video frame."
            );
        }
        let bytes = unsafe { std::slice::from_raw_parts(buffer, stride * height as usize) };
        let mut frame = Vec::with_capacity(row_bytes * height as usize);
        for row in bytes.chunks_exact(stride) {
            frame.extend_from_slice(&row[..row_bytes]);
        }
        // GPUI's sprite atlas accepts BGRA. libmpv leaves the padding byte undefined.
        for pixel in frame.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        Ok(image::RgbaImage::from_raw(width, height, frame))
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe { (self.free)(self.mpv) };
    }
}
