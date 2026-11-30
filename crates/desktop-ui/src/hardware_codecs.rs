mod nvdec;
#[cfg_attr(target_os = "linux", path = "platform/linux/hardware_codecs.rs")]
#[cfg_attr(windows, path = "platform/windows/hardware_codecs.rs")]
mod platform;

pub(crate) use platform::scan;
mod preflight;
pub(crate) use preflight::{Support, preflight};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Codec {
    H264,
    Hevc,
    Av1,
    Vp9,
    Vp8,
    Mpeg2,
    Mpeg4,
    Vc1,
}

impl Codec {
    pub(crate) const ALL: [Self; 8] = [
        Self::H264,
        Self::Hevc,
        Self::Av1,
        Self::Vp9,
        Self::Vp8,
        Self::Mpeg2,
        Self::Mpeg4,
        Self::Vc1,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264 / AVC",
            Self::Hevc => "H.265 / HEVC",
            Self::Av1 => "AV1",
            Self::Vp9 => "VP9",
            Self::Vp8 => "VP8",
            Self::Mpeg2 => "MPEG-2",
            Self::Mpeg4 => "MPEG-4 Part 2",
            Self::Vc1 => "VC-1",
        }
    }
}

pub(crate) struct Adapter {
    pub name: String,
    pub api: &'static str,
    /// None means the driver could not be queried. An empty list is a successful query.
    pub profiles: Option<Vec<(Codec, &'static str)>>,
}

#[derive(Default)]
pub(crate) enum Scan {
    #[default]
    Pending,
    Running,
    Complete(Vec<Adapter>),
}
