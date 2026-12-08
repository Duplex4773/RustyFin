use super::theme::{
    AMBIENT_BASE, AMBIENT_INDIGO, AMBIENT_MIDNIGHT, BG, SELECTED, SURFACE, TEXT, artwork_hero_scrim,
};
use crate::preferences::{ArtworkColourIntensity, FeaturedBackground};
use gpui::{App, Div, Hsla, ImageId, RenderImage, Rgba, Window, hsla, rgb};
use gpui::{Bounds, ObjectFit, canvas, div, img, point, prelude::*, px, relative, size};
use std::{
    sync::{Arc, OnceLock},
    time::Instant,
};

const NEUTRAL: u32 = SURFACE;
const WASH_WIDTH: u32 = 144;
const WASH_HEIGHT: u32 = 96;
// Leave enough range for the blue highlight in the fallback palette.
const DITHER_ALPHA: u8 = 175;
const DITHER_TILE: u32 = 512;

struct Palette {
    tint: Hsla,
    accent: Hsla,
    main_x: f32,
}

fn relative_luminance(colour: Rgba) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
}

fn featured_accent_colour(palette: &Palette) -> Option<Rgba> {
    if palette.tint == Hsla::from(rgb(NEUTRAL)) {
        return None;
    }
    let colour = hsla(palette.tint.h, palette.tint.s.min(0.38), 0.84, 1.).into();
    let contrast = (relative_luminance(colour) + 0.05) / (relative_luminance(rgb(SELECTED)) + 0.05);
    Some(if contrast >= 4.5 { colour } else { rgb(TEXT) })
}

pub(super) fn artwork_accent(image: &RenderImage) -> Option<Rgba> {
    let size = image.size(0);
    featured_accent_colour(&artwork_palette(
        image.as_bytes(0)?,
        size.width.0 as usize,
        size.height.0 as usize,
    ))
}

// Bake the diffuse light once at palette changes. Every translucent panel sees
// the same window-space lighting, even while the content above it scrolls.
fn ambient_frame(palette: Option<&Palette>) -> image::RgbaImage {
    let palette = palette.filter(|p| p.tint != Hsla::from(rgb(NEUTRAL)));
    let light = |hue: Hsla| Rgba::from(hsla(hue.h, hue.s.min(0.42), 0.44, 1.));
    let primary = palette.map_or(rgb(AMBIENT_INDIGO), |p| light(p.tint));
    let secondary = palette.map_or(rgb(0x273b4b), |p| light(p.accent));
    let origin = palette.map_or(0.78, |p| p.main_x);
    let pool = |x: f32, y: f32| (-(x * x + y * y) * 1.6).exp();
    image::RgbaImage::from_fn(WASH_WIDTH + 2, WASH_HEIGHT + 2, |ix, iy| {
        let x = ix.saturating_sub(1).min(WASH_WIDTH - 1) as f32 / (WASH_WIDTH - 1) as f32;
        let y = iy.saturating_sub(1).min(WASH_HEIGHT - 1) as f32 / (WASH_HEIGHT - 1) as f32;
        let mix = |under: Rgba, over: Rgba, a| under.blend(Rgba { a, ..over });
        let base = mix(
            rgb(AMBIENT_BASE),
            rgb(AMBIENT_MIDNIGHT),
            (1. - y) * 0.65 + x * 0.35,
        );
        let primary_alpha = if palette.is_some() { 0.22 } else { 0.64 };
        let glow = mix(
            base,
            primary,
            primary_alpha * pool((x - origin) / 0.57, (y - 0.15) / 0.54),
        );
        let ink = mix(
            glow,
            secondary,
            0.19 * pool((x + origin - 1.) / 0.45, (y - 0.78) / 0.50),
        );
        // Preserve fractional dark tones in the 8-bit atlas. The final tile
        // composites near-black over this expanded range at display resolution.
        let a = f32::from(DITHER_ALPHA) / 255.;
        let encode = |c: f32| ((255. * c - 2. * a) / (1. - a)).round() as u8;
        image::Rgba([encode(ink.b), encode(ink.g), encode(ink.r), 255])
    })
}

fn dither_frame() -> image::RgbaImage {
    // Each 4 × 4 block has mean grey 2. Scramble the ranks between blocks
    // to avoid visible repeating diagonals and keep the grain still at rest.
    const RANKS: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    image::RgbaImage::from_fn(DITHER_TILE, DITHER_TILE, |x, y| {
        let block = (x / 4) + (y / 4) * (DITHER_TILE / 4);
        let seed = block.wrapping_mul(0x9e3779b9);
        let mask = ((seed ^ (seed >> 16)).wrapping_mul(0x85ebca6b) >> 28) as u8;
        let rank = RANKS[((y % 4) * 4 + x % 4) as usize] ^ mask;
        let grey = rank.count_ones() as u8;
        image::Rgba([grey, grey, grey, DITHER_ALPHA])
    })
}

fn ambient_dither() -> impl IntoElement {
    static TILE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    canvas(
        |_, _, _| (),
        |bounds, _, w, _| {
            let tile = TILE.get_or_init(|| {
                Arc::new(RenderImage::new(vec![image::Frame::new(dither_frame())]))
            });
            let side = px(DITHER_TILE as f32 / w.scale_factor());
            let cols = (bounds.size.width / side).ceil() as usize;
            let rows = (bounds.size.height / side).ceil() as usize;
            for y in 0..rows {
                for x in 0..cols {
                    let origin = bounds.origin + point(side * x as f32, side * y as f32);
                    let _ = w.paint_image(
                        Bounds::new(origin, size(side, side)),
                        Bounds::new(origin, size(side, side)),
                        px(0.).into(),
                        tile.clone(),
                        0,
                        false,
                    );
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

// Put the one-texel guard outside the parent's clip, so linear filtering at
// the visible edge never samples the next image in the sprite atlas.
fn padded_image(image: Arc<RenderImage>) -> gpui::Img {
    let size = image.size(0);
    let dx = 1. / (size.width.0 - 2) as f32;
    let dy = 1. / (size.height.0 - 2) as f32;
    img(image)
        .absolute()
        .left(relative(-dx))
        .top(relative(-dy))
        .w(relative(1. + 2. * dx))
        .h(relative(1. + 2. * dy))
        .object_fit(ObjectFit::Fill)
}

// Sample the decoded GPUI frame in BGRA order. Give coloured midtones a vote,
// so letterboxing, white lettering and black shadows don't dominate the tint.
fn artwork_palette(pixels: &[u8], width: usize, height: usize) -> Palette {
    let mut hues = [0_f32; 24];
    let mut positions = [0_f32; 24];
    let (pixels, _) = pixels.as_chunks::<4>();
    for y in (0..height).step_by(height.div_ceil(24).max(1)) {
        for x in (0..width).step_by(width.div_ceil(40).max(1)) {
            let [b, g, r, a] = pixels[y * width + x];
            let color = Hsla::from(rgb(u32::from_be_bytes([0, r, g, b])));
            if a < 128 || color.s < 0.13 || !(0.10..0.90).contains(&color.l) {
                continue;
            }
            let bin = (color.h * 24.).round() as usize % 24;
            let vote = color.s * (1. - (2. * color.l - 1.).abs());
            hues[bin] += vote;
            positions[bin] += vote * (x as f32 + 0.5) / width as f32;
        }
    }
    let (bin, weight) = hues
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    if *weight < 1. {
        return Palette {
            tint: rgb(NEUTRAL).into(),
            accent: hsla(0., 0., 0.23, 1.),
            main_x: 0.69,
        };
    }
    let tint = hsla(bin as f32 / 24., 0.36, 0.185, 1.);
    let accent = (0..24)
        .filter(|&i| (3..=21).contains(&bin.abs_diff(i)) && hues[i] > weight * 0.05)
        .max_by(|&a, &b| hues[a].total_cmp(&hues[b]));
    let main_x = positions[bin] / weight;
    let main_on_left = accent.is_some_and(|i| main_x < positions[i] / hues[i]);
    Palette {
        tint,
        accent: hsla(
            accent.unwrap_or(bin) as f32 / 24.,
            if accent.is_some() { 0.42 } else { 0.25 },
            0.32,
            1.,
        ),
        main_x: if main_on_left { 0.23 } else { 0.77 } + (main_x - 0.5) * 0.18,
    }
}

// One continuous light field for the whole page. Each section shows a slice of
// this texture so the colour also runs through the open space between shelves.
fn wash_frame(palette: &Palette) -> image::RgbaImage {
    let mut main = palette.tint;
    if main.s < 0.25 {
        main.s = 0.03;
        main.l = 0.17;
    } else {
        main.s = 0.56;
        main.l = 0.28;
    }
    let pool = |x: f32, y: f32| (-1.65 * (x * x + y * y)).exp();
    let main = Rgba::from(main);
    let accent = Rgba::from(palette.accent);
    // Duplicate the edge texels so linear filtering stays inside this image's
    // atlas tile, even where the wash starts and ends over bright artwork.
    image::RgbaImage::from_fn(WASH_WIDTH + 2, WASH_HEIGHT + 2, |ix, iy| {
        let x = ix.saturating_sub(1).min(WASH_WIDTH - 1) as f32 / (WASH_WIDTH - 1) as f32;
        let y = iy.saturating_sub(1).min(WASH_HEIGHT - 1) as f32 / (WASH_HEIGHT - 1) as f32;
        let primary = pool((x - palette.main_x) / 0.57, (y - 0.46) / 0.60);
        let secondary = pool((x - (1. - palette.main_x)) / 0.47, (y - 0.61) / 0.43);
        let ink = rgb(BG)
            .blend(Rgba {
                a: secondary,
                ..accent
            })
            .blend(Rgba { a: primary, ..main });
        let alpha = ease((y / 0.42).min(1.)) * ease(((1. - y) / 0.42).min(1.));
        image::Rgba([ink.b, ink.g, ink.r, alpha].map(|c| (255. * c).round() as u8))
    })
}

fn featured_background_frame(
    palette: &Palette,
    mode: FeaturedBackground,
    intensity: ArtworkColourIntensity,
) -> Option<image::RgbaImage> {
    if mode == FeaturedBackground::OledBlack || palette.tint == Hsla::from(rgb(NEUTRAL)) {
        return None;
    }
    let (saturation, luminance, strength) = match intensity {
        ArtworkColourIntensity::Subtle => (1., 0.39, 1.),
        ArtworkColourIntensity::Vivid => (1.4, 0.44, 1.18),
        ArtworkColourIntensity::Bold => (1.85, 0.49, 1.40),
    };
    let light = |hue: Hsla| Rgba::from(hsla(hue.h, (hue.s * saturation).min(0.84), luminance, 1.));
    let (left, right) = if palette.main_x < 0.5 {
        (light(palette.tint), light(palette.accent))
    } else {
        (light(palette.accent), light(palette.tint))
    };
    let pool = |x: f32, y: f32| (-(x * x + y * y)).exp();
    Some(image::RgbaImage::from_fn(
        WASH_WIDTH + 2,
        WASH_HEIGHT + 2,
        |ix, iy| {
            let x = ix.saturating_sub(1).min(WASH_WIDTH - 1) as f32 / (WASH_WIDTH - 1) as f32;
            let y = iy.saturating_sub(1).min(WASH_HEIGHT - 1) as f32 / (WASH_HEIGHT - 1) as f32;
            let vertical = ease((y / 0.32).min(1.)) * ease(((1. - y) / 0.36).min(1.));
            let (l, r) = match mode {
                FeaturedBackground::ArtworkHalo => {
                    let edge = ease((x.min(1. - x) / 0.12).min(1.));
                    (
                        edge * 0.30 * pool((x - 0.23) / 0.20, (y - 0.56) / 0.30),
                        edge * 0.46 * pool((x - 0.82) / 0.20, (y - 0.51) / 0.37),
                    )
                }
                FeaturedBackground::ArtworkWash => (0.47 * (1. - x).powi(2), 0.60 * x.powi(2)),
                FeaturedBackground::OledBlack => (0., 0.),
            };
            let opacity = l + r;
            let ink = left.blend(Rgba {
                a: r / opacity.max(f32::EPSILON),
                ..right
            });
            // Keep the richest part of the wash in the open artwork and shade
            // its lower-left portion where the title, synopsis and controls sit.
            let copy = (1. - ease((x / 0.52).min(1.))) * ease(((y - 0.48) / 0.32).clamp(0., 1.));
            let alpha = (vertical * opacity * strength * (1. - 0.72 * copy)).min(1.);
            image::Rgba([ink.b, ink.g, ink.r, alpha].map(|c| (255. * c).round() as u8))
        },
    ))
}

// A low-resolution translucent ellipse behind the hero copy. Position it on
// the copy side and borrow the image hue without tinting the whole backdrop.
fn hero_glow_frame(palette: &Palette) -> image::RgbaImage {
    let light = Rgba::from(hsla(palette.tint.h, palette.tint.s.min(0.45), 0.52, 1.));
    let peak = if palette.tint == Hsla::from(rgb(NEUTRAL)) {
        0.09
    } else {
        0.29
    };
    let center = 0.24 + palette.main_x * 0.12;
    image::RgbaImage::from_fn(128, 64, |ix, iy| {
        let x = ix as f32 / 127.;
        let y = iy as f32 / 63.;
        let dx = (x - center) / 0.43;
        let dy = (y - 0.51) / 0.49;
        let falloff = (1. - dx * dx - dy * dy).clamp(0., 1.);
        let alpha = ease(falloff) * peak;
        image::Rgba([light.b, light.g, light.r, alpha].map(|c| (255. * c).round() as u8))
    })
}

fn shelf_light_frame(light: Rgba) -> image::RgbaImage {
    // Use the whole alpha range for the feather. The shelf sets the intensity
    // when compositing so the dim edge doesn't quantise into visible bands.
    let [b, g, r] = [light.b, light.g, light.r].map(|v| (255. * v).round() as u8);
    image::RgbaImage::from_fn(161, 97, |ix, iy| {
        // Peak behind the heading and first thumbnail, with a long trailing fade.
        let x = (ix as f32 - 32.) / if ix < 32 { 31. } else { 127. };
        let y = (iy as f32 - 20.) / if iy < 20 { 19. } else { 75. };
        let weight = ease((1. - x * x - y * y).max(0.));
        image::Rgba([b, g, r, (255. * weight).round() as u8])
    })
}

#[derive(Clone, Copy)]
pub(super) struct ArtworkColours {
    pub(super) dominant: Rgba,
    pub(super) secondary: Rgba,
    pub(super) accent: Rgba,
}

struct ArtworkLayers {
    colours: Option<ArtworkColours>,
    ambient: Arc<RenderImage>,
    glow: Arc<RenderImage>,
    featured_background: Option<Arc<RenderImage>>,
    wash: Option<Arc<RenderImage>>,
    diffuse: Arc<RenderImage>,
}

impl ArtworkLayers {
    fn release(self, w: &mut Window, cx: &mut App) {
        cx.drop_image(self.ambient, Some(w));
        cx.drop_image(self.glow, Some(w));
        cx.drop_image(self.diffuse, Some(w));
        if let Some(background) = self.featured_background {
            cx.drop_image(background, Some(w));
        }
        if let Some(wash) = self.wash {
            cx.drop_image(wash, Some(w));
        }
    }
}

// The panel only needs broad patches of colour. Sample a small fixed grid from
// the same decoded BGRA frame as the marquee, then diffuse it once per image.
fn frosted_frame(bytes: &[u8], width: usize, height: usize) -> image::RgbaImage {
    let (pixels, _) = bytes.as_chunks::<4>();
    let small = image::RgbaImage::from_fn(48, 16, |x, y| {
        let mut sum = [0u32; 4];
        for dy in 0..4 {
            for dx in 0..4 {
                let sx = (x as usize * 8 + dx * 2 + 1) * width / (48 * 8);
                let sy = (y as usize * 8 + dy * 2 + 1) * height / (16 * 8);
                for (total, &value) in sum.iter_mut().zip(&pixels[sy * width + sx]) {
                    *total += u32::from(value);
                }
            }
        }
        image::Rgba(sum.map(|value| (value / 16) as u8))
    });
    image::imageops::blur(&small, 2.5)
}

fn ease(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ArtworkSurface {
    Discover(FeaturedBackground, ArtworkColourIntensity),
    Details(FeaturedBackground, ArtworkColourIntensity),
    Ambient,
}

pub(super) struct ArtworkGlass {
    source: (Option<ImageId>, ArtworkSurface),
    featured_accent: Option<(ImageId, Option<Rgba>)>,
    accent_from: Option<Rgba>,
    continue_light: Option<(ImageId, Rgba, Arc<RenderImage>)>,
    start: Instant,
    duration: f32,
    layers: Option<ArtworkLayers>,
    outgoing: Option<ArtworkLayers>,
}

impl Default for ArtworkGlass {
    fn default() -> Self {
        Self {
            source: (None, ArtworkSurface::Ambient),
            featured_accent: None,
            accent_from: None,
            continue_light: None,
            start: Instant::now(),
            duration: 1.,
            layers: None,
            outgoing: None,
        }
    }
}

impl ArtworkGlass {
    pub(super) fn surface_colours(&self) -> Option<ArtworkColours> {
        self.layers.as_ref()?.colours
    }

    pub fn sample_featured_accent(&mut self, image: Option<&RenderImage>, animate: bool) {
        let previous = self.featured_accent();
        if !animate {
            self.accent_from = None;
        }
        if self.featured_accent.as_ref().map(|(id, _)| *id) == image.map(|image| image.id) {
            return;
        }
        self.featured_accent = image.map(|image| (image.id, artwork_accent(image)));
        self.accent_from = animate.then(|| previous.unwrap_or_else(|| rgb(TEXT)));
    }

    pub fn featured_accent(&self) -> Option<Rgba> {
        let target = self.featured_accent.and_then(|(_, colour)| colour);
        let t = self.transition_progress();
        if let Some(from) = self.accent_from.filter(|_| t < 1.) {
            return Some(from.blend(Rgba {
                a: t,
                ..target.unwrap_or_else(|| rgb(TEXT))
            }));
        }
        target
    }

    fn transition_progress(&self) -> f32 {
        if self.duration > 0. {
            let progress = (self.start.elapsed().as_secs_f32() / self.duration).min(1.);
            if matches!(self.source.1, ArtworkSurface::Discover(..)) {
                gpui::ease_in_out(progress)
            } else {
                ease(progress)
            }
        } else {
            1.
        }
    }

    pub fn clear(&mut self, w: &mut Window, cx: &mut App) {
        for layers in [self.outgoing.take(), self.layers.take()]
            .into_iter()
            .flatten()
        {
            layers.release(w, cx);
        }
        if let Some((_, _, texture)) = self.continue_light.take() {
            cx.drop_image(texture, Some(w));
        }
        *self = Self::default();
    }

    pub fn sample(
        &mut self,
        image: Option<&RenderImage>,
        surface: ArtworkSurface,
        animate: bool,
        transition_start: Option<Instant>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let discover = matches!(surface, ArtworkSurface::Discover(..));
        let source = (image.map(|im| im.id), surface);
        if self.source != source {
            if let Some(old) = self.outgoing.take() {
                old.release(w, cx);
            }
            self.outgoing = self.layers.take();
            self.source = source;
            if let Some(im) = image
                && let Some(bytes) = im.as_bytes(0)
            {
                let size = im.size(0);
                let (width, height) = (size.width.0 as usize, size.height.0 as usize);
                let palette = artwork_palette(bytes, width, height);
                let texture = |pixels| Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
                let background = match surface {
                    ArtworkSurface::Discover(mode, intensity)
                    | ArtworkSurface::Details(mode, intensity) => {
                        featured_background_frame(&palette, mode, intensity).map(texture)
                    }
                    ArtworkSurface::Ambient => None,
                };
                let colours = featured_accent_colour(&palette).map(|accent| ArtworkColours {
                    dominant: palette.tint.into(),
                    secondary: palette.accent.into(),
                    accent,
                });
                self.layers = Some(ArtworkLayers {
                    colours,
                    ambient: texture(ambient_frame(Some(&palette))),
                    glow: texture(hero_glow_frame(&palette)),
                    featured_background: background,
                    wash: discover.then(|| texture(wash_frame(&palette))),
                    diffuse: texture(frosted_frame(bytes, width, height)),
                });
            }
            self.duration = if discover {
                super::artwork::FEATURED_DISSOLVE
            } else {
                0.20
            };
            self.start = transition_start.unwrap_or_else(Instant::now);
        }
        if !animate {
            self.duration = 0.;
        }
        let t = self.transition_progress();
        if t == 1.
            && let Some(old) = self.outgoing.take()
        {
            old.release(w, cx);
        }
        if t < 1. && (self.outgoing.is_some() || self.layers.is_some()) {
            w.request_animation_frame();
        }
    }

    fn visible_layers(&self) -> impl Iterator<Item = (&ArtworkLayers, f32)> {
        let t = self.transition_progress();
        [(self.outgoing.as_ref(), 1. - t), (self.layers.as_ref(), t)]
            .into_iter()
            .filter_map(|(layers, weight)| (weight > 0.).then_some((layers?, weight)))
    }

    pub fn ambient(&self) -> Div {
        static FALLBACK: OnceLock<Arc<RenderImage>> = OnceLock::new();
        let t = self.transition_progress();
        let background = div().absolute().inset_0().overflow_hidden();
        if t >= 1.
            && let Some(layers) = &self.layers
        {
            return background
                .child(padded_image(layers.ambient.clone()))
                .child(ambient_dither());
        }
        let fallback = || {
            FALLBACK
                .get_or_init(|| {
                    Arc::new(RenderImage::new(vec![image::Frame::new(ambient_frame(
                        None,
                    ))]))
                })
                .clone()
        };
        let from = self
            .outgoing
            .as_ref()
            .map_or_else(fallback, |l| l.ambient.clone());
        let background = background.child(padded_image(from));
        background
            .when(
                t < 1. && (self.layers.is_some() || self.outgoing.is_some()),
                |d| {
                    let to = self
                        .layers
                        .as_ref()
                        .map_or_else(fallback, |l| l.ambient.clone());
                    d.child(padded_image(to).opacity(t))
                },
            )
            .child(ambient_dither())
    }

    pub fn hero_light(&self) -> Div {
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .children(self.visible_layers().map(|(layers, weight)| {
                img(layers.glow.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(weight)
            }))
    }

    pub fn hero_finish(&self, mode: FeaturedBackground) -> Div {
        let scrim = artwork_hero_scrim();
        if mode == FeaturedBackground::OledBlack {
            return scrim;
        }
        if matches!(self.source.1, ArtworkSurface::Discover(..)) {
            return scrim.children(self.visible_layers().filter_map(|(layers, weight)| {
                Some(padded_image(layers.featured_background.clone()?).opacity(weight))
            }));
        }
        // Details opens on the title's own art, including while the new palette is loading.
        scrim.children(
            self.layers
                .as_ref()
                .and_then(|layers| layers.featured_background.clone())
                .map(|background| padded_image(background).opacity(self.transition_progress())),
        )
    }

    pub fn wash(&self, start: f32, end: f32) -> Div {
        let span = end - start;
        let pad_x = 1. / WASH_WIDTH as f32;
        let pad_y = 1. / WASH_HEIGHT as f32;
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .children(self.visible_layers().filter_map(|(layers, weight)| {
                Some(
                    img(layers.wash.clone()?)
                        .absolute()
                        // Map the visible slice to the unpadded part of the image.
                        .left(relative(-pad_x))
                        .w(relative(1. + 2. * pad_x))
                        .top(relative(-(start + pad_y) / span))
                        .h(relative((1. + 2. * pad_y) / span))
                        .object_fit(ObjectFit::Fill)
                        .opacity(weight),
                )
            }))
    }

    pub fn diffuse_art(&self, opacity: f32) -> Div {
        div()
            .absolute()
            .inset_0()
            .children(self.visible_layers().map(|(layers, weight)| {
                img(layers.diffuse.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(weight * opacity)
            }))
    }

    pub fn continue_light(
        &mut self,
        image: Option<&RenderImage>,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<(Rgba, Div)> {
        if self.continue_light.as_ref().map(|entry| entry.0) != image.map(|im| im.id) {
            if let Some((_, _, texture)) = self.continue_light.take() {
                cx.drop_image(texture, Some(w));
            }
            if let Some(im) = image {
                let accent: Hsla = artwork_accent(im).unwrap_or_else(|| rgb(0xaaaaaa)).into();
                let colour: Rgba = hsla(accent.h, (accent.s * 1.5).min(0.6), 0.60, 1.).into();
                let texture = RenderImage::new(vec![image::Frame::new(shelf_light_frame(colour))]);
                self.continue_light = Some((im.id, colour, Arc::new(texture)));
            }
        }
        let (_, colour, texture) = self.continue_light.as_ref()?;
        Some((
            *colour,
            div()
                .absolute()
                .inset_0()
                .child(padded_image(texture.clone())),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_dither_preserves_the_mean_and_the_fallback_palette() {
        let tile = dither_frame();
        for y in (0..DITHER_TILE).step_by(4) {
            for x in (0..DITHER_TILE).step_by(4) {
                let mut sum = 0u32;
                for dy in 0..4 {
                    for dx in 0..4 {
                        let [b, g, r, a] = tile[(x + dx, y + dy)].0;
                        assert_eq!([r, b, a], [g, g, DITHER_ALPHA]);
                        sum += u32::from(g);
                    }
                }
                assert_eq!(sum, 32);
            }
        }
        let fallback = ambient_frame(None);
        let [b, g, r, _] = fallback[(112, 15)].0;
        assert!(b > g && g > r);
        let warm = artwork_palette([23, 78, 211, 255].repeat(16 * 16).as_slice(), 16, 16);
        let field = ambient_frame(Some(&warm));
        let [b, _, r, _] = field[(112, 15)].0;
        assert!(r > b);
        for img in [&field, &fallback] {
            assert!(
                img.pixels()
                    .all(|p| p.0[..3].iter().all(|&v| v > 0 && v < 255))
            );
        }
    }

    #[test]
    fn samples_bgra_artwork_and_ignores_letterboxing() {
        let mut warm = vec![[0, 0, 0, 255]; 40 * 24];
        warm[320..640].fill([48, 132, 200, 255]);
        let color: Rgba = artwork_palette(warm.as_flattened(), 40, 24).tint.into();
        assert!(color.r > color.g && color.g > color.b);
        warm[320..640].fill([200, 132, 48, 255]);
        let color: Rgba = artwork_palette(warm.as_flattened(), 40, 24).tint.into();
        assert!(color.b > color.g && color.g > color.r);
        warm[320..640].fill([155, 155, 155, 255]);
        assert_eq!(
            artwork_palette(warm.as_flattened(), 40, 24).tint,
            Hsla::from(rgb(NEUTRAL))
        );
    }

    #[test]
    fn featured_accents_follow_the_palette_and_meet_the_readability_floor() {
        let backing = relative_luminance(rgb(SELECTED));
        for bin in 0..24 {
            let colour = featured_accent_colour(&Palette {
                tint: hsla(bin as f32 / 24., 0.38, 0.19, 1.),
                accent: hsla(0., 0., 0.32, 1.),
                main_x: 0.5,
            })
            .unwrap();
            assert_ne!(colour, rgb(TEXT));
            assert!((relative_luminance(colour) + 0.05) / (backing + 0.05) >= 4.5);
        }
        let grey = artwork_palette(&[155, 155, 155, 255], 1, 1);
        assert!(featured_accent_colour(&grey).is_none());
    }

    #[test]
    fn featured_backgrounds_use_artwork_colours_and_preserve_their_edges() {
        use FeaturedBackground::*;
        let palette = Palette {
            tint: hsla(0.06, 0.48, 0.32, 1.),
            accent: hsla(0.58, 0.48, 0.32, 1.),
            main_x: 0.23,
        };
        let subtle = ArtworkColourIntensity::Subtle;
        assert!(featured_background_frame(&palette, OledBlack, subtle).is_none());
        let neutral = artwork_palette(&[128, 128, 128, 255], 1, 1);
        assert!(featured_background_frame(&neutral, ArtworkHalo, subtle).is_none());
        assert!(featured_background_frame(&neutral, ArtworkWash, subtle).is_none());

        let halo = featured_background_frame(&palette, ArtworkHalo, subtle).unwrap();
        let wash = featured_background_frame(&palette, ArtworkWash, subtle).unwrap();
        for texture in [&halo, &wash] {
            let middle = texture.height() / 2;
            let [left_b, _, left_r, left_a] = texture[(32, middle)].0;
            let [right_b, _, right_r, right_a] = texture[(114, middle)].0;
            assert!(left_r > left_b && right_b > right_r);
            assert!(left_a > 30 && right_a > 60);
            assert_eq!(texture[(72, 0)][3], 0);
            assert_eq!(texture[(72, texture.height() - 1)][3], 0);
        }
        let row = halo.height() / 2;
        assert_eq!(halo[(0, row)][3], 0);
        assert_eq!(halo[(halo.width() - 1, row)][3], 0);
        assert!(wash[(0, row)][3] > 0);
        assert!(wash[(wash.width() - 1, row)][3] > 0);
        for mode in [ArtworkHalo, ArtworkWash] {
            let samples = [
                subtle,
                ArtworkColourIntensity::Vivid,
                ArtworkColourIntensity::Bold,
            ]
            .map(|intensity| featured_background_frame(&palette, mode, intensity).unwrap());
            assert!(samples[0][(114, row)][3] < samples[1][(114, row)][3]);
            assert!(samples[1][(114, row)][3] < samples[2][(114, row)][3]);
            if mode == ArtworkHalo {
                assert!(samples.iter().all(|sample| sample[(0, row)][3] == 0));
            }
        }
    }

    #[test]
    fn wash_separates_artwork_colours_and_finishes_transparent() {
        let mut frame = vec![[171, 131, 42, 255]; 40 * 24];
        for row in frame.chunks_mut(40) {
            row[..12].fill([58, 42, 159, 255]);
        }
        let wash = wash_frame(&artwork_palette(frame.as_flattened(), 40, 24));
        let [lb, _, lr, la] = wash.get_pixel(28, 50).0;
        let [rb, _, rr, ra] = wash.get_pixel(111, 50).0;
        assert!(
            lr > lb && rb > rr,
            "left R/B {lr}/{lb}, right R/B {rr}/{rb}"
        );
        assert!(lr > rr + 20 && rb > lb + 20);
        assert_eq!((la, ra), (255, 255));
        assert!(wash.get_pixel(111, 74)[3] < 150);
        for x in 0..wash.width() {
            assert_eq!(wash[(x, 0)], wash[(x, 1)]);
            assert_eq!(wash[(x, WASH_HEIGHT)], wash[(x, WASH_HEIGHT + 1)]);
            assert_eq!(wash[(x, 1)][3], 0);
            assert_eq!(wash[(x, WASH_HEIGHT)][3], 0);
        }
        for y in 0..wash.height() {
            assert_eq!(wash[(0, y)], wash[(1, y)]);
            assert_eq!(wash[(WASH_WIDTH, y)], wash[(WASH_WIDTH + 1, y)]);
        }
    }

    #[test]
    fn shelf_light_has_a_bright_center_and_fades_continuously_to_clear_edges() {
        let frame = shelf_light_frame(rgb(0xc68d70));
        let (width, height) = frame.dimensions();
        let (cx, cy) = (32, 20);
        let [b, g, r, a] = frame[(cx, cy)].0;
        assert_eq!([r, g, b], [0xc6, 0x8d, 0x70]);
        assert_eq!(a, 255);
        for (x, y, pixel) in frame.enumerate_pixels() {
            assert_eq!(pixel.0[..3], [b, g, r]);
            if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
                assert_eq!(pixel[3], 0);
            }
            if x + 1 < width {
                let next = frame[(x + 1, y)][3];
                assert!(if x < cx {
                    next >= pixel[3]
                } else {
                    next <= pixel[3]
                });
            }
            if y + 1 < height {
                let next = frame[(x, y + 1)][3];
                assert!(if y < cy {
                    next >= pixel[3]
                } else {
                    next <= pixel[3]
                });
            }
        }
    }

    #[test]
    fn hero_light_is_local_to_the_copy_and_subdued_on_grayscale_art() {
        let frame = |pixel: [u8; 4]| {
            let pixels = [pixel; 16 * 16];
            hero_glow_frame(&artwork_palette(pixels.as_flattened(), 16, 16))
        };
        let warm = frame([45, 110, 205, 255]);
        let neutral = frame([120, 120, 120, 255]);
        let [b, _, r, a] = warm[(42, 32)].0;
        assert!(r > b && (60..=74).contains(&a));
        assert!(neutral[(42, 32)][3] < a / 2);
        assert!(warm.rows().all(|row| row.last().unwrap()[3] == 0));
        assert!(
            warm.rows()
                .next()
                .unwrap()
                .chain(warm.rows().last().unwrap())
                .all(|p| p[3] == 0)
        );
    }
}
