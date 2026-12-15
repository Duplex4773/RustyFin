use anyhow::Result;
use libloading::Library;
use rustyfin_mpv::render::RenderContext;
use std::ffi::c_void;

// Align both the buffer and the start of each row for libmpv's software scaler.
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct PixelBlock([u8; 64]);

pub(crate) struct SoftwareVideo {
    size: (u32, u32),
    pixels: Vec<PixelBlock>,
    mpv: RenderContext,
    frame_pending: bool,
}

impl SoftwareVideo {
    pub(crate) fn new(
        handle: *mut c_void,
        library: &Library,
        wake: async_channel::Sender<()>,
    ) -> Result<Self> {
        Ok(Self {
            size: (0, 0),
            pixels: Vec::new(),
            mpv: unsafe {
                RenderContext::software_with_updates(handle, library, move || {
                    let _ = wake.try_send(());
                })?
            },
            frame_pending: false,
        })
    }

    pub(crate) fn frame(&mut self, width: u32, height: u32) -> Result<Option<image::RgbaImage>> {
        let changed = std::mem::take(&mut self.frame_pending);
        if self.size == (width, height) && !changed {
            return Ok(None);
        }

        let row_bytes = width as usize * 4;
        let stride = row_bytes.next_multiple_of(64);
        if self.size != (width, height) {
            self.pixels
                .resize(stride / 64 * height as usize, PixelBlock([0; 64]));
            self.size = (width, height);
        }
        let size = [i32::try_from(width)?, i32::try_from(height)?];
        let buffer = self.pixels.as_mut_ptr().cast::<u8>();
        unsafe {
            self.mpv
                .render_software(size, stride, c"bgr0", buffer.cast(), false)?;
        }
        let bytes = unsafe { std::slice::from_raw_parts(buffer, stride * height as usize) };
        let mut frame = Vec::with_capacity(row_bytes * height as usize);
        for row in bytes.chunks_exact(stride) {
            frame.extend_from_slice(&row[..row_bytes]);
        }
        // GPUI's sprite atlas accepts BGRA. libmpv leaves the padding byte undefined.
        for pixel in frame.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Ok(image::RgbaImage::from_raw(width, height, frame))
    }

    pub(crate) fn render_update(&mut self) -> bool {
        self.frame_pending |= self.mpv.frame_changed();
        self.frame_pending
    }
}
