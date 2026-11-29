use super::{accessibility, theme::*};
use gpui::{prelude::*, *};

const STRIP_HEIGHT: f32 = 36.;
const BUTTON_WIDTH: f32 = 48.;
const ICON_SIZE: f32 = 17.;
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

pub(super) fn drag_area(w: &Window) -> Div {
    div().when(!w.is_fullscreen(), |d| {
        // Let Windows own caption presses without intercepting page scrolling.
        d.block_mouse_except_scroll()
            .window_control_area(WindowControlArea::Drag)
    })
}

pub(super) fn buttons(w: &Window, _cx: &Context<super::Library>) -> Div {
    use WindowControlArea::*;
    let maximized = w.is_maximized();
    let mut row = div()
        .absolute()
        .top_0()
        .right_0()
        .w(px(BUTTONS_WIDTH))
        .h(px(STRIP_HEIGHT))
        .flex()
        .items_center()
        .child(div().mx(px(4.)).w(px(1.)).h(px(16.)).bg(rgba(REST_EDGE)));
    for (id, name, path, area) in [
        ("window-min", "Minimize window", "window/minimize", Min),
        (
            "window-max",
            if maximized {
                "Restore window"
            } else {
                "Maximize window"
            },
            if maximized {
                "window/restore"
            } else {
                "window/maximize"
            },
            Max,
        ),
        ("window-close", "Close window", "window/close", Close),
    ] {
        let button = div()
            .id(id)
            .group(id)
            .occlude()
            .relative()
            .flex_none()
            .w(px(BUTTON_WIDTH))
            .h_full()
            .flex()
            .justify_center()
            .items_center()
            .hover(move |d| {
                d.bg(if area == Close {
                    rgba(0xc42b1cff)
                } else {
                    rgba(GLASS_WHITE_SOFT)
                })
            })
            .window_control_area(area)
            .child(
                svg()
                    .path(path)
                    .size(px(ICON_SIZE))
                    .flex_none()
                    .text_color(rgb(0xd6dbe4))
                    .group_hover(id, |s| s.text_color(rgb(TEXT))),
            );
        #[cfg(target_os = "linux")]
        let button = button.on_click(_cx.listener(move |view, _, w, cx| match area {
            Min => w.minimize_window(),
            Max => w.zoom_window(),
            Close => view.close_linux_window(w, cx),
            _ => {}
        }));
        row = row.child(accessibility::window_button(button, name, area));
    }
    row
}

pub(super) fn strip(w: &Window, cx: &Context<super::Library>) -> Div {
    div()
        .relative()
        .occlude()
        .w_full()
        .h(height(w))
        .flex_none()
        .flex()
        .items_center()
        .bg(rgb(BG))
        .border_b_1()
        .border_color(rgba(REST_EDGE))
        .child(
            drag_area(w)
                .size_full()
                .flex()
                .items_center()
                .pl(px(14.))
                .child(crate::navigation_icons::waterline(78., 20.)),
        )
        .child(buttons(w, cx))
        .when(!w.is_maximized(), |d| d.child(top_resize_edge()))
}
