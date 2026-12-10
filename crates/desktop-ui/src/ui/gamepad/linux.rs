use super::*;
use gilrs::{Axis, Button, Gilrs};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const MAPPING: &[(Button, u16)] = &[
    (Button::DPadUp, UP),
    (Button::DPadDown, DOWN),
    (Button::DPadLeft, LEFT),
    (Button::DPadRight, RIGHT),
    (Button::South, SOUTH),
    (Button::East, EAST),
    (Button::LeftTrigger, LEFT_SHOULDER),
    (Button::RightTrigger, RIGHT_SHOULDER),
    (Button::Start, START),
    (Button::Select, BACK),
    (Button::North, NORTH),
    (Button::West, WEST),
];

fn family(vendor: Option<u16>, product: Option<u16>) -> Option<Family> {
    match (vendor, product) {
        (Some(0x054c), Some(0x0ce6 | 0x0df2)) => Some(Family::DualSense),
        (Some(0x045e), _) => Some(Family::Xbox),
        _ => None,
    }
}

fn stick_directions(x: f32, y: f32) -> u16 {
    for_axis(x, LEFT, RIGHT) | for_axis(y, DOWN, UP)
}

fn for_axis(value: f32, negative: u16, positive: u16) -> u16 {
    const THRESHOLD: f32 = 18000. / 32768.;
    if value < -THRESHOLD {
        negative
    } else if value > THRESHOLD {
        positive
    } else {
        0
    }
}

fn poll_controllers(sender: async_channel::Sender<Event>, foreground: Arc<AtomicBool>) {
    let Ok(mut controllers) = Gilrs::new() else {
        return;
    };
    let mut active = None;
    let mut last_sample = Instant::now();
    let mut previous = 0;
    let mut next_repeat = last_sample;
    while !sender.is_closed() {
        let now = Instant::now();
        let mut pressed = 0;
        let mut last_input = None;
        while let Some(event) = controllers.next_event() {
            let pad = controllers.gamepad(event.id);
            let Some(kind) = family(pad.vendor_id(), pad.product_id()) else {
                continue;
            };
            if let gilrs::EventType::ButtonPressed(button, _) = event.event
                && let Some((_, bit)) = MAPPING.iter().find(|(mapped, _)| *mapped == button)
            {
                pressed |= bit;
                last_input = Some(kind);
            }
        }
        let mut attached = None;
        let mut keep_active = false;
        let mut current = 0;
        let mut right_y = 0.;
        for (_, pad) in controllers.gamepads() {
            let Some(kind) = family(pad.vendor_id(), pad.product_id()) else {
                continue;
            };
            attached.get_or_insert(kind);
            keep_active |= active == Some(kind);
            for &(button, bit) in MAPPING {
                if pad.is_pressed(button) {
                    current |= bit;
                }
            }
            current |= stick_directions(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY));
            right_y = strongest(right_y, pad.value(Axis::RightStickY));
        }
        let device = last_input.or(if keep_active { active } else { attached });
        if device != active && sender.try_send(Event::Device(device)).is_ok() {
            active = device;
        }
        if foreground.load(Ordering::Relaxed) {
            let mut keys = (current | pressed) & !previous;
            if current != previous {
                next_repeat = now + Duration::from_millis(400);
            } else if now >= next_repeat {
                keys |= current & DIRECTIONS;
                next_repeat = now + Duration::from_millis(115);
            }
            if keys != 0 {
                let _ = sender.try_send(Event::Keys(keys));
            }
            let delta = scroll_delta(right_y, now.duration_since(last_sample));
            if delta != 0. && sender.is_empty() {
                let _ = sender.try_send(Event::Scroll {
                    delta,
                    sampled: now,
                });
            }
        } else {
            next_repeat = now + Duration::from_millis(400);
        }
        previous = current;
        last_sample = now;
        std::thread::sleep(Duration::from_millis(if attached.is_some() {
            16
        } else {
            150
        }));
    }
}

pub(super) fn spawn(
    w: &mut Window,
    cx: &mut Context<Library>,
    sender: async_channel::Sender<Event>,
) {
    let foreground = Arc::new(AtomicBool::new(w.is_window_active()));
    let observed = Arc::clone(&foreground);
    cx.observe_window_activation(w, move |_, w, _| {
        observed.store(w.is_window_active(), Ordering::Relaxed);
    })
    .detach();
    std::thread::spawn(move || poll_controllers(sender, foreground));
}

pub(super) fn activate(name: &'static str, w: &mut Window, cx: &mut App) {
    if let Ok(keystroke) = Keystroke::parse(name) {
        w.dispatch_keystroke(keystroke.clone(), cx);
        w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{DOWN, Family, LEFT, RIGHT, UP, family, stick_directions};

    #[test]
    fn recognizes_linux_controller_ids_and_normalized_directions() {
        assert_eq!(family(Some(0x054c), Some(0x0ce6)), Some(Family::DualSense));
        assert_eq!(family(Some(0x054c), Some(0x0df2)), Some(Family::DualSense));
        assert_eq!(family(Some(0x045e), Some(0x0b13)), Some(Family::Xbox));
        assert_eq!(family(Some(0x054c), Some(0x1234)), None);
        assert_eq!(family(None, None), None);
        assert_eq!(stick_directions(0.4, -0.4), 0);
        assert_eq!(stick_directions(1., 1.), RIGHT | UP);
        assert_eq!(stick_directions(-1., -1.), LEFT | DOWN);
    }
}
