//! Shader diagnostics for clients that can report libmpv render passes.
use rustyfin_core::preferences::Shader;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderTone {
    Normal,
    Muted,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShaderStatus {
    Off,
    Checking,
    Running {
        passes: usize,
        milliseconds: Option<f64>,
    },
    BelowScale {
        scale: f64,
        required: f64,
    },
    NoPasses,
    Unavailable,
    Failed,
    RtxRunning {
        scale: f64,
        driver_accepted: bool,
    },
    RtxAtUhd,
    RtxUnavailable(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderPass {
    pub description: String,
    pub nanoseconds: u64,
}

#[derive(serde::Deserialize)]
pub(super) struct RenderPasses<'a> {
    #[serde(borrow)]
    fresh: Vec<RenderPass<'a>>,
    #[serde(borrow)]
    redraw: Vec<RenderPass<'a>>,
}

#[derive(serde::Deserialize)]
struct RenderPass<'a> {
    desc: std::borrow::Cow<'a, str>,
    last: u64,
}

impl RenderPass<'_> {
    fn contains_shader_stage(&self, name: &str) -> bool {
        // gpu-next reports the description directly. The OpenGL renderer labels
        // each hooked plane and can combine several stages in one timed pass.
        self.desc.split(" + ").any(|stage| {
            stage == name
                || stage
                    .strip_prefix("user shader: ")
                    .and_then(|text| text.strip_suffix(')')?.rsplit_once(" ("))
                    .is_some_and(|(description, _plane)| description == name)
        })
    }
}

impl RenderPasses<'_> {
    pub(super) fn has_enhancement_layer(&self) -> bool {
        self.fresh.iter().chain(&self.redraw).any(|pass| {
            pass.desc
                .split(", ")
                .any(|stage| stage == "enhancement layer")
        })
    }

    pub(super) fn shader_stats(
        &self,
        shader: &Shader,
        names: &[String],
    ) -> Option<(ShaderStatus, Vec<ShaderPass>)> {
        for passes in [&self.fresh, &self.redraw] {
            // The 16-feature FSRCNNX shader shares many descriptions with the
            // 8-feature variant. Ignore the previous preset's cached frame.
            if matches!(shader, Shader::Fsrcnnx8 | Shader::Fsrcnnx16)
                && passes
                    .iter()
                    .any(|p| p.contains_shader_stage("feature map 3"))
                    != (*shader == Shader::Fsrcnnx16)
            {
                continue;
            }
            let mut stages = Vec::new();
            let mut nanoseconds = 0f64;
            let mut has_timings = true;
            for pass in passes {
                if names.iter().any(|name| pass.contains_shader_stage(name)) {
                    stages.push(ShaderPass {
                        description: pass
                            .desc
                            .strip_prefix("user shader: ")
                            .unwrap_or(&pass.desc)
                            .to_owned(),
                        nanoseconds: pass.last,
                    });
                    nanoseconds += pass.last as f64;
                    has_timings &= pass.last > 0;
                }
            }
            if !stages.is_empty() {
                return Some((
                    ShaderStatus::Running {
                        passes: stages.len(),
                        milliseconds: has_timings.then_some(nanoseconds / 1_000_000.),
                    },
                    stages,
                ));
            }
        }
        None
    }
}

impl ShaderStatus {
    pub fn readout(self) -> (&'static str, String, ShaderTone) {
        match self {
            ShaderStatus::Off => (
                "Off",
                "Using the scaling preset from Playback settings.".into(),
                ShaderTone::Normal,
            ),
            ShaderStatus::Checking => (
                "Checking",
                "Waiting for mpv to render the selected shader.".into(),
                ShaderTone::Muted,
            ),
            ShaderStatus::Running {
                passes,
                milliseconds,
            } => {
                let unit = if passes == 1 { "pass" } else { "passes" };
                let mut detail = format!("mpv reported {passes} shader {unit}");
                if let Some(ms) = milliseconds {
                    let time = if ms < 0.01 {
                        "<0.01".into()
                    } else {
                        format!("{ms:.2}")
                    };
                    detail.push_str(&format!(" · {time} ms GPU time"));
                }
                ("Running", detail, ShaderTone::Normal)
            }
            ShaderStatus::BelowScale { scale, required } => (
                "Skipped",
                format!("Scaling at {scale:.2}×. This preset needs more than {required:.2}×."),
                ShaderTone::Muted,
            ),
            ShaderStatus::RtxRunning {
                scale,
                driver_accepted,
            } => (
                "RTX filter running",
                if driver_accepted {
                    format!("{scale:.2}× output. The NVIDIA driver accepted the VSR request.")
                } else {
                    format!("{scale:.2}× output. See the NVIDIA App for AI enhancement status.")
                },
                ShaderTone::Normal,
            ),
            ShaderStatus::RtxUnavailable(reason) => {
                ("RTX unavailable", reason.into(), ShaderTone::Warning)
            }
            ShaderStatus::RtxAtUhd => (
                "Skipped",
                "The source already reaches the 4K RTX output limit.".into(),
                ShaderTone::Muted,
            ),
            ShaderStatus::NoPasses => (
                "Unconfirmed",
                "mpv has reported no matching render passes yet.".into(),
                ShaderTone::Muted,
            ),
            ShaderStatus::Unavailable => (
                "Unconfirmed",
                "Render statistics are unavailable from mpv.".into(),
                ShaderTone::Muted,
            ),
            ShaderStatus::Failed => (
                "Shader error",
                "Choose another shader or select Off.".into(),
                ShaderTone::Warning,
            ),
        }
    }
}

impl RenderPasses<'_> {
    pub(super) fn dither_depth(&self) -> Option<u8> {
        // gpu-next exposes libplacebo's final quantization stage through vo-passes.
        // Source, swapchain and intermediate texture depths can all differ from this.
        self.fresh
            .iter()
            .rev()
            .chain(self.redraw.iter().rev())
            .find_map(|pass| {
                let (_, args) = pass
                    .desc
                    .split_once("dithering (")
                    .or_else(|| pass.desc.split_once("error diffusion ("))?;
                let (args, _) = args.split_once(" bits)")?;
                args.rsplit(", ")
                    .next()?
                    .parse::<u8>()
                    .ok()
                    .filter(|n| *n > 0)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_rendered_dither_pass_only() {
        for (desc, depth) in [
            ("color encoding, dithering (8 bits)", Some(8)),
            ("dithering (10 bits), output", Some(10)),
            ("error diffusion (sierra-lite, 12 bits)", Some(12)),
            ("color encoding (10 bits)", None),
        ] {
            let passes = RenderPasses {
                fresh: vec![],
                redraw: vec![RenderPass {
                    desc: desc.into(),
                    last: 0,
                }],
            };
            assert_eq!(passes.dither_depth(), depth);
        }
    }
}
