use super::*;

/// Dimensions of the decoded stream and transfer functions reported by the renderer.
/// The target dimensions would describe the window rather than the playing file.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub input: Option<Transfer>,
    pub target: Option<Transfer>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transfer {
    Sdr,
    Pq,
    Hlg,
}

impl Transfer {
    fn from_property(value: &CStr) -> Option<Self> {
        match value.to_bytes() {
            b"pq" => Some(Self::Pq),
            b"hlg" => Some(Self::Hlg),
            b"bt.1886" | b"bt.709" | b"srgb" | b"gamma1.8" | b"gamma2.0" | b"gamma2.2"
            | b"gamma2.4" | b"gamma2.6" | b"gamma2.8" => Some(Self::Sdr),
            _ => None,
        }
    }
}

// Separate event userdata from the embedded renderer's indexed playback observations.
const FIRST_ID: u64 = 0x10000;
const PROPERTIES: &[(&CStr, c_int)] = &[
    (c"video-params/w", FORMAT_INT64),
    (c"video-params/h", FORMAT_INT64),
    (c"video-params/gamma", FORMAT_STRING),
    (c"video-target-params/gamma", FORMAT_STRING),
];

impl VideoFormat {
    pub(super) fn observe(handle: Handle, library: &Library) -> Result<()> {
        let observe = unsafe { library.get::<observed::Observe>(b"mpv_observe_property\0")? };
        for (index, &(name, format)) in PROPERTIES.iter().enumerate() {
            check(unsafe { observe(handle, FIRST_ID + index as u64, name.as_ptr(), format) })?;
        }
        Ok(())
    }

    pub(super) fn update(&mut self, event: &Event) {
        let dimension = || {
            event
                .property(FORMAT_INT64)
                .and_then(|p| u32::try_from(unsafe { *p.data.cast::<i64>() }).ok())
                .unwrap_or(0)
        };
        let transfer = || event.property_string().and_then(Transfer::from_property);
        match event.reply.checked_sub(FIRST_ID) {
            Some(0) => self.width = dimension(),
            Some(1) => self.height = dimension(),
            Some(2) => self.input = transfer(),
            Some(3) => self.target = transfer(),
            _ => {}
        }
    }
}
