use super::*;
use windows::Gaming::Input::Gamepad;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
#[path = "../../platform/windows/dualsense.rs"]
mod dualsense;
use windows::Win32::UI::Input::XboxController::*;
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow},
};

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
            keys |= current & DIRECTIONS;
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

pub(super) fn spawn(w: &Window, _: &mut Context<Library>, sender: async_channel::Sender<Event>) {
    if let Ok(hwnd) = crate::player::parent(w) {
        let address = hwnd.0 as usize;
        std::thread::spawn(move || poll_controllers(HWND(address as *mut _), sender));
    }
}

pub(super) fn activate(name: &str, w: &mut Window, _: &mut App) {
    // GPUI activates a focused button on key-up. Deliver the pair to
    // RustyFin's own window so its ordinary keyboard path handles it.
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP},
    };
    let key = if name == "enter" { 0x0d } else { 0x20 };
    if let Ok(hwnd) = crate::player::parent(w) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(key), LPARAM(1));
            let _ = PostMessageW(Some(hwnd), WM_KEYUP, WPARAM(key), LPARAM(0xc0000001));
        }
    }
}
