use hidapi::{BusType, HidApi, HidDevice};
use windows::Win32::UI::Input::XboxController::*;

pub(super) struct Pad {
    device: HidDevice,
    bus: BusType,
    held: u16,
    right_y: f32,
}

impl Pad {
    pub(super) fn open() -> Option<Self> {
        let api = HidApi::new().ok()?;
        let gamepad = api.device_list().find(|d| {
            d.vendor_id() == 0x054c
                && d.product_id() == 0x0ce6
                && d.usage_page() == 1
                && d.usage() == 5
        })?;
        Some(Self {
            device: gamepad.open_device(&api).ok()?,
            bus: gamepad.bus_type(),
            held: 0,
            right_y: 0.,
        })
    }

    // Consume buffered reports without blocking. Preserve a short tap even if
    // its press and release both arrived between navigation ticks.
    pub(super) fn sample(&mut self) -> Option<(u16, u16, f32)> {
        let mut pressed = 0;
        let mut report = [0; 78];
        for _ in 0..64 {
            let len = self.device.read_timeout(&mut report, 0).ok()?;
            if len == 0 {
                break;
            }
            if let Some((current, right_y)) = controls(&report[..len], self.bus) {
                pressed |= current & !self.held;
                self.held = current;
                self.right_y = right_y;
            }
        }
        Some((self.held, pressed, self.right_y))
    }
}

fn controls(report: &[u8], bus: BusType) -> Option<(u16, f32)> {
    // Enhanced Bluetooth has an extra transport byte. Basic Bluetooth and USB
    // both use ID 1 but place the face buttons at different offsets. Windows
    // can pad basic Bluetooth reports to the full HID collection report length.
    let (sticks, controls) = match (report.first()?, bus) {
        (0x31, _) if report.len() >= 78 => (2, 9),
        (0x01, BusType::Bluetooth) if report.len() >= 10 => (1, 5),
        (0x01, BusType::Usb) if report.len() >= 64 => (1, 8),
        _ => return None,
    };
    let faces = report[controls];
    let shoulders = report[controls + 1];
    let hat = faces & 15;
    let x = report[sticks];
    let y = report[sticks + 1];
    let mut bits = 0;
    for (pressed, action) in [
        (faces & 0x10 != 0, XINPUT_GAMEPAD_X), // Square
        (faces & 0x20 != 0, XINPUT_GAMEPAD_A), // Cross
        (faces & 0x40 != 0, XINPUT_GAMEPAD_B), // Circle
        (faces & 0x80 != 0, XINPUT_GAMEPAD_Y), // Triangle
        (shoulders & 1 != 0, XINPUT_GAMEPAD_LEFT_SHOULDER),
        (shoulders & 2 != 0, XINPUT_GAMEPAD_RIGHT_SHOULDER),
        (shoulders & 0x10 != 0, XINPUT_GAMEPAD_BACK), // Create
        (shoulders & 0x20 != 0, XINPUT_GAMEPAD_START), // Options
        (matches!(hat, 7 | 0 | 1) || y < 58, XINPUT_GAMEPAD_DPAD_UP),
        (matches!(hat, 1..=3) || x > 197, XINPUT_GAMEPAD_DPAD_RIGHT),
        (matches!(hat, 3..=5) || y > 197, XINPUT_GAMEPAD_DPAD_DOWN),
        (matches!(hat, 5..=7) || x < 58, XINPUT_GAMEPAD_DPAD_LEFT),
    ] {
        if pressed {
            bits |= action.0;
        }
    }
    // HID Y increases downwards. The scroll path uses positive for stick up.
    Some((bits, (127.5 - f32::from(report[sticks + 3])) / 127.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a connected Bluetooth DualSense on Windows"]
    fn reads_a_live_bluetooth_report() {
        let pad = Pad::open().expect("DualSense gamepad collection");
        assert!(matches!(pad.bus, BusType::Bluetooth));
        let mut report = [0; 78];
        let len = pad
            .device
            .read_timeout(&mut report, 1500)
            .expect("read HID report");
        assert!(
            controls(&report[..len], pad.bus).is_some(),
            "unrecognised report ID or length"
        );
    }

    fn buttons(report: &[u8], bus: BusType) -> Option<u16> {
        controls(report, bus).map(|(buttons, _)| buttons)
    }

    #[test]
    fn maps_navigation_in_basic_and_enhanced_reports() {
        for (id, bus, len, sticks, controls) in [
            (1, BusType::Bluetooth, 10, 1, 5),
            (1, BusType::Bluetooth, 78, 1, 5),
            (0x31, BusType::Bluetooth, 78, 2, 9),
            (1, BusType::Usb, 64, 1, 8),
        ] {
            let mut report = vec![0; len];
            report[0] = id;
            report[sticks..=sticks + 1].fill(128);
            report[controls] = 8;
            for (raw, expected) in [(0, 1.), (128, -0.5 / 127.5), (255, -1.)] {
                report[sticks + 3] = raw;
                assert_eq!(super::controls(&report, bus), Some((0, expected)));
            }
            assert_eq!(buttons(&report, bus), Some(0));
            for (face, expected) in [
                (0x18, XINPUT_GAMEPAD_X),
                (0x28, XINPUT_GAMEPAD_A),
                (0x48, XINPUT_GAMEPAD_B),
                (0x88, XINPUT_GAMEPAD_Y),
            ] {
                report[controls] = face;
                assert_eq!(buttons(&report, bus), Some(expected.0));
            }
            report[controls] = 7;
            report[controls + 1] = 0x33;
            assert_eq!(
                buttons(&report, bus),
                Some(
                    XINPUT_GAMEPAD_DPAD_UP.0
                        | XINPUT_GAMEPAD_DPAD_LEFT.0
                        | XINPUT_GAMEPAD_LEFT_SHOULDER.0
                        | XINPUT_GAMEPAD_RIGHT_SHOULDER.0
                        | XINPUT_GAMEPAD_BACK.0
                        | XINPUT_GAMEPAD_START.0
                )
            );
            report[controls] = 8;
            report[controls + 1] = 0;
            report[sticks..=sticks + 1].fill(255);
            assert_eq!(
                buttons(&report, bus),
                Some(XINPUT_GAMEPAD_DPAD_DOWN.0 | XINPUT_GAMEPAD_DPAD_RIGHT.0)
            );
        }
        assert_eq!(buttons(&[0x31; 7], BusType::Bluetooth), None);
        assert_eq!(buttons(&[0xff; 78], BusType::Bluetooth), None);
    }
}
