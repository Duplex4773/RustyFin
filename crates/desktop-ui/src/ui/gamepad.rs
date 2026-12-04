use super::*;
use windows::Win32::UI::Input::XboxController::*;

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

pub(super) fn listen(w: &Window, cx: &mut Context<Library>) {
    cx.spawn_in(w, async move |view, cx| {
        let mut delay = Duration::from_secs(1);
        let mut previous = 0;
        let mut held = Instant::now();
        let mut repeat = Instant::now();
        let mut controller = None;
        loop {
            cx.background_executor().timer(delay).await;
            let Ok(active) = cx.update(|w, _| w.is_window_active()) else {
                break;
            };
            if !active {
                delay = Duration::from_millis(500);
                previous = 0;
                continue;
            }
            let mut state = XINPUT_STATE::default();
            controller = controller
                .filter(|i| unsafe { XInputGetState(*i, &mut state) } == 0)
                .or_else(|| (0..4).find(|&i| unsafe { XInputGetState(i, &mut state) } == 0));
            if controller.is_none() {
                previous = 0;
                delay = Duration::from_secs(1);
                continue;
            }
            delay = Duration::from_millis(45);
            let now = Instant::now();
            let current = buttons(&state.Gamepad);
            let mut keys = current & !previous;
            if current != previous {
                held = now;
                repeat = now;
            } else if now.duration_since(held) >= Duration::from_millis(400)
                && now.duration_since(repeat) >= Duration::from_millis(115)
            {
                keys = current & 0x000f;
                repeat = now;
            }
            previous = current;
            if keys == 0 {
                continue;
            }
            if cx
                .update(|w, cx| {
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
