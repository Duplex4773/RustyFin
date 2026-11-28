use super::{accessibility, screens::icon, theme::*};
use gpui::{prelude::*, *};

const STRIP_HEIGHT: f32 = 36.;
const BUTTON_WIDTH: f32 = 42.;
const DIVIDER_SPACE: f32 = 9.;
pub(super) const BUTTONS_WIDTH: f32 = 3. * BUTTON_WIDTH + DIVIDER_SPACE;
pub(super) const MIN_DRAG_WIDTH: f32 = 44.;

pub(crate) fn height(w: &Window) -> Pixels {
    px(if w.is_fullscreen() { 0. } else { STRIP_HEIGHT })
}

// The extended title bar puts the native top resize edge inside GPUI's client area.
// Keep the navigation focus handler from consuming the start of a resize there.
pub(super) fn top_resize_edge() -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(4.))
        .occlude()
}

pub(super) fn drag_area() -> Stateful<Div> {
    div()
        .id("window-drag")
        // Let Windows handle non-client clicks before a focusable GPUI ancestor consumes them.
        .occlude()
        .flex_1()
        .min_w(px(MIN_DRAG_WIDTH))
        .h(px(28.))
        .flex()
        .items_center()
        .window_control_area(WindowControlArea::Drag)
}

pub(super) fn buttons(w: &Window) -> Div {
    use WindowControlArea::*;
    let maximized = w.is_maximized();
    let mut row = div()
        .flex_none()
        .flex()
        .items_center()
        .child(div().mx(px(4.)).w(px(1.)).h(px(16.)).bg(rgba(REST_EDGE)));
    for (id, name, glyph, area) in [
        ("window-min", "Minimize window", "\u{e921}", Min),
        (
            "window-max",
            if maximized {
                "Restore window"
            } else {
                "Maximize window"
            },
            if maximized { "\u{e923}" } else { "\u{e922}" },
            Max,
        ),
        ("window-close", "Close window", "\u{e8bb}", Close),
    ] {
        let button = div()
            .id(id)
            .occlude()
            .relative()
            .w(px(BUTTON_WIDTH))
            .h(px(28.))
            .flex()
            .justify_center()
            .items_center()
            .rounded(px(5.))
            .text_color(rgb(BODY))
            .hover(move |d| {
                d.bg(if area == Close {
                    rgba(0xc42b1cff)
                } else {
                    rgba(GLASS_WHITE_SOFT)
                })
                .text_color(rgb(TEXT))
            })
            .window_control_area(area)
            .child(icon(glyph, 11.));
        row = row.child(accessibility::window_button(button, name, area));
    }
    row
}

pub(super) fn strip(w: &Window) -> Div {
    div()
        .relative()
        .occlude()
        .w_full()
        .h(height(w))
        .flex_none()
        .flex()
        .items_center()
        .px(px(6.))
        .bg(rgb(BG))
        .border_b_1()
        .border_color(rgba(REST_EDGE))
        .child(
            drag_area()
                .pl(px(8.))
                .child(crate::navigation_icons::waterline(78., 20.)),
        )
        .child(buttons(w))
}
