//! Light in the negative space between shelves. Paint before any media or text.
use super::*;
use crate::preferences::{AppearancePreferences, ArtworkEffect, BackgroundLight, BackgroundMotion};
use gpui::{Pixels, Shader, ShaderInstance, ShaderSource};

pub(in crate::ui) fn enabled(prefs: AppearancePreferences) -> bool {
    prefs.background_intensity != ArtworkEffect::Off
}

pub(in crate::ui) fn speed(prefs: AppearancePreferences) -> f32 {
    if !enabled(prefs) || prefs.reduce_motion {
        return 0.;
    }
    match prefs.background_motion {
        BackgroundMotion::Still => 0.,
        BackgroundMotion::Slow => 0.14,
        BackgroundMotion::Normal => 0.24,
        BackgroundMotion::Fast => 0.39,
    }
}

fn shader() -> &'static Shader {
    static SHADER: OnceLock<Shader> = OnceLock::new();
    SHADER.get_or_init(|| {
        Shader::new(ShaderSource::new(
            "Background light",
            include_str!("atmosphere.wgsl"),
        ))
        .expect("valid bundled background light shader")
    })
}

impl ArtworkGlass {
    /// Both the Settings strip and the full viewport use the same shader.
    /// Keep the preview clock independent of the suspended library.
    pub(in crate::ui) fn background_light(
        &self,
        prefs: AppearancePreferences,
        top: Pixels,
        preview_seconds: Option<f32>,
    ) -> Option<Div> {
        if !enabled(prefs) {
            return None;
        }
        let phase = preview_seconds.map_or(self.lighting.background_phase, |s| s * speed(prefs));
        let style = match prefs.background_light {
            BackgroundLight::Waterline => 0.,
            BackgroundLight::Aurora => 1.,
            BackgroundLight::Beacon => 2.,
            BackgroundLight::Eclipse => 3.,
        };
        let mut instance = ShaderInstance::at(phase)
            .param(0, style)
            .param(1, lighting::strength(prefs.background_intensity));
        if let Some(colours) = self.surface_colours() {
            instance = instance
                .color(0, colours.accent)
                .param(2, 0.24 * lighting::strength(prefs.adaptive_light));
        }
        Some(
            div().absolute().inset_0().top(top).overflow_hidden().child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        if bounds.size.height > px(0.) && bounds.size.width > px(0.) {
                            w.paint_shader(bounds, px(0.).into(), shader(), instance);
                        }
                    },
                )
                .size_full(),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_shader_validates_with_the_gpui_prelude() {
        assert_eq!(shader().label().as_ref(), "Background light");
    }

    #[test]
    fn background_motion_is_independent_of_artwork_effects() {
        let mut prefs = AppearancePreferences::default();
        let slow = speed(prefs);
        prefs.background_motion = BackgroundMotion::Normal;
        let normal = speed(prefs);
        prefs.background_motion = BackgroundMotion::Fast;
        assert!(slow > 0. && slow < normal && normal < speed(prefs));
        prefs.reduce_motion = true;
        assert!(enabled(prefs));
        assert_eq!(speed(prefs), 0.);
        prefs.reduce_motion = false;
        prefs.background_motion = BackgroundMotion::Still;
        assert!(enabled(prefs));
        assert_eq!(speed(prefs), 0.);
        prefs.background_motion = BackgroundMotion::Normal;
        prefs.background_intensity = ArtworkEffect::Off;
        prefs.live_backdrops = ArtworkEffect::Bold;
        assert!(!enabled(prefs));
        assert_eq!(speed(prefs), 0.);
    }
}
