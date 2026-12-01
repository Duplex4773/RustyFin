use crate::Mpv;
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug)]
pub enum NumericProperty {
    Speed,
    AudioDelay,
    SubtitleDelay,
    SubtitlePosition,
    VideoZoom,
}

impl Mpv {
    /// Prefer CUDA interop when the host has attached an NVIDIA OpenGL renderer.
    /// mpv can still try copy-back decoders when direct interop is unavailable.
    #[cfg(target_os = "linux")]
    pub fn prefer_direct_nvdec(&self) -> Result<()> {
        self.run(&["set", "hwdec", "nvdec,auto-copy"])
    }

    pub fn set_numeric(&self, property: NumericProperty, value: f64) -> Result<()> {
        ensure!(value.is_finite(), "Invalid playback setting.");
        let (name, value) = match property {
            NumericProperty::Speed => ("speed", rustyfin_core::session::playback_speed(value)?),
            NumericProperty::AudioDelay => ("audio-delay", value),
            NumericProperty::SubtitleDelay => ("sub-delay", value),
            NumericProperty::SubtitlePosition => ("sub-pos", value.clamp(0., 100.)),
            NumericProperty::VideoZoom => ("video-zoom", value),
        };
        self.set_number(name, value)
    }

    /// Switch a subtitle in the current file using its Jellyfin index.
    /// A failed match leaves the active subtitle and playback unchanged.
    pub fn select_subtitle(&self, index: Option<i32>) -> Result<()> {
        if let Some(index) = index {
            self.select_embedded("Subtitle", "sub", "sid", index)
        } else {
            self.run(&["set", "sid", "no"])
        }
    }

    pub fn set_paused(&self, paused: bool) -> Result<()> {
        self.run(&["set", "pause", if paused { "yes" } else { "no" }])
    }
}
