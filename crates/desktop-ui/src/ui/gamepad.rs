use super::*;
use windows::Gaming::Input::Gamepad;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
#[path = "../platform/windows/dualsense.rs"]
mod dualsense;
use windows::Win32::UI::Input::XboxController::*;
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow},
};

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

const BUTTONS: &[(XINPUT_GAMEPAD_BUTTON_FLAGS, &str)] = &[
    (XINPUT_GAMEPAD_DPAD_UP, "up"),
    (XINPUT_GAMEPAD_DPAD_DOWN, "down"),
    (XINPUT_GAMEPAD_DPAD_LEFT, "left"),
    (XINPUT_GAMEPAD_DPAD_RIGHT, "right"),
    (XINPUT_GAMEPAD_A, "enter"),
    (XINPUT_GAMEPAD_B, "escape"),
    (XINPUT_GAMEPAD_LEFT_SHOULDER, "shift-tab"),
    (XINPUT_GAMEPAD_RIGHT_SHOULDER, "tab"),
    (XINPUT_GAMEPAD_START, "space"),
    (XINPUT_GAMEPAD_BACK, "controller-guide"),
    (XINPUT_GAMEPAD_Y, "settings"),
    (XINPUT_GAMEPAD_X, "preview"),
];

fn buttons(state: &XINPUT_GAMEPAD) -> u16 {
    let mut bits = state.wButtons.0;
    // The left stick and D-pad send the same navigation actions.
    for (pressed, button) in [
        (state.sThumbLX < -18000, XINPUT_GAMEPAD_DPAD_LEFT),
        (state.sThumbLX > 18000, XINPUT_GAMEPAD_DPAD_RIGHT),
        (state.sThumbLY < -18000, XINPUT_GAMEPAD_DPAD_DOWN),
        (state.sThumbLY > 18000, XINPUT_GAMEPAD_DPAD_UP),
    ] {
        if pressed {
            bits |= button.0;
        }
    }
    bits
}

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

// Keep device enumeration and driver calls off the GPUI thread. Only navigation
// edges and held directions wake the UI, and only the foreground window reads input.
fn poll_controllers(hwnd: HWND, sender: async_channel::Sender<Event>) {
    let mut pad = None;
    let apartment = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut mapped_pads: Vec<Gamepad> = Vec::new();
    let mut slots = [false; 4];
    let mut scan = Instant::now();
    let mut active = None;
    let mut last_sample = Instant::now();
    let mut previous = 0;
    let mut next_repeat = Instant::now();
    while !sender.is_closed() && unsafe { IsWindow(Some(hwnd)).as_bool() } {
        if unsafe { GetForegroundWindow() } != hwnd {
            // Drop the HID reader so background presses cannot queue up on refocus.
            pad = None;
            previous = 0;
            std::thread::sleep(Duration::from_millis(150));
            continue;
        }
        let now = Instant::now();
        let refresh = now >= scan;
        if refresh {
            scan = now + Duration::from_secs(1);
            if apartment.is_ok() {
                mapped_pads = Gamepad::Gamepads().into_iter().flatten().collect();
            }
            if pad.is_none() {
                pad = dualsense::Pad::open();
            }
        }
        let mut current_xbox = 0;
        let mut right_y = 0.;
        for (index, connected) in slots.iter_mut().enumerate() {
            if refresh || *connected {
                let mut state = XINPUT_STATE::default();
                *connected = unsafe { XInputGetState(index as u32, &mut state) } == 0;
                if *connected {
                    current_xbox |= buttons(&state.Gamepad);
                    right_y = strongest(right_y, f32::from(state.Gamepad.sThumbRY) / 32768.);
                }
            }
        }
        let xbox = slots.contains(&true);
        // Also accept any gamepad for which Windows supplies a logical right
        // stick. Taking the strongest reading avoids doubling mirrored input.
        for pad in &mapped_pads {
            if let Ok(state) = pad.GetCurrentReading() {
                right_y = strongest(right_y, state.RightThumbstickY as f32);
            }
        }
        let sony = pad.as_mut().and_then(dualsense::Pad::sample);
        if sony.is_none() {
            pad = None;
        }
        // A mapper can expose the same physical press through both interfaces.
        let (sony_held, sony_pressed, sony_y) = sony.unwrap_or_default();
        right_y = strongest(right_y, sony_y);
        let device = match (sony.is_some(), xbox) {
            (true, true) if sony_pressed != 0 => Some(Family::DualSense),
            (true, true) if current_xbox & !previous != 0 => Some(Family::Xbox),
            (true, true) => active.or(Some(Family::DualSense)),
            (true, false) => Some(Family::DualSense),
            (false, true) => Some(Family::Xbox),
            (false, false) => None,
        };
        if device != active && sender.try_send(Event::Device(device)).is_ok() {
            active = device;
        }
        let current = current_xbox | sony_held;
        let mut keys = (current & !previous) | (sony_pressed & !current_xbox);
        if current != previous {
            next_repeat = now + Duration::from_millis(400);
        } else if now >= next_repeat {
            keys |= current & 0x000f;
            next_repeat = now + Duration::from_millis(115);
        }
        previous = current;
        if keys != 0 {
            let _ = sender.try_send(Event::Keys(keys));
        }
        let delta = scroll_delta(right_y, now.duration_since(last_sample));
        last_sample = now;
        if delta != 0. && sender.is_empty() {
            let _ = sender.try_send(Event::Scroll {
                delta,
                sampled: now,
            });
        }
        std::thread::sleep(Duration::from_millis(
            if pad.is_some() || xbox || !mapped_pads.is_empty() {
                16
            } else {
                150
            },
        ));
    }
    drop(mapped_pads);
    if apartment.is_ok() {
        unsafe { RoUninitialize() };
    }
}

pub(super) fn listen(w: &Window, cx: &mut Context<Library>) {
    let Ok(hwnd) = crate::player::parent(w) else {
        return;
    };
    let address = hwnd.0 as usize;
    let (sender, receiver) = async_channel::bounded(16);
    let lifetime = receiver.clone();
    cx.on_release(move |_, _| {
        lifetime.close();
    })
    .detach();
    std::thread::spawn(move || poll_controllers(HWND(address as *mut _), sender));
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
                        if keys & button.0 == 0 {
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
                            "enter" | "space" => {
                                // GPUI activates a focused button on key-up. Deliver the pair to
                                // RustyFin's own window so its ordinary keyboard path handles it.
                                use windows::Win32::{
                                    Foundation::{LPARAM, WPARAM},
                                    UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP},
                                };
                                let key = if name == "enter" { 0x0d } else { 0x20 };
                                if let Ok(hwnd) = crate::player::parent(w) {
                                    unsafe {
                                        let _ = PostMessageW(
                                            Some(hwnd),
                                            WM_KEYDOWN,
                                            WPARAM(key),
                                            LPARAM(1),
                                        );
                                        let _ = PostMessageW(
                                            Some(hwnd),
                                            WM_KEYUP,
                                            WPARAM(key),
                                            LPARAM(0xc0000001),
                                        );
                                    }
                                }
                            }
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
