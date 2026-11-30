use super::Codec;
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
            let result = self.query_profiles(display);
            terminate(display);
            result
        }
    }

    fn query_profiles(&self, display: Display) -> anyhow::Result<Vec<(Codec, &'static str)>> {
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
            for &(id, codec, name) in PROFILES {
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
}
