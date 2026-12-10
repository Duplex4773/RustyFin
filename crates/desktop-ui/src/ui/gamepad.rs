use super::*;

#[cfg(target_os = "linux")]
#[path = "gamepad/linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "gamepad/windows.rs"]
mod platform;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Family {
    DualSense,
    Xbox,
}

impl Family {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::DualSense => "DualSense",
            Self::Xbox => "Xbox",
        }
    }
}

enum Event {
    Device(Option<Family>),
    Keys(u16),
    Scroll { delta: f32, sampled: Instant },
}

const UP: u16 = 0x0001;
const DOWN: u16 = 0x0002;
const LEFT: u16 = 0x0004;
const RIGHT: u16 = 0x0008;
const DIRECTIONS: u16 = UP | DOWN | LEFT | RIGHT;
const START: u16 = 0x0010;
const BACK: u16 = 0x0020;
const LEFT_SHOULDER: u16 = 0x0100;
const RIGHT_SHOULDER: u16 = 0x0200;
const SOUTH: u16 = 0x1000;
const EAST: u16 = 0x2000;
const WEST: u16 = 0x4000;
const NORTH: u16 = 0x8000;

const BUTTONS: &[(u16, &str)] = &[
    (UP, "up"),
    (DOWN, "down"),
    (LEFT, "left"),
    (RIGHT, "right"),
    (SOUTH, "enter"),
    (EAST, "escape"),
    (LEFT_SHOULDER, "shift-tab"),
    (RIGHT_SHOULDER, "tab"),
    (START, "space"),
    (BACK, "controller-guide"),
    (NORTH, "settings"),
    (WEST, "preview"),
];

// A dead zone suppresses drift. A quadratic response gives fine movement near
// centre and roughly a page per half-second at full travel in a 1080p window.
fn scroll_delta(axis: f32, elapsed: Duration) -> f32 {
    const DEAD_ZONE: f32 = 0.23;
    let travel = ((axis.abs() - DEAD_ZONE) / (1. - DEAD_ZONE)).clamp(0., 1.);
    axis.signum() * travel * travel * 1600. * elapsed.as_secs_f32().min(0.04)
}

fn strongest(a: f32, b: f32) -> f32 {
    if b.abs() > a.abs() { b } else { a }
}

pub(super) fn listen(w: &mut Window, cx: &mut Context<Library>) {
    let (sender, receiver) = async_channel::bounded(16);
    let lifetime = receiver.clone();
    cx.on_release(move |_, _| {
        lifetime.close();
    })
    .detach();
    platform::spawn(w, cx, sender);
    cx.spawn_in(w, async move |view, cx| {
        while let Ok(event) = receiver.recv().await {
            if cx
                .update(|w, cx| {
                    let keys = match event {
                        Event::Device(device) => {
                            let _ = view.update(cx, |s, cx| {
                                s.connected_pad = device;
                                cx.notify();
                            });
                            return;
                        }
                        Event::Scroll { delta, sampled } => {
                            if w.is_window_active() && sampled.elapsed() < Duration::from_millis(75)
                            {
                                let _ =
                                    view.update(cx, |s, cx| s.scroll_with_controller(delta, w, cx));
                            }
                            return;
                        }
                        Event::Keys(keys) => keys,
                    };
                    if !w.is_window_active() {
                        return;
                    }
                    let woke_gallery = view.update(cx, |s, cx| {
                        s.gallery.input();
                        if s.gallery.session.is_some() {
                            s.end_gallery(w, cx);
                            return true;
                        }
                        false
                    });
                    if woke_gallery.unwrap_or(false) {
                        return;
                    }
                    for &(button, name) in BUTTONS {
                        if keys & button == 0 {
                            continue;
                        }
                        let handled = view.update(cx, |s, cx| {
                            if let Some(p) = s.player.as_mut().filter(|_| !s.controls.mini) {
                                p.use_keyboard_controls();
                                cx.notify();
                            }
                            if name == "controller-guide" {
                                if s.can_show_controller_notice()
                                    && let Some(kind) = s.connected_pad
                                {
                                    s.open_controller_guide(kind, w, cx);
                                }
                                return true;
                            }
                            if s.adding_connection.is_some() {
                                return match name {
                                    "escape" => {
                                        s.end_add_connection(w, cx);
                                        true
                                    }
                                    "up" | "left" => {
                                        w.focus_prev(cx);
                                        true
                                    }
                                    "down" | "right" => {
                                        w.focus_next(cx);
                                        true
                                    }
                                    _ => false,
                                };
                            }
                            if s.settings_overlay.is_some() {
                                return false;
                            }
                            s.controller_search_key(name, w, cx)
                        });
                        if handled.unwrap_or(false) {
                            continue;
                        }
                        match name {
                            "settings" | "preview" => {
                                let _ = view.update(cx, |s, cx| {
                                    if s.player.is_some() && !s.controls.mini {
                                        if name == "settings" {
                                            s.toggle_player_menu(PlayerMenu::Settings, w, cx);
                                        } else {
                                            s.start_preview(w, cx);
                                        }
                                    } else if name == "preview"
                                        && s.popup_menu.is_none()
                                        && s.settings_overlay.is_none()
                                    {
                                        s.focused_home_actions(w, cx);
                                    }
                                });
                            }
                            "tab" | "shift-tab" => {
                                let use_trapped_tab = view.update(cx, |s, cx| {
                                    if s.settings_overlay.is_some() && s.adding_connection.is_none()
                                    {
                                        return true;
                                    } else if s.player.is_some() && !s.controls.mini {
                                        s.step_player_focus(name == "tab", w, cx);
                                    } else if name == "tab" {
                                        w.focus_next(cx);
                                    } else {
                                        w.focus_prev(cx);
                                    }
                                    false
                                });
                                if use_trapped_tab.unwrap_or(false)
                                    && let Ok(key) = Keystroke::parse(name)
                                {
                                    w.dispatch_keystroke(key, cx);
                                }
                            }
                            "enter" | "space" => platform::activate(name, w, cx),
                            other => {
                                if let Ok(key) = Keystroke::parse(other) {
                                    w.dispatch_keystroke(key, cx);
                                }
                            }
                        }
                    }
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{scroll_delta, strongest};
    use std::time::Duration;

    #[test]
    fn right_stick_has_a_dead_zone_and_proportional_speed() {
        let tick = Duration::from_millis(16);
        for drift in [-0.22, 0., 0.22] {
            assert_eq!(scroll_delta(drift, tick), 0.);
        }
        let fine = scroll_delta(0.4, tick);
        let full = scroll_delta(1., tick);
        assert!(0. < fine && fine < full);
        assert_eq!(scroll_delta(-1., tick), -full);
        assert_eq!(scroll_delta(1., tick * 2), full * 2.);
        assert_eq!(
            scroll_delta(1., Duration::from_secs(1)),
            scroll_delta(1., Duration::from_millis(40))
        );
        assert_eq!(strongest(0.9, 0.9), 0.9);
        assert_eq!(strongest(0., -0.8), -0.8);
    }
}
