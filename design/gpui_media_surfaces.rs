//! Reference components for the RustyFin GPUI polish plan, targeting GPUI 0.2.2.
//! The calling view owns actions, accessibility nodes, focus and playback state.
use gpui::{prelude::*, *};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::Duration,
};

pub struct RustyFinTheme;

impl RustyFinTheme {
    // Opaque colours are RRGGBB. Translucent materials are RRGGBBAA.
    pub const BASE: u32 = 0x0b0d12;
    pub const AMBIENT_LOW: u32 = 0x07090e;
    pub const AMBIENT_HIGH: u32 = 0x121622;
    pub const AMBIENT_INDIGO: u32 = 0x34395d;
    pub const SURFACE: u32 = 0x13161f;
    pub const RAISED: u32 = 0x1d202b;
    pub const SELECTED: u32 = 0x303646;
    pub const PANEL: u32 = 0x13161fbf;
    pub const MENU: u32 = 0x13161feb;
    pub const BADGE: u32 = 0x0b0e10d6;
    pub const DOCK: u32 = 0x0f10166b;
    pub const INK_BACKING: u32 = 0x080a106a;
    pub const EDGE: u32 = 0xffffff1a;
    pub const HOT_EDGE: u32 = 0xffffff40;
    pub const SPECULAR: u32 = 0xffffff30;
    pub const HOVER: u32 = 0xffffff0a;
    pub const PRESS: u32 = 0xffffff17;
    pub const SHADOW: u32 = 0x00000048;
    pub const PRIMARY: u32 = 0xffffff;
    pub const BODY: u32 = 0xc4cedc;
    pub const META: u32 = 0x94a3b8;
    pub const MUTED: u32 = 0x8895aa;
    pub const BADGE_INK: u32 = 0xf4f7fb;
    pub const FOCUS: u32 = 0xf2f6ff;
    pub const FOCUS_INNER: u32 = 0x090a0fda;
    pub const HDR: u32 = 0xe9c686;
    pub const DV: u32 = 0xcfb5ff;
    pub const SPATIAL: u32 = 0x85d5cd;
    pub const BRAND_RUST: u32 = 0xd3653a;
    pub const BRAND_WATER: u32 = 0x59aa9d;
    pub const TRACK: u32 = 0xffffff28;
    pub const BUFFER: u32 = 0xffffff40;
    pub const HALO: u32 = 0xffffff2b;

    pub const ART_RADIUS: f32 = 8.;
    pub const DOCK_RADIUS: f32 = 14.;
    pub const DOCK_INSET: f32 = 24.;
    pub const DOCK_BOTTOM: f32 = 20.;
    pub const THUMB: f32 = 12.;
    pub const SEEK_HIT: f32 = 32.;
}

use RustyFinTheme as T;

fn tabular_font() -> Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| Font {
        features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
        ..font("Segoe UI")
    })
    .clone()
}

/// One connected strip; a long sequence wraps between values in the available width.
pub fn tech_strip(tags: impl IntoIterator<Item = (SharedString, Option<u32>)>) -> Option<Div> {
    let mut tags = tags.into_iter().peekable();
    tags.peek()?;
    Some(
        div()
            .min_w_0()
            .max_w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(5.))
            .gap_y(px(1.))
            .px(px(5.))
            .py(px(2.))
            .rounded(px(5.))
            .bg(rgba(T::BADGE))
            .border_1()
            .border_color(rgba(T::EDGE))
            .font(tabular_font())
            .text_size(rems(0.71875))
            .line_height(rems(0.875))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(T::BADGE_INK))
            .children(tags.map(|(label, accent)| {
                div()
                    .max_w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .when_some(accent, |tag, colour| {
                        tag.child(
                            div()
                                .flex_none()
                                .size(px(3.))
                                .rounded_full()
                                .bg(rgb(colour)),
                        )
                    })
                    .child(div().min_w_0().child(label))
            })),
    )
}

/// Retain per visible item identity. A reversal starts at the last displayed value.
#[derive(Default)]
pub struct PosterMotion {
    hot: bool,
    from: f32,
    displayed: Rc<Cell<f32>>,
    revision: usize,
}

impl PosterMotion {
    fn face(
        &mut self,
        hot: bool,
        animate: bool,
        draw: impl Fn(Div, f32) -> Div + 'static,
    ) -> AnyElement {
        if self.hot != hot {
            self.hot = hot;
            self.from = self.displayed.get();
            self.revision = self.revision.wrapping_add(1);
        }
        let to = if hot { 1. } else { 0. };
        if !animate || self.displayed.get() == to {
            self.displayed.set(to);
            return draw(div(), to).into_any_element();
        }
        let from = self.from;
        let displayed = self.displayed.clone();
        let time = Duration::from_millis(if hot { 140 } else { 110 });
        div()
            .with_animation(
                ("poster-lift", self.revision),
                Animation::new(time).with_easing(ease_out_quint()),
                move |face, t| {
                    let value = if t >= 1. { to } else { from + (to - from) * t };
                    displayed.set(value);
                    draw(face, value)
                },
            )
            .into_any_element()
    }
}

pub struct PosterState<'a> {
    pub focus: &'a FocusHandle,
    pub pointer_inside: bool,
    pub keyboard_selected: bool,
    pub animate: bool,
}

/// Supply the existing button with its hover listener, action bindings and stable ID.
/// The overlay builder paints persistent format tags and the real quick-action buttons.
pub fn poster(
    button: Stateful<Div>,
    state: PosterState<'_>,
    motion: &mut PosterMotion,
    footprint: Size<Pixels>,
    art: Arc<RenderImage>,
    overlays: impl Fn(f32) -> Div + 'static,
) -> Stateful<Div> {
    let focused = state.keyboard_selected;
    let animate = state.animate;
    let face = motion.face(state.pointer_inside || focused, animate, move |face, t| {
        let travel = if animate { t } else { 0. };
        let extra = 0.03 * travel;
        let radius = px(T::ART_RADIUS);
        let edge = Rgba {
            a: rgba(T::EDGE).a + (rgba(T::HOT_EDGE).a - rgba(T::EDGE).a) * t,
            ..rgb(0xffffff)
        };
        let outline = div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .border_1()
            .border_color(edge)
            .when(focused, |d| {
                d.border_2().border_color(rgb(T::FOCUS)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(radius - px(2.))
                        .border_1()
                        .border_color(rgba(T::FOCUS_INNER)),
                )
            });
        face.absolute()
            .left(footprint.width * (-extra / 2.))
            .top(footprint.height * (-extra / 2.) - px(2. * travel))
            .w(footprint.width * (1. + extra))
            .h(footprint.height * (1. + extra))
            .rounded(radius)
            .bg(rgb(T::SURFACE))
            .when(t > 0., |d| {
                d.shadow(vec![BoxShadow {
                    color: Rgba {
                        a: rgba(T::SHADOW).a * t,
                        ..rgb(0)
                    }
                    .into(),
                    offset: point(px(0.), px(4. * t)),
                    blur_radius: px(12. * t),
                    spread_radius: px(0.),
                }])
            })
            .child(
                img(art.clone())
                    .size_full()
                    .rounded(radius)
                    .object_fit(ObjectFit::Cover),
            )
            .child(overlays(t).absolute().inset_0())
            .child(outline)
    });
    button
        .track_focus(state.focus)
        .relative()
        .flex_none()
        .w(footprint.width)
        .h(footprint.height)
        .rounded(px(T::ART_RADIUS))
        .hover(|s| s.cursor_pointer().bg(rgba(T::HOVER)))
        .child(face)
}

#[derive(Clone)]
pub struct Chapter {
    pub start: f64,
    pub title: SharedString,
}

pub struct Timeline {
    pub duration: f64,
    pub position: f64,
    pub buffered: Rc<[(f64, f64)]>,
    /// Sorted by start time when the title is loaded.
    pub chapters: Rc<[Chapter]>,
    /// Mouse, drag or remote preview in seconds; independent of actual playback.
    pub preview: Option<f64>,
}

impl Timeline {
    fn fraction(&self, seconds: f64) -> Option<f32> {
        (self.duration.is_finite() && self.duration > 0. && seconds.is_finite())
            .then(|| (seconds / self.duration).clamp(0., 1.) as f32)
    }

    fn chapter_at(&self, seconds: f64) -> Option<&Chapter> {
        let end = self
            .chapters
            .partition_point(|chapter| chapter.start <= seconds);
        self.chapters.get(end.checked_sub(1)?)
    }
}

/// Actual track endpoints in window coordinates, shared by paint and pointer handlers.
#[derive(Clone, Default)]
pub struct SeekRail(Rc<Cell<Option<Bounds<Pixels>>>>);

impl SeekRail {
    pub fn fraction_at(&self, pointer_x: Pixels) -> Option<f32> {
        let rail = self.0.get()?;
        (rail.size.width > px(0.))
            .then(|| ((pointer_x - rail.left()) / rail.size.width).clamp(0., 1.))
    }
}

pub fn scrubber(
    track: Stateful<Div>,
    rail: SeekRail,
    data: Rc<Timeline>,
    engaged: bool,
) -> Stateful<Div> {
    let model = data.clone();
    let ink = canvas(
        move |hit, window, cx| {
            let inset = px(T::THUMB / 2.).min(hit.size.width / 2.);
            let track = Bounds::new(
                hit.origin + point(inset, px(0.)),
                size(hit.size.width - inset * 2., hit.size.height),
            );
            rail.0.set(Some(track));
            (track, preview_bubble(&model, track, window, cx))
        },
        move |_, (b, bubble), window, cx| {
            let width = b.size.width;
            if width <= px(0.) {
                return;
            }
            let mid = b.top() + b.size.height / 2.;
            let h = px(if engaged { 6. } else { 4. });
            let mut mark = |x, width: Pixels, height: Pixels, colour: Rgba, radius: Pixels| {
                if width > px(0.) {
                    let rect = Bounds::new(point(x, mid - height / 2.), size(width, height));
                    window.paint_quad(fill(rect, colour).corner_radii(radius));
                }
            };
            mark(
                b.left() - px(1.),
                width + px(2.),
                h + px(2.),
                rgba(T::INK_BACKING),
                h,
            );
            mark(b.left(), width, h, rgba(T::TRACK), h / 2.);
            let Some(played) = data.fraction(data.position) else {
                return;
            };
            for &(start, end) in data.buffered.iter() {
                if let (Some(a), Some(z)) = (data.fraction(start), data.fraction(end)) {
                    mark(
                        b.left() + width * a,
                        width * (z - a),
                        h,
                        rgba(T::BUFFER),
                        h / 2.,
                    );
                }
            }
            mark(b.left(), width * played, h, rgb(T::PRIMARY), h / 2.);
            for ch in data
                .chapters
                .iter()
                .filter(|ch| ch.start > 0. && ch.start < data.duration)
            {
                if let Some(f) = data.fraction(ch.start) {
                    let x = b.left() + width * f;
                    mark(x - px(2.), px(4.), px(10.), rgba(T::FOCUS_INNER), px(2.));
                    mark(x - px(1.), px(2.), px(8.), rgb(T::PRIMARY), px(1.));
                }
            }
            let x = b.left() + width * played;
            if engaged {
                mark(x - px(9.), px(18.), px(18.), rgba(T::HALO), px(9.));
            }
            mark(x - px(6.), px(12.), px(12.), rgba(T::FOCUS_INNER), px(6.));
            mark(x - px(5.), px(10.), px(10.), rgb(T::PRIMARY), px(5.));
            if let Some(f) = data.preview.and_then(|s| data.fraction(s)) {
                mark(
                    b.left() + width * f - px(1.),
                    px(2.),
                    px(14.),
                    rgb(T::PRIMARY),
                    px(1.),
                );
            }
            if let Some(mut bubble) = bubble {
                bubble.paint(window, cx);
            }
        },
    )
    .size_full();
    track.relative().w_full().h(px(T::SEEK_HIT)).child(ink)
}

fn preview_bubble(
    data: &Timeline,
    rail: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let candidate = data.preview?;
    let f = data.fraction(candidate)?;
    if rail.size.width <= px(0.) {
        return None;
    }
    let seconds = candidate.clamp(0., data.duration);
    let time = clock(seconds);
    let label = match data.chapter_at(seconds) {
        Some(ch) if !ch.title.is_empty() => format!("{time}  ·  {}", ch.title),
        _ => time,
    };
    let mut bubble = div()
        .max_w(rail.size.width.min(px(196.)))
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .bg(rgba(T::MENU))
        .font(tabular_font())
        .text_size(rems(0.8125))
        .text_color(rgb(T::PRIMARY))
        .child(label)
        .into_any_element();
    let measured = bubble.layout_as_root(
        size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
        window,
        cx,
    );
    let x = (rail.left() + rail.size.width * f - measured.width / 2.).clamp(
        rail.left(),
        (rail.right() - measured.width).max(rail.left()),
    );
    bubble.prepaint_at(point(x, rail.top() - measured.height - px(3.)), window, cx);
    Some(bubble)
}

fn clock(seconds: f64) -> String {
    let total = seconds.max(0.) as u64;
    if total >= 3600 {
        format!("{}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

pub fn glass_dock(
    clocks: (AnyElement, AnyElement),
    track: Stateful<Div>,
    transport: Div,
    tools: Div,
) -> Div {
    let clock_chip = |content| {
        div()
            .font(tabular_font())
            .font_weight(FontWeight::MEDIUM)
            .text_size(rems(0.875))
            .text_color(rgb(T::PRIMARY))
            .rounded(px(5.))
            .bg(rgba(T::INK_BACKING))
            .px(px(5.))
            .child(content)
    };
    let pod = |content| {
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .rounded_full()
            .bg(rgba(T::INK_BACKING))
            .px(px(4.))
            .child(content)
    };
    div()
        .absolute()
        .left(px(T::DOCK_INSET))
        .right(px(T::DOCK_INSET))
        .bottom(px(T::DOCK_BOTTOM))
        .flex()
        .flex_col()
        .px(px(T::DOCK_INSET))
        .py(px(8.))
        .rounded(px(T::DOCK_RADIUS))
        .bg(rgba(T::DOCK))
        .border_1()
        .border_color(rgba(T::EDGE))
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(T::DOCK_RADIUS))
                .right(px(T::DOCK_RADIUS))
                .h(px(1.))
                .bg(rgba(T::SPECULAR)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(clock_chip(clocks.0))
                .child(clock_chip(clocks.1)),
        )
        .child(track)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(pod(transport))
                .child(pod(tools)),
        )
}
