use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct MpvConfig {
    pub enabled: bool,
    pub text: String,
}

#[cfg(target_os = "linux")]
pub(crate) const WAYLAND_VULKAN: &str =
    "vo=gpu-next\ngpu-context=waylandvk\nvideo-sync=display-resample";

impl MpvConfig {
    pub(super) fn options(&self) -> Result<Vec<(String, String)>> {
        if !self.enabled {
            return Ok(Vec::new());
        }
        Self::parse(&self.text)
    }

    pub(crate) fn parse(text: &str) -> Result<Vec<(String, String)>> {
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
            // Keep media URLs, file access, scripts, input, and playback policy under
            // the host's control. mpv checks values supported by the installed build.
            let supported = match name {
                "vo" => value == "gpu-next",
                "gpu-context" => {
                    cfg!(target_os = "linux") && matches!(value, "wayland" | "waylandvk")
                }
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
                | "video-output-levels" => true,
                "wayland-present"
                | "wayland-internal-vsync"
                | "vulkan-device"
                | "vulkan-swap-mode"
                | "swapchain-depth" => cfg!(target_os = "linux"),
                _ => false,
            };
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
            assert!(MpvConfig::parse(forbidden).is_err());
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
        let options =
            MpvConfig::parse("# comment\r\nvideo-sync=audio\r\nvideo-sync=display-resample")
                .unwrap();
        assert_eq!(
            options,
            vec![("video-sync".into(), "display-resample".into())]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn wayland_example_retains_all_three_options() {
        let options = MpvConfig::parse(WAYLAND_VULKAN).unwrap();
        assert_eq!(value(&options, "vo"), Some("gpu-next"));
        assert_eq!(value(&options, "gpu-context"), Some("waylandvk"));
        assert_eq!(value(&options, "video-sync"), Some("display-resample"));
    }
}
