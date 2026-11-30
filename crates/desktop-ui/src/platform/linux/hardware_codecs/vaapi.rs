use super::Codec;
use crate::hardware_codecs::preflight::{Chroma, Profile, Support, Video};
use libloading::Library;
use std::{
    ffi::{c_int, c_void},
    fs::File,
    os::fd::AsRawFd,
    path::Path,
};

use Codec::*;
type Display = *mut c_void;
const VLD: c_int = 1;
// VAProfile IDs from libva's public va.h.
const PROFILES: &[(c_int, Codec, &str)] = &[
    (0, Mpeg2, "Simple"),
    (1, Mpeg2, "Main"),
    (2, Mpeg4, "Simple"),
    (3, Mpeg4, "Advanced Simple"),
    (4, Mpeg4, "Main"),
    (5, H264, "Baseline"),
    (6, H264, "Main"),
    (7, H264, "High"),
    (8, Vc1, "Simple"),
    (9, Vc1, "Main"),
    (10, Vc1, "Advanced"),
    (13, H264, "Constrained Baseline"),
    (14, Vp8, "Version 0–3"),
    (15, H264, "Multiview High"),
    (16, H264, "Stereo High"),
    (17, Hevc, "Main (8-bit)"),
    (18, Hevc, "Main 10"),
    (19, Vp9, "Profile 0"),
    (20, Vp9, "Profile 1"),
    (21, Vp9, "Profile 2"),
    (22, Vp9, "Profile 3"),
    (23, Hevc, "Main 12"),
    (24, Hevc, "4:2:2 10-bit"),
    (25, Hevc, "4:2:2 12-bit"),
    (26, Hevc, "4:4:4 8-bit"),
    (27, Hevc, "4:4:4 10-bit"),
    (28, Hevc, "4:4:4 12-bit"),
    (29, Hevc, "Screen Content Main"),
    (30, Hevc, "Screen Content Main 10"),
    (31, Hevc, "Screen Content 4:4:4"),
    (34, Hevc, "Screen Content 4:4:4 10-bit"),
    (32, Av1, "Main (4:2:0)"),
    (33, Av1, "High (4:4:4)"),
    (39, Av1, "Professional"),
    (36, H264, "High 10"),
    (40, H264, "High 4:2:2"),
    (41, H264, "High 4:4:4"),
];

pub(super) struct Api {
    va: Library,
    drm: Library,
}

impl Api {
    pub(super) fn load() -> anyhow::Result<Self> {
        // Use the system's installed drivers without an additional runtime dependency.
        unsafe {
            Ok(Self {
                va: Library::new("libva.so.2")?,
                drm: Library::new("libva-drm.so.2")?,
            })
        }
    }

    pub(super) fn profiles(&self, device: &Path) -> anyhow::Result<Vec<(Codec, &'static str)>> {
        self.with_display(device, |display| self.query_profiles(display, PROFILES))
    }

    fn with_display<T>(
        &self,
        device: &Path,
        query: impl FnOnce(Display) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let fd = File::options().read(true).write(true).open(device)?;
        unsafe {
            let get = self
                .drm
                .get::<unsafe extern "C" fn(c_int) -> Display>(b"vaGetDisplayDRM")?;
            let init = self
                .va
                .get::<unsafe extern "C" fn(Display, *mut c_int, *mut c_int) -> c_int>(
                    b"vaInitialize",
                )?;
            let terminate = self
                .va
                .get::<unsafe extern "C" fn(Display) -> c_int>(b"vaTerminate")?;
            let display = get(fd.as_raw_fd());
            anyhow::ensure!(!display.is_null(), "No VA-API display");
            let (mut major, mut minor) = (0, 0);
            anyhow::ensure!(
                init(display, &mut major, &mut minor) == 0,
                "VA-API initialization failed"
            );
            let result = query(display);
            terminate(display);
            result
        }
    }

    fn query_profiles(
        &self,
        display: Display,
        candidates: &[(c_int, Codec, &'static str)],
    ) -> anyhow::Result<Vec<(Codec, &'static str)>> {
        unsafe {
            let max_profiles = self
                .va
                .get::<unsafe extern "C" fn(Display) -> c_int>(b"vaMaxNumProfiles")?;
            let max_entries = self
                .va
                .get::<unsafe extern "C" fn(Display) -> c_int>(b"vaMaxNumEntrypoints")?;
            let query_profiles =
                self.va
                    .get::<unsafe extern "C" fn(Display, *mut c_int, *mut c_int) -> c_int>(
                        b"vaQueryConfigProfiles",
                    )?;
            let query_entries =
                self.va
                    .get::<unsafe extern "C" fn(Display, c_int, *mut c_int, *mut c_int) -> c_int>(
                        b"vaQueryConfigEntrypoints",
                    )?;
            let (max_profiles, max_entries) = (max_profiles(display), max_entries(display));
            anyhow::ensure!(
                (1..=2048).contains(&max_profiles) && (1..=2048).contains(&max_entries),
                "Invalid VA-API profile or entrypoint count"
            );
            let mut profiles = vec![0; max_profiles as usize];
            let mut entries = vec![0; max_entries as usize];
            let mut count = 0;
            anyhow::ensure!(
                query_profiles(display, profiles.as_mut_ptr(), &mut count) == 0
                    && (0..=max_profiles).contains(&count),
                "Could not query VA-API profiles"
            );
            let mut result = Vec::new();
            for &(id, codec, name) in candidates {
                if profiles[..count as usize].contains(&id) {
                    let mut count = 0;
                    anyhow::ensure!(
                        query_entries(display, id, entries.as_mut_ptr(), &mut count) == 0
                            && (0..=max_entries).contains(&count),
                        "Could not query VA-API entrypoints"
                    );
                    // Encode-only profiles must not count as hardware decoding.
                    if entries[..count as usize].contains(&VLD) {
                        result.push((codec, name));
                    }
                }
            }
            Ok(result)
        }
    }

    pub(super) fn probe(&self, device: &Path, video: Video) -> Support {
        use Profile::*;
        let profile = match (video.codec, video.profile) {
            (Av1, Main) => 32,
            (Av1, High) => 33,
            (Av1, Professional) => 39,
            (Hevc, Main) => 17,
            (Hevc, Main10) => 18,
            (H264, Baseline) => 13,
            (H264, Main) => 6,
            (H264, High) => 7,
            _ => return Support::Unknown,
        };
        let mut candidates = vec![(profile, video.codec, "selection")];
        if (video.codec, video.profile) == (H264, Baseline) {
            candidates.push((5, H264, "baseline"));
        }
        self.with_display(device, |display| {
            let profiles = self.query_profiles(display, &candidates)?;
            if profiles.is_empty() {
                return Ok(Support::Unsupported);
            }
            candidates
                .iter()
                .filter(|(_, codec, name)| profiles.contains(&(*codec, *name)))
                .try_fold(Support::Unsupported, |result, (profile, _, _)| {
                    Ok(result.max(self.probe_attributes(display, *profile, video)?))
                })
        })
        .unwrap_or(Support::Unknown)
    }

    fn probe_attributes(
        &self,
        display: Display,
        profile: c_int,
        video: Video,
    ) -> anyhow::Result<Support> {
        #[repr(C)]
        struct Attribute {
            kind: c_int,
            value: u32,
        }
        // Driver attributes for surface format and maximum coded dimensions in va.h.
        let mut attributes = [0, 18, 19].map(|kind| Attribute {
            kind,
            value: 0x8000_0000,
        });
        unsafe {
            let get = self.va.get::<unsafe extern "C" fn(
                Display,
                c_int,
                c_int,
                *mut Attribute,
                c_int,
            ) -> c_int>(b"vaGetConfigAttributes")?;
            anyhow::ensure!(
                get(
                    display,
                    profile,
                    VLD,
                    attributes.as_mut_ptr(),
                    attributes.len() as c_int
                ) == 0,
                "VA-API format query failed"
            );
        }
        let [format, width, height] = attributes.map(|attr| attr.value);
        if [format, width, height]
            .iter()
            .any(|v| *v == 0 || *v == 0x8000_0000)
        {
            return Ok(Support::Unknown);
        }
        let chroma = match video.chroma {
            Chroma::Yuv420 => 0,
            Chroma::Yuv422 => 1,
            Chroma::Yuv444 => 2,
        };
        let depth = match video.depth {
            8 => 0,
            10 => 8,
            12 => 12,
            _ => return Ok(Support::Unknown),
        };
        if video.width > width || video.height > height {
            return Ok(Support::Unsupported);
        }
        Ok(if format & (1 << (chroma + depth)) != 0 {
            Support::Supported
        } else {
            // Drivers may expose a higher-depth output surface for a lower-depth stream.
            Support::Unknown
        })
    }
}
