use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct MpvConfig {
    pub enabled: bool,
    pub text: String,
}

impl MpvConfig {
    pub(super) fn options(&self) -> Result<Vec<(String, String)>> {
        if !self.enabled {
            return Ok(Vec::new());
        }
        // Profiles saved in 0.1.34 may still contain the native Wayland example.
        Self::parse(&self.text, true)
    }

    pub(crate) fn validate(text: &str) -> Result<()> {
        Self::parse(text, false).map(|_| ())
    }

    fn parse(text: &str, ignore_old_output_options: bool) -> Result<Vec<(String, String)>> {
        ensure!(
            text.len() <= 16_384,
            "Keep custom mpv settings under 16 KiB."
        );
        let mut options: Vec<(String, String)> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let number = index + 1;
            let (name, value) = line.split_once('=').ok_or_else(|| {
                anyhow::anyhow!("Line {number}: write an mpv option as name=value.")
            })?;
            let name = name.trim().trim_start_matches("--");
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            ensure!(
                !value.is_empty() && !value.chars().any(char::is_control),
                "Line {number}: enter a valid option value."
            );
            if matches!(
                name,
                "vo" | "gpu-context"
                    | "wayland-present"
                    | "wayland-internal-vsync"
                    | "vulkan-device"
                    | "vulkan-swap-mode"
                    | "swapchain-depth"
            ) || (cfg!(target_os = "linux")
                && name == "video-sync"
                && value.starts_with("display-"))
            {
                ensure!(
                    ignore_old_output_options,
                    "Line {number}: {name} with this value is unavailable in the embedded player."
                );
                continue;
            }
            // Keep media URLs, file access, scripts, input, and playback policy under
            // the host's control. mpv checks values supported by the installed build.
            let supported = matches!(
                name,
                "video-sync"
                    | "video-sync-max-video-change"
                    | "video-sync-max-audio-change"
                    | "video-timing-offset"
                    | "interpolation"
                    | "interpolation-threshold"
                    | "framedrop"
                    | "dither-depth"
                    | "dither"
                    | "temporal-dither"
                    | "deband"
                    | "scale"
                    | "scale-antiring"
                    | "cscale"
                    | "cscale-antiring"
                    | "dscale"
                    | "dscale-antiring"
                    | "tscale"
                    | "linear-downscaling"
                    | "sigmoid-upscaling"
                    | "correct-downscaling"
                    | "hdr-compute-peak"
                    | "tone-mapping"
                    | "video-output-levels"
            );
            ensure!(
                supported,
                "Line {number}: this option or value is unavailable in RustyFin."
            );
            if let Some((_, current)) = options.iter_mut().find(|(key, _)| key == name) {
                *current = value.to_owned();
            } else {
                options.push((name.to_owned(), value.to_owned()));
            }
        }
        Ok(options)
    }
}

#[cfg(any(windows, test))]
pub(super) fn value<'a>(options: &'a [(String, String)], name: &str) -> Option<&'a str> {
    options
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_are_opt_in_and_cannot_replace_the_source_or_load_scripts() {
        for forbidden in [
            "include=other.conf",
            "script=user.lua",
            "hwdec=no",
            "vo=null",
            "stream-dump=capture",
        ] {
            assert!(MpvConfig::validate(forbidden).is_err());
        }
        assert!(
            MpvConfig {
                enabled: false,
                text: "script=old.lua".into()
            }
            .options()
            .unwrap()
            .is_empty()
        );
        let options = MpvConfig {
            enabled: true,
            text: "# comment\r\ndscale=mitchell\r\ndscale=bilinear\r\nvideo-sync=audio".into(),
        }
        .options()
        .unwrap();
        assert_eq!(
            options,
            vec![
                ("dscale".into(), "bilinear".into()),
                ("video-sync".into(), "audio".into()),
            ]
        );
    }

    #[test]
    fn saved_native_output_options_never_reach_embedded_mpv() {
        for line in [
            "vo=gpu-next",
            "--gpu-context=\"waylandvk\"",
            "wayland-present=no",
            "vulkan-device=Intel",
            "swapchain-depth=3",
        ] {
            assert!(MpvConfig::validate(line).is_err(), "{line}");
        }
        let config = MpvConfig {
            enabled: true,
            text:
                "vo=gpu-next\ngpu-context=waylandvk\nvideo-sync=display-resample\ndscale=mitchell"
                    .into(),
        };
        assert!(MpvConfig::validate(&config.text).is_err());
        let options = config.options().unwrap();
        assert_eq!(value(&options, "vo"), None);
        assert_eq!(value(&options, "gpu-context"), None);
        assert_eq!(value(&options, "dscale"), Some("mitchell"));
        #[cfg(target_os = "linux")]
        {
            assert!(MpvConfig::validate("video-sync=display-resample").is_err());
            assert_eq!(value(&options, "video-sync"), None);
        }
        #[cfg(windows)]
        assert_eq!(value(&options, "video-sync"), Some("display-resample"));
    }
}
