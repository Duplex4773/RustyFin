use gpui::{
    App, AssetSource, Img, RenderImage, SharedString, Styled, SvgRenderer, Window, img, px,
};
use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

// Scalable outlines from the bundled Fluent subset, indexed by its existing code points.
include!(concat!(env!("OUT_DIR"), "/desktop_icon_paths.rs"));

pub struct NavigationIcons;

pub fn wordmark(width: f32, height: f32) -> Img {
    img(move |window: &mut Window, cx: &mut App| {
        // Fit the 4:1 wordmark to its slot, including after a move between displays.
        let pixels = (height.min(width / 4.) * window.scale_factor()).round() as usize;
        Some(Ok(wordmark_image(pixels, &cx.svg_renderer())))
    })
    .w(px(width))
    .h(px(height))
    .flex_none()
}

fn wordmark_image(pixels: usize, renderer: &SvgRenderer) -> Arc<RenderImage> {
    // GPUI supersamples each scale. Only allocate textures for sizes we actually use.
    static SIZES: [OnceLock<Arc<RenderImage>>; 256] = [const { OnceLock::new() }; 256];
    let height = pixels.clamp(1, SIZES.len());
    Arc::clone(SIZES[height - 1].get_or_init(|| {
        renderer
            .render_single_frame(
                include_bytes!("../../../assets/brand/waterline.svg"),
                height as f32 / 360.,
            )
            .expect("valid embedded Waterline wordmark")
    }))
}

// GPUI tints each monochrome silhouette with its row's current text color.
macro_rules! glyph {
    ($drawing:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"#,
            $drawing,
            "</svg>"
        )
    };
}

const ICONS: &[(&str, &str)] = &[
    (
        "pad/cross",
        glyph!(
            r#"<path d="M6 6l12 12M18 6 6 18" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "pad/circle",
        glyph!(
            r#"<path d="M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "pad/square",
        glyph!(
            r#"<path d="M5 5h14v14H5z" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "pad/triangle",
        glyph!(
            r#"<path d="M12 4l9 15H3z" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "pad/view",
        glyph!(
            r#"<path d="M8 8H3V3h13v5m-8 0h13v13H8z" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "pad/menu",
        glyph!(
            r#"<path d="M3 6h18M3 12h18M3 18h18" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "pad/create",
        glyph!(
            r#"<path d="M12 3v5M4 6l4 4m12-4-4 4" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "pad/dpad",
        glyph!(
            r#"<path d="M9 3h6v6h6v6h-6v6H9v-6H3V9h6z" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "playback/direct",
        glyph!(
            r#"<path d="M3 12h13m-5-5 5 5-5 5m10-13v16" fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "playback/transcode",
        glyph!(
            r#"<path d="M3 6h3c4 0 6 12 11 12h4m-3-3 3 3-3 3M3 18h3c2 0 3-2 4-4m4-5c1-2 2-3 4-3h3m-3-3 3 3-3 3" fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "playback/local",
        glyph!(
            r#"<path d="m3 13 3-8h12l3 8v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1zm0 0h18m-5 3h2" fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "connection/link",
        glyph!(
            r#"<path d="M10 8H7a4 4 0 0 0 0 8h3m4-8h3a4 4 0 0 1 0 8h-3m-6-4h8" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/>"#
        ),
    ),
    (
        "connection/key",
        glyph!(
            r#"<path d="M14.5 13a5.5 5.5 0 1 0-4.4-4.4L3 15.7V21h5v-3h3v-2.5z" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "connection/arrow-right",
        glyph!(
            r#"<path d="M4 12h15m-6-6 6 6-6 6" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "icons/chevron-right.svg",
        glyph!(
            r#"<path d="m8.5 5 7 7-7 7" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "window/minimize",
        glyph!(
            r#"<path d="M5 12h14" fill="none" stroke="black" stroke-width="2.15" stroke-linecap="round"/>"#
        ),
    ),
    (
        "window/maximize",
        glyph!(
            r#"<rect x="3" y="3" width="18" height="18" rx="2" fill="none" stroke="black" stroke-width="2.15"/>"#
        ),
    ),
    (
        "window/restore",
        glyph!(
            r#"<g fill="none" stroke="black" stroke-width="2.15" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="8" width="14" height="14" rx="2"/><path d="M4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2"/></g>"#
        ),
    ),
    (
        "window/close",
        glyph!(
            r#"<path d="m6 6 12 12M18 6 6 18" fill="none" stroke="black" stroke-width="2.15" stroke-linecap="round"/>"#
        ),
    ),
    (
        "icons/check.svg",
        glyph!(
            r#"<path d="m4 12 5 5L20 6" fill="none" stroke="black" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "icons/tomato.svg",
        glyph!(
            r#"<path d="M9.7 8.4C5.4 6.9 2 9.4 2 13.9 2 19 6.2 22 12 22s10-3 10-8.1c0-4.5-3.4-7-7.7-5.5l1.7 2.7-4-1.6-4 1.6 1.7-2.7z"/><path d="M11 5.5V2h2v3.5l5.4.2-3.7 1.8 1.4 2.3L12 8.1 7.9 9.8l1.4-2.3-3.7-1.8z"/>"#
        ),
    ),
    (
        "nav/appearance",
        glyph!(
            r#"<path d="M12 2a10 10 0 1 0 0 20c2 0 2.6-1.7 1.5-3.2C12 16.7 13 15 15.4 15H18c2.5 0 4-1.6 4-4C22 6 17 2 12 2Z" fill="none" stroke="black" stroke-width="1.8"/><circle cx="6.9" cy="12.4" r="1.35"/><circle cx="9" cy="7.9" r="1.35"/><circle cx="14" cy="7" r="1.35"/><circle cx="17.6" cy="10.6" r="1.35"/>"#
        ),
    ),
    (
        "nav/updates",
        glyph!(
            r#"<path d="M3 10a9.2 9.2 0 0 1 15.5-4.5L21 8m0-5v5h-5m5 6a9.2 9.2 0 0 1-15.5 4.5L3 16m0 5v-5h5" fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "nav/services",
        glyph!(
            r#"<path d="m9 15 6-6m-4-2 3-3a4.24 4.24 0 0 1 6 6l-3 3m-4 4-3 3a4.24 4.24 0 0 1-6-6l3-3" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "nav/home",
        glyph!(
            r#"<path d="m2 11 10-8 10 8M4.5 9v12h5v-6h5v6h5V9" fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
    ),
    (
        "nav/heart",
        glyph!(
            r#"<path d="M12 21 3.2 12.5C-2.3 6.9 5.6-.7 11 5l1 1.1L13 5c5.4-5.7 13.3 1.9 7.8 7.5z"/>"#
        ),
    ),
    (
        "nav/libraries",
        glyph!(
            r#"<path d="M2 6h2.3v14H19v2.2H4a2 2 0 0 1-2-2z"/><path fill-rule="evenodd" d="M8 2h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm4 4.6v6.8l5-3.4z"/>"#
        ),
    ),
    (
        "nav/movies",
        glyph!(
            r#"<path transform="translate(0 .5)" d="M2 7.2V5a2 2 0 0 1 2-2h1.5l2 3H10L8 3h3.3l2 3h2.5l-2-3h3.3l2 3h2.4L20 3a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z"/>"#
        ),
    ),
    (
        "nav/shows",
        glyph!(
            r#"<path d="M3 3h18a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-5.5l.8 2H7.7l.8-2H3a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/>"#
        ),
    ),
    (
        "nav/folder",
        glyph!(
            r#"<path d="M2 5a2 2 0 0 1 2-2h5.8l2.4 2.5H20a2 2 0 0 1 2 2V19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z"/>"#
        ),
    ),
    (
        "nav/music",
        glyph!(
            r#"<path transform="translate(-1.15 -.65)" d="M10 5.3 21 3v13.2a3.7 3.7 0 1 1-2.8-3.5V7.3l-5.5 1.1v10A3.7 3.7 0 1 1 10 15z"/>"#
        ),
    ),
    (
        "nav/search",
        glyph!(
            r#"<g fill="none" stroke="black" stroke-width="2.8"><circle cx="10" cy="10" r="6.4"/><path stroke-linecap="round" d="m15 15 6 6"/></g>"#
        ),
    ),
    (
        "nav/downloads",
        glyph!(
            r#"<path transform="translate(0 .5)" fill="none" stroke="black" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round" d="M12 3v11m-4.2-4 4.2 4.2 4.2-4.2M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4"/>"#
        ),
    ),
    (
        "nav/profiles",
        glyph!(
            r#"<g fill="none" stroke="black" stroke-width="2.4" stroke-linecap="round"><circle cx="12" cy="7.5" r="4"/><path d="M3.6 21c.4-4.2 3.5-7 8.4-7s8 2.8 8.4 7"/></g>"#
        ),
    ),
    (
        "nav/settings",
        glyph!(
            r#"<path fill-rule="evenodd" d="m9.5 1.5-.7 2.7-1.5.8-2.7-.7-2.4 4.1 2 2-.1 2.2-1.9 2 2.4 4.2 2.7-.7 1.6 1 .6 2.8h5l.7-2.8 1.6-1 2.7.7 2.4-4.2-2-2v-2.2l2-2-2.4-4.1-2.7.7-1.6-.8-.7-2.7zM12 8.3a3.7 3.7 0 1 1 0 7.4 3.7 3.7 0 1 1 0-7.4z"/>"#
        ),
    ),
    (
        "nav/explore",
        glyph!(
            r#"<path fill-rule="evenodd" d="M12 2a10 10 0 1 1 0 20 10 10 0 1 1 0-20zm5.6 4.4-7.9 3.3-3.3 7.9 7.9-3.3z"/><circle cx="12" cy="12" r="1.3"/>"#
        ),
    ),
    (
        "nav/live",
        glyph!(
            r#"<path transform="translate(0 1.25)" fill-rule="evenodd" d="m7 1 5 4.2L17 1l1.4 1.6L15 5.5h5a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-11a2 2 0 0 1 2-2h5L5.6 2.6zm3 8.1v7.8l6-3.9z"/>"#
        ),
    ),
];

impl AssetSource for NavigationIcons {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, svg)| Cow::Borrowed(svg.as_bytes())))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| (*name).into())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waterline_preserves_both_colours_the_gap_and_smooth_type_at_display_scales() {
        let renderer = SvgRenderer::new(Arc::new(NavigationIcons));
        for height in [20, 24, 30, 39, 48, 49, 80] {
            let image = wordmark_image(height, &renderer);
            let size = image.size(0);
            let width = size.width.0 as usize;
            assert_eq!(size.height.0 as usize, height * 2);
            assert_eq!(width, height * 8);
            let bytes = image.as_bytes(0).unwrap();
            assert_eq!(bytes[3], 0);
            let mut ivory = false;
            let mut edge = false;
            let rows = bytes.as_chunks::<4>().0.chunks_exact(width);
            // Follow a vertical slice from the fin to the wave in GPUI's BGRA texture.
            let mut column = rows.clone().map(|row| row[width / 8]);
            assert!(
                column.any(|p| p == [0x3d, 0x70, 0xff, 255]),
                "fin at {height}px"
            );
            assert!(column.any(|p| p[3] < 32), "gap at {height}px");
            assert!(
                column.any(|p| p == [0xb5, 0xc9, 0x3a, 255]),
                "wave at {height}px"
            );
            for p in rows.flat_map(|row| &row[width / 3..]) {
                ivory |= *p == [0xe4, 0xf4, 0xff, 255];
                edge |= (1..255).contains(&p[3]);
            }
            assert!(ivory && edge, "wordmark at {height}px");
        }
    }

    #[test]
    fn fluent_masks_keep_transparent_margins_and_smooth_edges_at_display_scales() {
        let renderer = SvgRenderer::new(Arc::new(NavigationIcons));
        for line in include_str!("../assets/fonts/glyphs.txt").lines() {
            let hex = line.split_whitespace().next().unwrap();
            let code = char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap();
            let svg = desktop_icon_outline(&code.to_string()).unwrap();
            let parsed = renderer.parse_svg(svg.as_bytes()).unwrap();
            for scale in [1., 1.25, 1.5, 2.] {
                let image = renderer
                    .render_parsed(&parsed, 13. * scale / 1024.)
                    .unwrap();
                let width = image.size(0).width.0 as usize;
                let mut min = (width, width);
                let mut max = (0, 0);
                let mut has_edge = false;
                for (i, p) in image
                    .as_bytes(0)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                {
                    has_edge |= (1..255).contains(&p[3]);
                    if p[3] >= 128 {
                        min = (min.0.min(i % width), min.1.min(i / width));
                        max = (max.0.max(i % width + 1), max.1.max(i / width + 1));
                    }
                }
                assert!(
                    has_edge && min.0 < max.0 && min.1 < max.1,
                    "{hex} at {scale}"
                );
                assert!((min.0 + max.0).abs_diff(width) <= 2, "{hex} horizontal");
                assert!((min.1 + max.1).abs_diff(width) <= 2, "{hex} vertical");
            }
        }
    }

    #[test]
    fn button_artwork_is_centered_in_its_svg_viewbox() {
        let renderer = SvgRenderer::new(Arc::new(NavigationIcons));
        for (name, svg) in ICONS.iter().filter(|(name, _)| {
            name.starts_with("nav/")
                || name.starts_with("window/")
                || name.starts_with("playback/")
                || *name == "icons/chevron-right.svg"
        }) {
            // Oversample the paths so subpixel coverage at the normal icon size
            // does not hide an offset in the underlying artwork.
            let image = renderer.render_single_frame(svg.as_bytes(), 5.).unwrap();
            let width = image.size(0).width.0 as usize;
            let height = image.size(0).height.0 as usize;
            let mut left = width;
            let mut top = height;
            let mut right = 0;
            let mut bottom = 0;
            for (index, pixel) in image
                .as_bytes(0)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
            {
                if pixel[3] >= 128 {
                    let (x, y) = (index % width, index / width);
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x + 1);
                    bottom = bottom.max(y + 1);
                }
            }
            assert!(
                left < right && top < bottom,
                "{name} has no visible artwork"
            );
            assert!(
                (left + right).abs_diff(width) <= width / 30
                    && (top + bottom).abs_diff(height) <= height / 30,
                "{name} has off-center ink at ({left}, {top})–({right}, {bottom}) in {width} × {height}"
            );
        }
    }
}
