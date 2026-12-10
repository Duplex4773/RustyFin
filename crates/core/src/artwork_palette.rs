//! Colour analysis for decoded artwork, shared by desktop and phone clients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelOrder {
    Rgba,
    Bgra,
}

/// Hue, saturation and lightness in the range zero to one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsl {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

impl Hsl {
    fn from_rgb([r, g, b]: [f32; 3]) -> Self {
        let max = r.max(g.max(b));
        let min = r.min(g.min(b));
        let delta = max - min;
        let l = (max + min) / 2.;
        let s = if l == 0. || l == 1. {
            0.
        } else if l < 0.5 {
            delta / (2. * l)
        } else {
            delta / (2. - 2. * l)
        };
        let h = if delta == 0. {
            0.
        } else if max == r {
            ((g - b) / delta).rem_euclid(6.) / 6.
        } else if max == g {
            ((b - r) / delta + 2.) / 6.
        } else {
            ((r - g) / delta + 4.) / 6.
        };
        Self { h, s, l }
    }

    pub fn rgb(self) -> [f32; 3] {
        let Self { h, s, l } = self;
        let c = (1. - (2. * l - 1.).abs()) * s;
        let x = c * (1. - ((h * 6.) % 2. - 1.).abs());
        let m = l - c / 2.;
        let cm = c + m;
        let xm = x + m;
        match (h * 6.).floor() as i32 {
            0 | 6 => [cm, xm, m],
            1 => [xm, cm, m],
            2 => [m, cm, xm],
            3 => [m, xm, cm],
            4 => [xm, m, cm],
            _ => [cm, m, xm],
        }
        .map(|channel| channel.clamp(0., 1.))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArtworkPalette {
    pub dominant: Hsl,
    pub secondary: Hsl,
    pub centre_x: f32,
}

impl ArtworkPalette {
    /// Sample a tightly packed four-channel frame. Transparent pixels,
    /// shadows, white lettering and neutral artwork contribute no hue.
    pub fn sample(pixels: &[u8], width: usize, height: usize, order: PixelOrder) -> Option<Self> {
        let len = width.checked_mul(height)?.checked_mul(4)?;
        if len == 0 || pixels.len() != len {
            return None;
        }
        let (pixels, _) = pixels.as_chunks::<4>();
        let mut hues = [0_f32; 24];
        let mut positions = [0_f32; 24];
        for y in (0..height).step_by(height.div_ceil(24)) {
            for x in (0..width).step_by(width.div_ceil(40)) {
                let [first, g, last, a] = pixels[y * width + x];
                if a < 128 {
                    continue;
                }
                let rgb = match order {
                    PixelOrder::Rgba => [first, g, last],
                    PixelOrder::Bgra => [last, g, first],
                }
                .map(|v| f32::from(v) / 255.);
                let colour = Hsl::from_rgb(rgb);
                if colour.s < 0.13 || !(0.10..0.90).contains(&colour.l) {
                    continue;
                }
                let bin = (colour.h * 24.).round() as usize % 24;
                let vote = colour.s * (1. - (2. * colour.l - 1.).abs());
                hues[bin] += vote;
                positions[bin] += vote * (x as f32 + 0.5) / width as f32;
            }
        }
        let (bin, &weight) = hues.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        if weight < 1. {
            return None;
        }
        let dominant = Hsl {
            h: bin as f32 / 24.,
            s: 0.36,
            l: 0.185,
        };
        let accent = (0..24)
            .filter(|&i| (3..=21).contains(&bin.abs_diff(i)) && hues[i] > weight * 0.05)
            .max_by(|&a, &b| hues[a].total_cmp(&hues[b]));
        let main_x = positions[bin] / weight;
        let main_on_left = accent.is_some_and(|i| main_x < positions[i] / hues[i]);
        Some(Self {
            dominant,
            secondary: Hsl {
                h: accent.unwrap_or(bin) as f32 / 24.,
                s: if accent.is_some() { 0.42 } else { 0.25 },
                l: 0.32,
            },
            centre_x: if main_on_left { 0.23 } else { 0.77 } + (main_x - 0.5) * 0.18,
        })
    }
}

fn relative_luminance([red, green, blue]: [f32; 3]) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

/// WCAG contrast ratio for two sRGB colours with normalised channel values.
pub fn contrast_ratio(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (relative_luminance(a), relative_luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn readable_accent(tint: Hsl, background: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let accent = Hsl {
        s: tint.s.min(0.38),
        l: 0.84,
        ..tint
    }
    .rgb();
    if contrast_ratio(accent, background) >= 4.5 {
        accent
    } else if contrast_ratio(fallback, background) >= 4.5 {
        fallback
    } else if contrast_ratio([0.; 3], background) >= contrast_ratio([1.; 3], background) {
        [0.; 3]
    } else {
        [1.; 3]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_is_consistent_across_orders_and_checks_dimensions() {
        let rgba = [200, 132, 48, 255].repeat(16);
        let bgra = [48, 132, 200, 255].repeat(16);
        let palette = ArtworkPalette::sample(&rgba, 4, 4, PixelOrder::Rgba).unwrap();
        assert_eq!(
            ArtworkPalette::sample(&bgra, 4, 4, PixelOrder::Bgra),
            Some(palette)
        );
        assert!(ArtworkPalette::sample(&rgba, 8, 4, PixelOrder::Rgba).is_none());
        assert!(ArtworkPalette::sample(&rgba, usize::MAX, 4, PixelOrder::Rgba).is_none());
        assert!(ArtworkPalette::sample(&[127; 64], 4, 4, PixelOrder::Rgba).is_none());
    }

    #[test]
    fn accent_remains_readable_on_light_and_dark_surfaces() {
        let tint = Hsl {
            h: 0.12,
            s: 0.36,
            l: 0.185,
        };
        for background in [[0.16, 0.21, 0.27], [0.35; 3], [0.9; 3]] {
            let accent = readable_accent(tint, background, [1.; 3]);
            assert!(contrast_ratio(accent, background) >= 4.5);
        }
    }
}
