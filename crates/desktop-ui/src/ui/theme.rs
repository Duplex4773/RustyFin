//! RustyFin's chrome. Artwork, rating providers and playback warnings carry their own colours.
use gpui::{prelude::*, *};
use gpui_component::Theme;
use std::sync::{Arc, OnceLock};

// Opaque colours are RGB. Edges and the artwork control fill use RGBA.
pub(crate) const UI_FONT: &str = "Manrope";
pub(super) const ICON_FONT: &str = "RustyFin Desktop Icons";
const ICON_FONT_BYTES: &[u8] = include_bytes!("../../assets/fonts/RustyFinDesktopIcons.ttf");

const UI_FACES: [&[u8]; 4] = [
    include_bytes!("../../assets/fonts/Manrope-Regular.ttf"),
    include_bytes!("../../assets/fonts/Manrope-Medium.ttf"),
    include_bytes!("../../assets/fonts/Manrope-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/Manrope-Bold.ttf"),
];

pub(crate) fn register_fonts(cx: &App) -> anyhow::Result<()> {
    use std::borrow::Cow;
    cx.text_system().add_fonts(
        UI_FACES
            .iter()
            .copied()
            .chain([ICON_FONT_BYTES])
            .map(Cow::Borrowed)
            .collect(),
    )
}

pub(super) const BG: u32 = 0x0b0d12;
pub(super) const ARTWORK_HERO_BG: u32 = 0x000000;
pub(super) const AMBIENT_BASE: u32 = 0x07090e;
pub(super) const AMBIENT_MIDNIGHT: u32 = 0x121622;
pub(super) const AMBIENT_INDIGO: u32 = 0x34395d;
pub(super) const SURFACE: u32 = 0x13161f;
pub(super) const PANEL_GLASS: u32 = (SURFACE << 8) | 0xbf;
pub(super) const POPOVER_GLASS: u32 = (SURFACE << 8) | 0xeb;
pub(super) const PRESS_FILL: u32 = 0xffffff17;
pub(super) const CONTENT_GUTTER: f32 = 24.;
pub(super) const ACTIVE: u32 = 0x1d202b;
pub(super) const SELECTED: u32 = 0x303646;
pub(super) const TEXT: u32 = 0xffffff;
pub(super) const BODY: u32 = 0xc4cedc;
pub(super) const META: u32 = 0x94a3b8;
pub(super) const MUTED: u32 = 0x8895aa;
pub(super) const FOCUS: u32 = 0xf2f6ff;
pub(super) const HOVER_FILL: u32 = 0xffffff0a;
pub(super) const GLASS_FILL: u32 = 0xffffff24;
pub(super) const GLASS_EDGE: u32 = 0xffffff38;
pub(super) const REST_EDGE: u32 = 0xffffff1a;
pub(super) const HOVER_EDGE: u32 = 0xffffff40;
pub(super) const ART_CONTROL_BG: u32 = (SURFACE << 8) | 0xdf;

pub(super) const HOME_HERO_FRACTION: f32 = 0.55;
pub(super) const SHELF_GAP: f32 = 14.;
pub(super) const CONTINUE_WIDTH: f32 = 225.;
pub(super) const HOME_POSTER_WIDTH: f32 = 150.;
pub(super) const MICRO_FILL: u32 = 0xffffff14;
pub(super) const GLASS_WHITE_SOFT: u32 = 0xffffff1f;
pub(super) const INK_BACKING: u32 = 0x080a106a;
pub(super) const PLAYER_CLOCK_FILL: u32 = 0x080a1052;
pub(super) const PLAYER_TRANSPORT_FILL: u32 = 0x080a1030;
pub(super) fn tabular_font() -> Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| Font {
        weight: FontWeight::MEDIUM,
        features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
        ..font(UI_FONT)
    })
    .clone()
}
const PLAYER_GLASS_INK: u32 = 0x0c0e13;
pub(super) const PLAYER_GLASS_EDGE: u32 = 0xffffff30;
pub(super) const PLAYER_DOCK_FILL: u32 = (PLAYER_GLASS_INK << 8) | 0x87;
pub(super) const PLAYER_TITLE_FILL: u32 = (PLAYER_GLASS_INK << 8) | 0xab;
pub(super) const PLAYER_MENU_FILL: u32 = (PLAYER_GLASS_INK << 8) | 0xad;
pub(super) const PLAYER_NOTICE_FILL: u32 = (PLAYER_GLASS_INK << 8) | 0xb8;
pub(super) const PLAYER_DRAWER_FILL: u32 = (PLAYER_GLASS_INK << 8) | 0xd4;

// Adjust only the ink behind controls on the native Dolby Vision video plane.
// A fractional optical density lifts medium tints while retaining more ink
// in the denser episode drawer. Transparent and opaque endpoints are fixed.
pub(super) fn player_glass_fill(fill: u32, native_dolby: bool) -> u32 {
    if !native_dolby {
        return fill;
    }
    let alpha = (fill & 0xff) as f32 / 255.;
    let adjusted = 1. - (1. - alpha).powf(2. / 3.);
    (fill & 0xffffff00) | (adjusted * 255.).round() as u32
}

pub(super) fn player_dock_background(native_dolby: bool) -> Background {
    player_glass_gradient(player_glass_fill(PLAYER_DOCK_FILL, native_dolby), 0.74)
}

pub(super) fn player_glass_gradient(fill: u32, top: f32) -> Background {
    let bottom = rgba(fill);
    linear_gradient(
        180.,
        linear_color_stop(
            Rgba {
                a: bottom.a * top,
                ..bottom
            },
            0.,
        ),
        linear_color_stop(bottom, 1.),
    )
}

pub(super) const OSD_RADIUS: f32 = 14.;
pub(super) const OSD_MARGIN_X: f32 = 24.;
pub(super) const OSD_MARGIN_BOTTOM: f32 = 20.;
pub(super) const OSD_TARGET: f32 = 36.;
pub(super) const OSD_ICON: f32 = 20.;
pub(super) const OSD_BUFFER: u32 = 0xffffff48;
pub(super) const SEEK_TRACK: f32 = 5.;
pub(super) const SEEK_TRACK_ACTIVE: f32 = 7.;
pub(super) const SEEK_THUMB: f32 = 12.;
pub(super) const SERIES_MAX_WIDTH: f32 = 1600.;
pub(super) const SERIES_SPLIT_MIN: f32 = 920.;
pub(super) const SIDEBAR_FRACTION: f32 = 0.32;
pub(super) const CARD_TITLE_SIZE: f32 = 14.;
pub(super) const CARD_META_SIZE: f32 = 12.;
pub(super) const CARD_CAPTION_GAP: f32 = 8.;
pub(super) const CARD_TITLE_LINE: f32 = 20.;
pub(super) const CARD_META_LINE: f32 = 20.;
pub(super) const CARD_CAPTION_HEIGHT: f32 = CARD_CAPTION_GAP + CARD_TITLE_LINE + CARD_META_LINE;
pub(super) const CARD_INSET: f32 = 6.;
pub(super) const CARD_PROGRESS_HEIGHT: f32 = 4.;
pub(super) const CARD_PROGRESS_BOTTOM: f32 = 7.;
pub(super) const EPISODE_TITLE_SIZE: f32 = 15.;

pub(super) fn artwork_hero_scrim() -> Div {
    hero_scrim_for_copy(false)
}

pub(super) fn hero_scrim_for_copy(right: bool) -> Div {
    static SCRIMS: [OnceLock<Arc<RenderImage>>; 2] = [OnceLock::new(), OnceLock::new()];
    let texture = SCRIMS[right as usize].get_or_init(|| {
        let mut pixels = hero_scrim_pixels();
        // Only reflect the mask. Artwork and any embedded lettering stay intact.
        if right {
            image::imageops::flip_horizontal_in_place(&mut pixels);
        }
        Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
    });
    div().absolute().inset_0().overflow_hidden().child(
        img(texture.clone())
            .absolute()
            .left(relative(-1. / 256.))
            .top(relative(-1. / 144.))
            .w(relative(258. / 256.))
            .h(relative(146. / 144.))
            .object_fit(ObjectFit::Fill),
    )
}

// Sample the combined gradient into one texture to avoid joins on scaled displays.
fn hero_scrim_pixels() -> image::RgbaImage {
    let smooth = |t: f32| {
        let t = t.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    image::RgbaImage::from_fn(258, 146, |ix, iy| {
        let x = ix.saturating_sub(1).min(255) as f32 / 255.;
        let y = iy.saturating_sub(1).min(143) as f32 / 143.;
        let left = 0.92 * (1. - smooth(x / 0.55));
        let bottom = if y < 0.40 {
            0.
        } else if y < 0.65 {
            0.16 * smooth((y - 0.40) / 0.25)
        } else if y < 0.86 {
            0.16 + 0.48 * smooth((y - 0.65) / 0.21)
        } else {
            0.64 + 0.36 * smooth((y - 0.86) / 0.14)
        };
        // Fade to black at the window edges even when artwork fills the banner.
        let sides = smooth(x.min(1. - x) / 0.035);
        let top = smooth(y / 0.055);
        let alpha = 1. - (1. - left) * (1. - bottom) * sides * top;
        // Ordered sub-level rounding softens bands without lifting OLED black or
        // adding temporal noise. Match the duplicated texels around the edges.
        const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        let threshold = BAYER[(iy.clamp(1, 144) % 4) as usize][(ix.clamp(1, 256) % 4) as usize];
        image::Rgba([
            0,
            0,
            0,
            (alpha * 255. + (threshold as f32 + 0.5) / 16.) as u8,
        ])
    })
}

pub(super) fn poster_scrim() -> Background {
    linear_gradient(
        180.,
        linear_color_stop(rgba(0x00000000), 0.76),
        linear_color_stop(rgba(0x000000e6), 1.),
    )
}

// Apply to the artwork outline, independently of the caption and hit target.
pub(super) fn poster_edge(frame: Div, selected: bool, radius: Pixels) -> Div {
    let frame = frame.rounded(radius);
    if selected {
        frame.border_2().border_color(rgb(FOCUS))
    } else {
        frame
            .border_1()
            .border_color(rgba(REST_EDGE))
            .group_hover("media-card", |s| s.border_color(rgba(HOVER_EDGE)))
    }
}

pub(super) fn primary_action(button: Stateful<Div>) -> Stateful<Div> {
    button
        .bg(rgb(TEXT))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(BG))
        .border_color(rgba(REST_EDGE))
        .shadow(vec![panel_shadow()])
        .relative()
        .hover(|s| s.bg(rgb(0xe9ecf1)))
        .when(super::scrolling::system_animations_enabled(), |d| {
            d.hover(|s| s.top(px(-1.)))
        })
}

pub(super) fn illumination(tint: Rgba, strength: f32) -> BoxShadow {
    BoxShadow {
        inset: false,
        color: Rgba {
            a: 0.24 * strength,
            ..tint
        }
        .into(),
        offset: point(px(0.), px(1.)),
        blur_radius: px(9.),
        spread_radius: px(0.),
    }
}

pub(super) fn panel_shadow() -> BoxShadow {
    BoxShadow {
        inset: false,
        color: rgba(0x00000048).into(),
        offset: point(px(0.), px(6.)),
        blur_radius: px(18.),
        spread_radius: px(0.),
    }
}

pub(super) fn glass_panel(panel: Div) -> Div {
    panel
        .rounded(px(16.))
        .border_1()
        .border_color(rgba(GLASS_WHITE_SOFT))
        .bg(rgba(PANEL_GLASS))
        .shadow(vec![panel_shadow()])
}

pub(crate) fn apply(cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.font_family = UI_FONT.into();
    theme.mono_font_family = UI_FONT.into();
    // Video is composited below GPUI. Only browsing pages paint an opaque canvas.
    theme.background = transparent_black();
    theme.tokens.background = transparent_black().into();
    theme.foreground = rgb(TEXT).into();
    theme.popover = rgba(POPOVER_GLASS).into();
    theme.popover_foreground = rgb(TEXT).into();
    theme.border = rgba(REST_EDGE).into();
    theme.input = rgba(HOVER_EDGE).into();
    theme.ring = rgb(FOCUS).into();
    theme.caret = rgb(TEXT).into();
    // Generic component fills also appear in switches and check marks.
    theme.primary = rgb(BODY).into();
    theme.primary_hover = rgb(TEXT).into();
    theme.primary_active = rgb(META).into();
    theme.primary_foreground = rgb(BG).into();
    theme.muted = rgb(SURFACE).into();
    theme.muted_foreground = rgb(MUTED).into();
    theme.secondary = rgb(SURFACE).into();
    theme.secondary_hover = rgb(ACTIVE).into();
    theme.secondary_active = rgb(SELECTED).into();
    theme.secondary_foreground = rgb(BODY).into();
    // gpui-component uses accent as the menu row selection fill.
    theme.accent = rgb(SELECTED).into();
    theme.accent_foreground = rgb(TEXT).into();
    theme.colors.list = rgb(SURFACE).into();
    theme.list_hover = rgb(ACTIVE).into();
    theme.list_active = rgb(SELECTED).into();
    theme.list_active_border = rgb(FOCUS).into();
    theme.selection = rgba(0x94a3b852).into();
}

#[cfg(test)]
mod tests {
    use super::{
        ICON_FONT, ICON_FONT_BYTES, OSD_ICON, PLAYER_DOCK_FILL, hero_scrim_pixels,
        player_dock_background,
    };
    use gpui::{linear_color_stop, linear_gradient, rgb, rgba};

    #[test]
    fn artwork_hero_scrim_has_black_edges_and_an_uncovered_center() {
        let mask = hero_scrim_pixels();
        let (w, h) = mask.dimensions();
        for (x, y) in [(0, h / 2), (w - 1, h / 2), (w / 2, 0), (w / 2, h - 1)] {
            assert_eq!(mask.get_pixel(x, y).0, [0, 0, 0, 255]);
        }
        assert!((1..255).contains(&mask.get_pixel(w - 6, h / 2).0[3]));
        assert_eq!(mask.get_pixel(w * 2 / 3, h / 4).0, [0, 0, 0, 0]);
    }

    #[test]
    fn native_dolby_lifts_only_the_translucent_backing() {
        for alpha in 0..=255 {
            let fill = 0x0c0e1300 | alpha;
            assert_eq!(super::player_glass_fill(fill, false), fill);
            let native = super::player_glass_fill(fill, true);
            assert_eq!(native >> 8, fill >> 8);
            assert!((native & 0xff) <= alpha);
        }
        assert_eq!(super::player_glass_fill(0, true), 0);
        assert_eq!(super::player_glass_fill(0xffffffff, true), 0xffffffff);
        let dock = super::player_glass_fill(PLAYER_DOCK_FILL, true) & 0xff;
        let drawer = super::player_glass_fill(super::PLAYER_DRAWER_FILL, true) & 0xff;
        assert!(dock < PLAYER_DOCK_FILL & 0xff);
        assert!(drawer > dock);
    }

    #[test]
    fn player_dock_keeps_both_gradient_stops_translucent() {
        let bottom = rgba(PLAYER_DOCK_FILL);
        assert!(bottom.a < 0.60);
        assert_eq!(
            player_dock_background(false),
            linear_gradient(
                180.,
                linear_color_stop(rgb(0x0c0e13).alpha(bottom.a * 0.74), 0.),
                linear_color_stop(bottom, 1.),
            ),
        );
    }

    #[cfg(target_os = "linux")]
    use gpui::{FontFallbacks, FontRun};
    use gpui::{RenderGlyphParams, font, point, px};
    use std::borrow::Cow;

    #[test]
    fn each_manrope_weight_resolves_to_its_bundled_face() {
        use gpui::FontWeight;
        let text = gpui_platform::current_platform(cfg!(target_os = "linux")).text_system();
        text.add_fonts(super::UI_FACES.iter().copied().map(Cow::Borrowed).collect())
            .unwrap();
        for (weight, expected) in [
            (FontWeight::NORMAL, 1871.),
            (FontWeight::MEDIUM, 1898.),
            (FontWeight::SEMIBOLD, 1925.),
            (FontWeight::BOLD, 1951.),
        ] {
            let mut face = font(super::UI_FONT);
            face.weight = weight;
            let id = text.font_id(&face).unwrap();
            let glyph = text.glyph_for_char(id, 'W').unwrap();
            // Distinct design-unit advances in the four shipped Manrope files.
            assert_eq!(
                text.advance(id, glyph).unwrap().width,
                expected,
                "{weight:?}"
            );
        }
    }

    fn desktop_icons() -> impl Iterator<Item = char> {
        include_str!("../../assets/fonts/glyphs.txt")
            .lines()
            .map(|line| {
                let code = line.split_whitespace().next().unwrap();
                char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap()
            })
    }

    #[test]
    fn desktop_icons_center_their_ink_in_the_em_square() {
        let text = gpui_platform::current_platform(cfg!(target_os = "linux")).text_system();
        text.add_fonts(vec![Cow::Borrowed(ICON_FONT_BYTES)])
            .unwrap();
        let font_id = text.font_id(&font(ICON_FONT)).unwrap();
        for glyph in desktop_icons() {
            let glyph_id = text.glyph_for_char(font_id, glyph).unwrap();
            for font_size in [9., 13., 16., 17., OSD_ICON] {
                for scale_factor in [1., 1.25, 1.5, 2.] {
                    let bounds = text
                        .glyph_raster_bounds(&RenderGlyphParams {
                            font_id,
                            glyph_id,
                            font_size: px(font_size),
                            subpixel_variant: point(0, 0),
                            scale_factor,
                            is_emoji: false,
                            subpixel_rendering: false,
                            dilation: 0,
                            hinted: false,
                        })
                        .unwrap();
                    let center = font_size * scale_factor / 2.;
                    let x = bounds.origin.x.0 as f32 + bounds.size.width.0 as f32 / 2.;
                    let y = bounds.origin.y.0 as f32 + bounds.size.height.0 as f32 / 2.;
                    assert!(
                        (x - center).abs() <= 1. && (y + center).abs() <= 1.,
                        "{glyph:?} at {font_size}px × {scale_factor} has ink centered at ({x}, {y}), expected ({center}, {})",
                        -center
                    );
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_icon_face_wins_over_a_font_with_the_same_private_use_code_points() {
        const COLLISION: &str = "RustyFin Test Collision";
        let text = gpui_platform::current_platform(true).text_system();
        text.add_fonts(vec![
            Cow::Borrowed(include_bytes!("../../tests/fixtures/colliding-icons.ttf")),
            Cow::Borrowed(ICON_FONT_BYTES),
        ])
        .unwrap();
        let fallback = text.font_id(&font(COLLISION)).unwrap();
        let icons: String = desktop_icons().collect();
        assert!(
            icons
                .chars()
                .all(|c| text.glyph_for_char(fallback, c).is_some())
        );

        let mut descriptor = font(ICON_FONT);
        descriptor.fallbacks = Some(FontFallbacks::from_fonts(vec![COLLISION.into()]));
        let primary = text
            .font_id(&descriptor)
            .expect("Select the bundled icon face as primary");
        assert_ne!(primary, fallback);
        let layout = text.layout_line(
            &icons,
            px(18.),
            &[FontRun {
                len: icons.len(),
                font_id: primary,
                letter_spacing: Default::default(),
            }],
        );
        let shaped: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|run| {
                assert_eq!(run.font_id, primary);
                run.glyphs.iter().map(|glyph| glyph.id)
            })
            .collect();
        let expected: Vec<_> = icons
            .chars()
            .map(|c| text.glyph_for_char(primary, c).unwrap())
            .collect();
        assert_eq!(shaped, expected);
    }
}
