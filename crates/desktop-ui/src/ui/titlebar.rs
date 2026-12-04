use super::{accessibility, theme::*};
use gpui::{prelude::*, *};

const STRIP_HEIGHT: f32 = 36.;
const BUTTON_WIDTH: f32 = 48.;
const ICON_SIZE: f32 = 17.;
const DIVIDER_SPACE: f32 = 9.;
pub(super) const BUTTONS_WIDTH: f32 = 3. * BUTTON_WIDTH + DIVIDER_SPACE;
pub(super) const MIN_DRAG_WIDTH: f32 = 44.;

pub(super) fn visible(w: &Window) -> bool {
    // Some X11 window managers always supply their own frame.
    #[cfg(target_os = "linux")]
    if matches!(w.window_decorations(), Decorations::Server) {
        return false;
    }
    !w.is_fullscreen()
}

pub(crate) fn height(w: &Window) -> Pixels {
    px(if visible(w) { STRIP_HEIGHT } else { 0. })
}

// The extended title bar puts the native top resize edge inside GPUI's client area.
// Keep the navigation focus handler from consuming the start of a resize there.
pub(super) fn top_resize_edge() -> Div {
    let edge = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(4.))
        .occlude();
    #[cfg(target_os = "linux")]
    let edge = edge.on_mouse_down(MouseButton::Left, |_, window, cx| {
        window.start_window_resize(ResizeEdge::Top);
        cx.stop_propagation();
    });
    edge
}

pub(super) fn drag_area(w: &Window) -> Div {
    div().when(visible(w), |d| {
        let drag = d
            .block_mouse_except_scroll()
            .window_control_area(WindowControlArea::Drag);
        #[cfg(target_os = "linux")]
        let drag = drag.on_mouse_down(MouseButton::Left, |event, window, cx| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
            cx.stop_propagation();
        });
        drag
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
        let button = {
            let library = _cx.weak_entity();
            button.on_click(move |_, window, cx| {
                match area {
                    Min => window.minimize_window(),
                    Max => window.zoom_window(),
                    Close => {
                        let _ =
                            library.update(cx, |view, cx| view.close_desktop_window(window, cx));
                    }
                    _ => {}
                }
                cx.stop_propagation();
            })
        };
        row = row.child(accessibility::window_button(button, name, area));
    }
    row
}

pub(super) fn strip(w: &Window, cx: &Context<super::Library>) -> Div {
    strip_layout(w, cx, true)
        .bg(rgb(BG))
        .border_b_1()
        .border_color(rgba(REST_EDGE))
}

pub(super) fn sign_in_strip(w: &Window, cx: &Context<super::Library>) -> Div {
    strip_layout(w, cx, false)
}

fn strip_layout(w: &Window, cx: &Context<super::Library>, show_brand: bool) -> Div {
    div()
        .relative()
        .occlude()
        .w_full()
        .h(height(w))
        .flex_none()
        .flex()
        .items_center()
        .child(
            drag_area(w)
                .size_full()
                .flex()
                .items_center()
                .pl(px(14.))
                .when(show_brand, |d| {
                    d.child(crate::navigation_icons::waterline(78., 20.))
                }),
        )
        .child(buttons(w, cx))
        .when(!w.is_maximized(), |d| d.child(top_resize_edge()))
}
