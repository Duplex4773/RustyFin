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

pub(crate) struct SubtitleDefaults {
    scale: f64,
    border: String,
    background: String,
    ass_override: String,
}

impl Mpv {
    /// Scale relative to the session's configured subtitle style. None restores its background.
    pub fn adjust_subtitle_style(
        &self,
        size_percent: u16,
        opacity_percent: Option<u8>,
    ) -> Result<()> {
        ensure!(
            (50..=200).contains(&size_percent) && opacity_percent.is_none_or(|v| v <= 100),
            "Invalid subtitle style"
        );
        if self.subtitle_defaults.get().is_none() {
            if size_percent == 100 && opacity_percent.is_none() {
                return Ok(());
            }
            let read = |property| {
                self.query_string_property(property)
                    .ok_or_else(|| anyhow::anyhow!("Subtitle style unavailable"))
            };
            let defaults = SubtitleDefaults {
                scale: read(c"sub-scale")?.parse()?,
                border: read(c"sub-border-style")?,
                background: read(c"sub-back-color")?,
                ass_override: read(c"sub-ass-override")?,
            };
            let _ = self.subtitle_defaults.set(defaults);
        }
        let defaults = self
            .subtitle_defaults
            .get()
            .expect("captured subtitle style");
        // Apply these related settings in order, including during rapid changes or reset.
        // A successful return means the renderer accepted every value.
        let set = |name: &std::ffi::CStr, value: &str| -> Result<()> {
            let value = std::ffi::CString::new(value)?;
            let mut pointer = value.as_ptr();
            crate::check(unsafe {
                (self.set_property)(
                    self.handle.as_ptr(),
                    name.as_ptr(),
                    1,
                    (&raw mut pointer).cast(),
                )
            })
        };
        set(
            c"sub-scale",
            &(defaults.scale * f64::from(size_percent) / 100.).to_string(),
        )?;
        if let Some(opacity) = opacity_percent {
            set(c"sub-ass-override", "force")?;
            set(
                c"sub-back-color",
                &format!("0/0/0/{:.2}", f64::from(opacity) / 100.),
            )?;
            set(c"sub-border-style", "background-box")
        } else {
            set(c"sub-border-style", &defaults.border)?;
            set(c"sub-back-color", &defaults.background)?;
            set(c"sub-ass-override", &defaults.ass_override)
        }
    }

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
