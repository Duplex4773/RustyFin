use super::*;

const FILTER: &str = "@rustyfin-rtx";
const UNSUPPORTED: &str = "RTX Video Super Resolution is not supported on the GPU mpv is using.";

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Filter {
    scale: Option<u16>,
    hdr: bool,
}

impl Filter {
    fn spec(self) -> Option<String> {
        let mut options = Vec::new();
        if let Some(scale) = self.scale {
            options.push(format!(
                "scale={:.2}:scaling-mode=nvidia",
                f64::from(scale) / 100.
            ));
        }
        if self.hdr {
            options.push("nvidia-true-hdr=yes".into());
        }
        (!options.is_empty()).then(|| format!("{FILTER}:d3d11vpp={}", options.join(":")))
    }
}

#[derive(Default)]
pub(super) struct RtxVideo {
    gpu_supported: Option<bool>,
    rejected: Option<&'static str>,
    installed: Filter,
    pub(super) hdr_display: bool,
    hdr_accepted: bool,
    hdr_output_pq: bool,
    hdr_rejected: bool,
    candidate: Option<u16>,
    last_check: Option<Instant>,
    driver_accepted: bool,
}

impl Mpv {
    pub(super) fn finish_rtx_log_probe(&self) {
        if self.rtx.gpu_supported.is_some()
            && self.shader != Shader::RtxVsr
            && !self.rtx.hdr_display
            && (!self.hardware_video_required || self.hardware_video_seen)
        {
            // Changing the log level can clear pending decoder events during startup.
            unsafe { (self.request_log)(self.handle.as_ptr(), c"warn".as_ptr()) };
        }
    }

    /// The host enables this only for eligible SDR sources on a verified HDR monitor.
    #[cfg(windows)]
    pub fn set_rtx_hdr_display(&mut self, active: bool) {
        if self.rtx.hdr_display != active {
            self.rtx.hdr_display = active;
            self.rtx.hdr_rejected = false;
            self.rtx.last_check = None;
            if active {
                unsafe { (self.request_log)(self.handle.as_ptr(), c"v".as_ptr()) };
            } else {
                self.finish_rtx_log_probe();
            }
        }
    }

    pub(super) fn rtx_hdr_active(&self) -> bool {
        self.rtx.hdr_display
            && self.rtx.installed.hdr
            && self.rtx.hdr_accepted
            && self.rtx.hdr_output_pq
            && !self.rtx.hdr_rejected
            && self.video_format.target == Some(Transfer::Pq)
    }

    #[cfg(windows)]
    pub fn rtx_hdr_support(&self) -> Result<(), &'static str> {
        match self.rtx.gpu_supported {
            Some(true) => Ok(()),
            Some(false) => {
                Err("RTX Video HDR requires a supported NVIDIA RTX GPU using Direct3D 11.")
            }
            None => Err("Waiting for mpv to identify the playback GPU."),
        }
    }

    pub fn rtx_support(&self) -> Result<(), &'static str> {
        if let Some(reason) = self.rtx.rejected {
            return Err(reason);
        }
        match self.rtx.gpu_supported {
            Some(true) => Ok(()),
            Some(false) => Err(UNSUPPORTED),
            None => Err("mpv has yet to identify a supported NVIDIA RTX GPU."),
        }
    }

    pub(super) fn rtx_log(&mut self, prefix: &[u8], message: &str, level: c_int) {
        // mpv logs the adapter that owns its D3D11 device. A system-wide GPU
        // list would give false positives on hybrid graphics.
        if prefix == b"vo/gpu-next/d3d11"
            && let Some(device) = message.trim().strip_prefix("Device Name: ")
        {
            self.rtx.gpu_supported = Some(supported_device(device));
            self.finish_rtx_log_probe();
        }
        if !prefix.ends_with(b"d3d11vpp") {
            return;
        }
        if self.rtx.installed.hdr && message.contains("NVIDIA RTX Video HDR") {
            if message.contains("NVIDIA RTX Video HDR enabled") {
                self.rtx.hdr_accepted = true;
            } else if message.contains("not supported") || message.contains("Failed to enable") {
                self.rtx.hdr_rejected = true;
            }
            return;
        }
        if self.rtx.installed.hdr && level < 30 && !message.contains("Super Resolution") {
            self.rtx.hdr_rejected = true;
        }
        if self.rtx.installed.scale.is_none() {
            return;
        }
        if message.contains("NVIDIA RTX Super Resolution enabled") {
            self.rtx.driver_accepted = true;
        } else if message.contains("Failed to enable NVIDIA RTX Super Resolution") || level < 30 {
            self.rtx.rejected =
                Some("The graphics driver rejected mpv’s RTX Video Super Resolution filter.");
        }
    }

    pub(super) fn remove_rtx_filter(&mut self) -> Result<()> {
        if self.rtx.installed != Filter::default() {
            self.run(&["vf", "remove", FILTER])?;
            self.rtx.installed = Filter::default();
            self.rtx.hdr_output_pq = false;
            self.rtx.hdr_accepted = false;
        }
        self.rtx.candidate = None;
        self.rtx.driver_accepted = false;
        Ok(())
    }

    pub(super) fn update_rtx(&mut self) {
        if self.rtx.gpu_supported.is_none()
            && self.number(c"osd-width") > 0.
            && self
                .string_property(c"current-gpu-context")
                .is_some_and(|context| context != "d3d11")
        {
            self.rtx.gpu_supported = Some(false);
            self.finish_rtx_log_probe();
        }
        let vsr = self.shader == Shader::RtxVsr;
        if !vsr && !self.rtx.hdr_display && self.rtx.installed == Filter::default() {
            return;
        }
        if self.rtx.gpu_supported != Some(true) {
            if vsr && let Err(reason) = self.rtx_support() {
                self.shader_status = ShaderStatus::RtxUnavailable(reason);
            }
            return;
        }
        if self
            .rtx
            .last_check
            .is_some_and(|last| last.elapsed() < Duration::from_millis(500))
        {
            return;
        }
        self.rtx.last_check = Some(Instant::now());
        let width = self.number(c"video-params/w");
        let height = self.number(c"video-params/h");
        let (mut target_width, mut target_height) = self.render_size();
        if self.number(c"video-params/rotate") as i32 % 180 != 0 {
            std::mem::swap(&mut target_width, &mut target_height);
        }
        if width <= 0. || height <= 0. || target_width <= 0. || target_height <= 0. {
            return;
        }
        let scale = rtx_scale(width, height, target_width, target_height);
        let hdr = self.rtx.hdr_display
            && !self.rtx.hdr_rejected
            && self.video_format.input == Some(Transfer::Sdr);
        let wanted = Filter {
            scale: (vsr && self.rtx.rejected.is_none() && scale > 100).then_some(scale),
            hdr,
        };
        if self.rtx.candidate.replace(scale) != Some(scale)
            && self.rtx.installed.scale.is_some()
            && wanted.hdr == self.rtx.installed.hdr
        {
            return;
        }
        if self.rtx.installed != wanted {
            if let Some(spec) = wanted.spec() {
                // A labelled add replaces our existing filter without touching other filters.
                if self.run(&["vf", "add", &spec]).is_err() {
                    if wanted.hdr {
                        self.rtx.hdr_rejected = true;
                    } else {
                        self.rtx.rejected =
                            Some("This mpv build could not start its Direct3D 11 RTX filter.");
                    }
                    return;
                }
                self.rtx.installed = wanted;
                self.rtx.hdr_output_pq = false;
                self.rtx.hdr_accepted = false;
                self.rtx.driver_accepted = false;
                if vsr {
                    self.shader_status = ShaderStatus::Checking;
                }
            } else if let Err(error) = self.remove_rtx_filter() {
                self.shader_error = Some(format!("Could not remove the RTX filter. {error:#}"));
                return;
            }
        }
        self.rtx.hdr_output_pq = self.rtx.installed.hdr
            && self.rtx.hdr_accepted
            && self.string_property(c"video-out-params/gamma").as_deref() == Some("pq");
        if !vsr {
            return;
        }
        if let Some(reason) = self.rtx.rejected {
            self.shader_status = ShaderStatus::RtxUnavailable(reason);
        } else if scale <= 100 {
            let display_scale = (target_width / width).min(target_height / height);
            self.shader_status = if display_scale > 1.
                && (width.max(height) >= 3840. || width.min(height) >= 2160.)
            {
                ShaderStatus::RtxAtUhd
            } else {
                ShaderStatus::BelowScale {
                    scale: display_scale,
                    required: 1.,
                }
            };
        } else if self.number(c"video-out-params/w") > width
            && self.number(c"video-out-params/h") > height
        {
            self.shader_status = ShaderStatus::RtxRunning {
                scale: f64::from(scale) / 100.,
                driver_accepted: self.rtx.driver_accepted,
            };
        }
    }
}

fn supported_device(device: &str) -> bool {
    device.starts_with("NVIDIA ") && device.split_whitespace().any(|word| word == "RTX")
}

fn rtx_scale(width: f64, height: f64, target_width: f64, target_height: f64) -> u16 {
    // Fit the video area and cap intermediate textures at UHD dimensions.
    let scale = (target_width / width)
        .min(target_height / height)
        .min(3840. / width.max(height))
        .min(2160. / width.min(height))
        .clamp(1., 2.);
    (scale * 100.).floor() as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_and_super_resolution_share_one_optional_video_processor() {
        assert_eq!(Filter::default().spec(), None);
        for (scale, hdr, expected) in [
            (None, true, "nvidia-true-hdr=yes"),
            (Some(150), false, "scale=1.50:scaling-mode=nvidia"),
            (
                Some(200),
                true,
                "scale=2.00:scaling-mode=nvidia:nvidia-true-hdr=yes",
            ),
        ] {
            assert_eq!(
                Filter { scale, hdr }.spec(),
                Some(format!("{FILTER}:d3d11vpp={expected}"))
            );
        }
    }

    #[test]
    fn rtx_requires_a_supported_renderer_adapter() {
        assert!(supported_device("NVIDIA GeForce RTX 4080 SUPER"));
        assert!(supported_device("NVIDIA RTX A2000"));
        assert!(!supported_device("NVIDIA GeForce GTX 1660 Ti"));
        assert!(!supported_device("AMD Radeon RX 7900 XTX"));
        assert!(!supported_device("Microsoft Basic Render Driver"));
    }

    #[test]
    fn sizes_rtx_to_fit_the_video_area_without_overscaling_uhd() {
        assert_eq!(rtx_scale(1920., 1080., 2400., 1350.), 125);
        assert_eq!(rtx_scale(1920., 1080., 3840., 2160.), 200);
        assert_eq!(rtx_scale(3840., 2160., 3840., 2160.), 100);
        assert_eq!(rtx_scale(3840., 2160., 7680., 4320.), 100);
    }
}
