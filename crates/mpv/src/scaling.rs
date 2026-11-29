use super::*;

pub(super) struct ScalingOption {
    name: &'static str,
    preset: &'static str,
    default: String,
}

impl Mpv {
    pub(super) fn read_scaling_defaults(&mut self) -> Result<()> {
        // Capture this renderer's defaults before the first video. In particular
        // the default chroma filter can be empty, which means inherit the luma filter.
        for &(name, preset) in self.scaling.overrides() {
            let property = CString::new(format!("options/{name}"))?;
            let default = self
                .query_string_property(&property)
                .with_context(|| format!("Reading mpv's default {name}"))?;
            self.scaling_options.push(ScalingOption {
                name,
                preset,
                default,
            });
        }
        Ok(())
    }

    pub(super) fn set_scaling_active(&self, active: bool) -> Result<()> {
        let apply = |option: &ScalingOption, active| {
            let value = if active {
                option.preset
            } else {
                &option.default
            };
            self.run(&["set", option.name, value])
                .with_context(|| format!("Setting mpv option {}={value}", option.name))
        };
        for (i, option) in self.scaling_options.iter().enumerate() {
            if let Err(error) = apply(option, active) {
                for previous in self.scaling_options[..i].iter().rev() {
                    apply(previous, !active)
                        .with_context(|| format!("Restoring scaling after {error:#}"))?;
                }
                return Err(error);
            }
        }
        Ok(())
    }
}
