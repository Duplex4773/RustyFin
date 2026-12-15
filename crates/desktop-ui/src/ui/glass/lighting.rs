//! Sample the decoded artwork once, never the desktop or video surface.
use super::*;
use crate::preferences::{AppearancePreferences, ArtworkEffect};
use std::time::Duration;

const LIGHT_SPEED: f32 = 0.37;

pub(super) fn strength(level: ArtworkEffect) -> f32 {
    match level {
        ArtworkEffect::Off => 0.,
        ArtworkEffect::Subtle => 0.36,
        ArtworkEffect::Vivid => 0.66,
        ArtworkEffect::Bold => 1.,
    }
}

#[derive(Default)]
pub(in crate::ui) struct Lighting {
    adaptive: f32,
    live: f32,
    phase: f32,
    pub(super) background_phase: f32,
    last: Option<Instant>,
    last_scroll: Option<Instant>,
    redraw_pending: bool,
}

impl Lighting {
    pub(in crate::ui) fn scrolling(&mut self) {
        self.last_scroll = Some(Instant::now());
    }

    fn tick(&mut self, prefs: AppearancePreferences, running: bool, now: Instant) {
        self.adaptive = strength(prefs.adaptive_light);
        self.live = if prefs.reduce_motion {
            0.
        } else {
            strength(prefs.live_backdrops)
        };
        let speed = atmosphere::speed(prefs);
        let active = running
            && (self.live > 0. || speed > 0.)
            && self
                .last_scroll
                .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(180));
        if active && let Some(last) = self.last {
            // Never catch up for time spent minimised, decoding or navigating.
            let dt = now.duration_since(last).as_secs_f32().min(0.08);
            if self.live > 0. {
                self.phase = (self.phase + dt * LIGHT_SPEED) % std::f32::consts::TAU;
            }
            self.background_phase = (self.background_phase + dt * speed) % std::f32::consts::TAU;
        }
        self.last = active.then_some(now);
    }
}

impl crate::ui::Library {
    pub(in crate::ui) fn update_lighting(
        &mut self,
        image: Option<&RenderImage>,
        w: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let glass = &mut self.artwork.glass;
        let mut prefs = self.prefs.appearance;
        prefs.reduce_motion |= !crate::ui::scrolling::animations_enabled(cx);
        if image.is_none() || matches!(glass.source.1, ArtworkSurface::Ambient) {
            prefs.live_backdrops = ArtworkEffect::Off;
            prefs.adaptive_light = ArtworkEffect::Off;
        }
        let running = w.is_window_active()
            && self.server.is_some()
            && self.adding_connection.is_none()
            && self.player.is_none()
            && self.settings_overlay.is_none()
            && self.state.organizer.is_none()
            && self.gallery.session.is_none()
            && self.popup_menu.is_none();
        let near_hero = self.state.page_scroll().offset().y > px(-40.);
        let light = &mut glass.lighting;
        if self.state.shelf_motion.is_some() || self.state.wheel_motion.is_some() {
            light.scrolling();
        }
        let animate_background = atmosphere::speed(prefs) > 0.;
        light.tick(
            prefs,
            running && (near_hero || animate_background),
            Instant::now(),
        );
        if let (Some(layer), Some(image)) = (&mut glass.layers, image)
            && (light.live > 0. || light.adaptive > 0.)
        {
            layer.edge.get_or_insert_with(|| EdgeLight::sample(image));
        }
        let animate_highlight = near_hero
            && light.live > 0.
            && glass
                .layers
                .as_ref()
                .and_then(|l| l.edge.as_ref())
                .is_some_and(|edge| edge.highlight.is_some());
        // Use one capped redraw for both effects, even when no art is loaded.
        if running && !light.redraw_pending && (animate_background || animate_highlight) {
            light.redraw_pending = true;
            cx.spawn_in(w, async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let _ = view.update(cx, |s, cx| {
                    s.artwork.glass.lighting.redraw_pending = false;
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

// A horizontal gradient would tint faces and lift both black corners. Use two
// separate edge pools and a smaller bloom aligned with a bright patch instead.
pub(super) struct EdgeLight {
    rim: Arc<RenderImage>,
    spill: Arc<RenderImage>,
    highlight: Option<Arc<RenderImage>>,
}

fn frames(
    bytes: &[u8],
    width: usize,
    height: usize,
) -> (image::RgbaImage, Option<image::RgbaImage>) {
    let mut sums = [[0f32; 4]; 2];
    let mut hotspot = (0f32, 0., 0., rgb(0));
    for j in 1..18 {
        for i in 1..36 {
            let (x, y) = (i as f32 / 36., j as f32 / 18.);
            let index = ((height * j / 18) * width + width * i / 36) * 4;
            let Some(&[b, g, r, a]) = bytes.get(index..index + 4) else {
                continue;
            };
            if a < 160 {
                continue;
            }
            let (r, g, b) = (r as f32 / 255., g as f32 / 255., b as f32 / 255.);
            let hi = r.max(g).max(b);
            if hi < 0.095 {
                continue;
            }
            let chroma = hi - r.min(g).min(b);
            let weight = (0.025 + chroma) * (x - 0.5).abs();
            let pool = &mut sums[usize::from(x >= 0.5)];
            for (sum, value) in pool.iter_mut().zip([r, g, b, 1.]) {
                *sum += weight * value;
            }
            let score = hi * (0.5 + chroma) * (0.45 + (x - 0.5).abs());
            if score > hotspot.0 {
                hotspot = (score, x, y, Rgba { r, g, b, a: 1. });
            }
        }
    }
    let [left, right] = sums.map(|[r, g, b, n]| {
        if n == 0. {
            return gpui::rgba(0);
        }
        let h = Hsla::from(Rgba {
            r: r / n,
            g: g / n,
            b: b / n,
            a: 1.,
        });
        Rgba::from(hsla(h.h, (h.s * 1.4).min(0.83), 0.46, (h.s * 4.).min(1.)))
    });
    let texture = |pixel: &dyn Fn(f32, f32) -> (Rgba, f32)| {
        image::RgbaImage::from_fn(98, 50, |i, j| {
            let x = i.saturating_sub(1).min(95) as f32 / 95.;
            let y = j.saturating_sub(1).min(47) as f32 / 47.;
            let (c, a) = pixel(x, y);
            image::Rgba([c.b, c.g, c.r, a].map(|v| (v * 255.).round() as u8))
        })
    };
    let rim = texture(&|x, y| {
        let centre = if x < 0.5 { 0.19 } else { 0.81 };
        let tint = if x < 0.5 { left } else { right };
        let edge = (1. - ((x - centre) / 0.31).powi(2)).max(0.);
        let mask = ease((x.min(1. - x) * 11.).min(1.));
        (tint, 0.34 * tint.a * mask * edge * edge * ease(y))
    });
    let (score, x0, y0, colour) = hotspot;
    let highlight = (score > 0.1).then(|| {
        texture(&|x, y| {
            let blur = (-((x - x0) * 3.7).powi(2) - ((y - y0) * 2.6).powi(2)).exp();
            let edge = (x.min(1. - x) * y.min(1. - y) * 65.).min(1.);
            (colour, 0.22 * blur * ease(edge))
        })
    });
    (rim, highlight)
}

impl EdgeLight {
    fn sample(image: &RenderImage) -> Self {
        let size = image.size(0);
        let (rim, highlight) = frames(
            image.as_bytes(0).unwrap_or_default(),
            size.width.0 as usize,
            size.height.0 as usize,
        );
        Self::from_frames(rim, highlight)
    }

    fn from_frames(rim: image::RgbaImage, highlight: Option<image::RgbaImage>) -> Self {
        let texture = |pixels| Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        Self {
            spill: texture(image::imageops::flip_vertical(&rim)),
            rim: texture(rim),
            highlight: highlight.map(texture),
        }
    }

    pub(super) fn release(self, w: &mut Window, cx: &mut App) {
        cx.drop_image(self.rim, Some(w));
        cx.drop_image(self.spill, Some(w));
        if let Some(h) = self.highlight {
            cx.drop_image(h, Some(w));
        }
    }
}

impl ArtworkGlass {
    pub(in crate::ui) fn edge_light(&self, shelf: bool) -> Option<Div> {
        self.light_layer(shelf, &self.lighting)
    }

    /// The sample uses the banner textures with an independent clock. Never
    /// advance the suspended page or mutate the saved strengths to compare.
    pub(in crate::ui) fn preview_light(
        &mut self,
        image: &RenderImage,
        prefs: AppearancePreferences,
        elapsed: Duration,
    ) -> Option<Div> {
        let mut light = Lighting::default();
        light.tick(prefs, false, Instant::now());
        if (light.live > 0. || light.adaptive > 0.)
            && let Some(layer) = &mut self.layers
        {
            layer.edge.get_or_insert_with(|| EdgeLight::sample(image));
        }
        light.phase = (elapsed.as_secs_f32() * LIGHT_SPEED).min(std::f32::consts::TAU);
        self.light_layer(false, &light)
    }

    fn light_layer(&self, shelf: bool, light: &Lighting) -> Option<Div> {
        if light.adaptive == 0. && (shelf || light.live == 0.) {
            return None;
        }
        let mut layer = div().absolute().inset_0().overflow_hidden();
        let paint = |mut layer: Div, edge: &EdgeLight, weight: f32| {
            if light.adaptive > 0. {
                let rim = if shelf { &edge.spill } else { &edge.rim };
                layer = layer.child(padded_image(rim.clone()).opacity(weight * light.adaptive));
            }
            if !shelf
                && light.live > 0.
                && let Some(h) = &edge.highlight
            {
                let x = 0.044 * light.phase.sin();
                let y = 0.025 * (light.phase * 2.).sin();
                let pulse = 0.56 + 0.42 * light.phase.cos();
                layer = layer.child(
                    img(h.clone())
                        .absolute()
                        .object_fit(ObjectFit::Fill)
                        .left(relative(x - 0.06))
                        .top(relative(y - 0.04))
                        .w(relative(1.12))
                        .h(relative(1.08))
                        .opacity(weight * light.live * pulse),
                );
            }
            layer
        };
        for (art, weight) in self.visible_layers() {
            if let Some(edge) = &art.edge {
                layer = paint(layer, edge, weight);
            }
        }
        Some(layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regions_preserve_bgra_and_black_edges() {
        let bytes: Vec<u8> = (0..36)
            .flat_map(|i| {
                if i < 18 {
                    [220, 85, 12, 255]
                } else {
                    [18, 86, 250, 255]
                }
            })
            .collect();
        let (rim, spot) = frames(&bytes, 36, 1);
        let left = rim.get_pixel(20, 48);
        let right = rim.get_pixel(78, 48);
        assert!(left[0] > left[2] && right[2] > right[0] && left[3] > 0);
        assert_eq!(rim.get_pixel(0, 48)[3], 0);
        assert_eq!(rim.get_pixel(78, 0)[3], 0);
        assert!(spot.is_some());
        let (dark, spot) = frames(&[0, 0, 0, 255], 1, 1);
        assert!(spot.is_none() && dark.pixels().all(|p| p[3] == 0));
    }
    #[test]
    fn background_clock_pauses_during_scroll_and_reduced_motion() {
        let mut clock = Lighting::default();
        let mut prefs = AppearancePreferences::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        clock.tick(prefs, true, t);
        clock.tick(prefs, true, at(40));
        let phase = clock.background_phase;
        assert!(phase > 0.);
        clock.last_scroll = Some(at(41));
        clock.tick(prefs, true, at(100));
        clock.tick(prefs, true, at(500));
        assert_eq!(clock.background_phase, phase);
        prefs.reduce_motion = true;
        clock.tick(prefs, true, at(540));
        assert_eq!(clock.background_phase, phase);
        assert!(clock.last.is_none());
    }
    #[test]
    fn live_light_pauses_without_replaying_elapsed_time() {
        let mut clock = Lighting::default();
        let mut prefs = AppearancePreferences {
            live_backdrops: ArtworkEffect::Bold,
            adaptive_light: ArtworkEffect::Subtle,
            ..Default::default()
        };
        let t = Instant::now();
        clock.tick(prefs, true, t);
        clock.tick(prefs, true, t + Duration::from_millis(40));
        let angle = clock.phase;
        assert!(angle > 0. && clock.adaptive < clock.live);
        clock.tick(prefs, false, t + Duration::from_secs(1));
        clock.tick(prefs, true, t + Duration::from_secs(3));
        assert_eq!(angle, clock.phase);
        clock.last_scroll = Some(t + Duration::from_secs(3));
        clock.tick(prefs, true, t + Duration::from_millis(3040));
        assert_eq!(angle, clock.phase);
        prefs.reduce_motion = true;
        clock.tick(prefs, true, t + Duration::from_secs(4));
        assert!(clock.live == 0. && clock.adaptive > 0.);
    }
}
