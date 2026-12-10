use rustyfin_core::artwork_palette::{ArtworkPalette, PixelOrder, readable_accent};

#[derive(uniffi::Record)]
pub struct DetailsPalette {
    pub surface_argb: u32,
    pub accent_argb: u32,
}

#[uniffi::export]
pub fn details_palette(
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    fallback_argb: u32,
) -> Option<DetailsPalette> {
    let palette = ArtworkPalette::sample(&rgba, width as usize, height as usize, PixelOrder::Rgba)?;
    let surface_argb = argb(palette.dominant.rgb());
    // Calculate contrast against the quantized colour that Compose actually draws.
    let accent_argb = argb(readable_accent(
        palette.secondary,
        rgb(surface_argb),
        rgb(fallback_argb),
    ));
    Some(DetailsPalette {
        surface_argb,
        accent_argb,
    })
}

fn rgb(argb: u32) -> [f32; 3] {
    let [_, red, green, blue] = argb.to_be_bytes();
    [red, green, blue].map(|channel| f32::from(channel) / 255.)
}

fn argb(rgb: [f32; 3]) -> u32 {
    let [red, green, blue] = rgb.map(|channel| (channel.clamp(0., 1.) * 255.).round() as u8);
    u32::from_be_bytes([255, red, green, blue])
}

#[test]
fn rendered_metadata_colours_have_readable_contrast() {
    use rustyfin_core::artwork_palette::contrast_ratio;
    for pixel in [[255, 179, 124, 255], [20, 45, 63, 255]] {
        let palette = details_palette(pixel.repeat(256), 16, 16, 0xffccd3df).unwrap();
        assert!(contrast_ratio(rgb(palette.accent_argb), rgb(palette.surface_argb)) >= 4.5);
    }
    assert!(details_palette([255, 255, 255, 255].repeat(256), 16, 16, 0xffccd3df).is_none());
}
