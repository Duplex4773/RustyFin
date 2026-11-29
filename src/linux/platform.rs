use crate::{
    jellyfin::{PlayRequest, Route},
    preferences::Preferences,
};
use anyhow::Result;
use gpui::{DisplayId, Window};

pub fn display_label(_: DisplayId) -> Option<String> {
    None
}

pub fn hdr_settings(_: &Window) -> Option<HdrSettings> {
    None
}

pub fn sdr_output(_: &Window) -> Option<SdrOutput> {
    None
}

pub fn prepare_route(request: &mut PlayRequest, _: Option<SdrOutput>, _: &Preferences) {
    // This embedded OpenGL surface outputs SDR. The host handles display policy.
    request.tone_map_to_sdr(false);
    if matches!(
        request.route,
        Route::Dolby(_) | Route::Mel81 | Route::Profile7
    ) {
        request.route = Route::Mpv;
    }
}

pub fn audio_devices() -> Result<Vec<(String, String)>> {
    Ok(Vec::new())
}

pub struct HdrSettings {
    pub name: String,
    pub bits_per_channel: u32,
    pub enabled: bool,
    pub supported: bool,
    pub description: String,
}

impl HdrSettings {
    pub fn set(&self, _: bool) -> Result<()> {
        anyhow::bail!("Display HDR settings are managed by the desktop.")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SdrOutput {
    pub hdr_available: bool,
}

impl std::fmt::Display for SdrOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The playback surface uses SDR.")
    }
}
impl std::error::Error for SdrOutput {}

#[derive(Debug)]
pub enum OutputLost {
    DeviceChanged,
}
impl std::fmt::Display for OutputLost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The audio output is unavailable.")
    }
}
impl std::error::Error for OutputLost {}

pub mod endpoints {
    pub(crate) fn mpv_name(id: Option<&str>) -> String {
        id.unwrap_or("auto").to_owned()
    }
}

pub mod local {
    pub struct LocalSource;
    impl LocalSource {
        pub fn has_text(&self, _: i32) -> bool {
            false
        }
        pub fn seek_missed_text(&self, _: i32, _: f64) -> bool {
            false
        }
        pub fn text_at(&self, _: i32, _: f64) -> String {
            String::new()
        }
    }
}

pub mod transport {
    pub enum MediaCommand {
        Play,
        Pause,
        Stop,
        Next,
        Restart,
    }

    pub struct Transport;
    impl Transport {
        pub fn poll(&mut self, _: bool, _: bool) -> Option<MediaCommand> {
            None
        }
    }
}
