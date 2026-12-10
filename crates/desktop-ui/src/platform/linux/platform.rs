use crate::{
    jellyfin::{PlayRequest, Route},
    preferences::DesktopSettings,
};
use anyhow::Result;
use gpui::{DisplayId, Window};

pub fn display_label(_: DisplayId) -> Option<String> {
    None
}

pub(super) fn playback_display_resolution(
    window: &Window,
    cx: &gpui::App,
) -> Option<crate::jellyfin::VideoResolution> {
    use crate::jellyfin::VideoResolution;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Wayland(_) => {
            // GPUI exposes the assigned output's mode in logical pixels at the window's scale.
            let size = window.display(cx)?.bounds().size;
            let scale = window.scale_factor();
            VideoResolution::new(
                (f32::from(size.width) * scale).round() as u32,
                (f32::from(size.height) * scale).round() as u32,
            )
        }
        RawWindowHandle::Xcb(handle) => x11_display_resolution(handle.window.get()),
        RawWindowHandle::Xlib(handle) => x11_display_resolution(handle.window.try_into().ok()?),
        _ => None,
    }
}

fn x11_display_resolution(window: u32) -> Option<crate::jellyfin::VideoResolution> {
    use x11rb::protocol::{randr, xproto};

    let (connection, _) = x11rb::connect(None).ok()?;
    let bounds = xproto::get_geometry(&connection, window)
        .ok()?
        .reply()
        .ok()?;
    let center = xproto::translate_coordinates(
        &connection,
        window,
        bounds.root,
        (bounds.width / 2) as i16,
        (bounds.height / 2) as i16,
    )
    .ok()?
    .reply()
    .ok()?;
    let monitors = randr::get_monitors(&connection, bounds.root, true)
        .ok()?
        .reply()
        .ok()?;
    let within = |coordinate: i16, origin: i16, length: u16| {
        (0..i32::from(length)).contains(&(i32::from(coordinate) - i32::from(origin)))
    };
    let monitor = monitors.monitors.iter().find(|monitor| {
        within(center.dst_x, monitor.x, monitor.width)
            && within(center.dst_y, monitor.y, monitor.height)
    })?;
    crate::jellyfin::VideoResolution::new(monitor.width.into(), monitor.height.into())
}

pub fn hdr_settings(_: &Window) -> Option<HdrSettings> {
    None
}

pub fn sdr_output(_: &Window) -> Option<SdrOutput> {
    None
}

pub fn prepare_route(request: &mut PlayRequest, _: super::PlaybackOutput, _: &DesktopSettings) {
    // The embedded video surface outputs SDR. The host handles display policy.
    request.tone_map_to_sdr(false);
    if matches!(
        request.route,
        Route::Dolby(_) | Route::Mel81 | Route::Profile7
    ) {
        request.route = Route::Mpv;
    }
}

pub fn audio_devices() -> Result<Vec<(String, String)>> {
    Ok(Vec::new())
}

pub struct HdrSettings {
    pub name: String,
    pub bits_per_channel: u32,
    pub enabled: bool,
    pub supported: bool,
    pub description: String,
}

impl HdrSettings {
    pub fn set(&self, _: bool) -> Result<()> {
        anyhow::bail!("Display HDR settings are managed by the desktop.")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SdrOutput {
    pub hdr_available: bool,
}

impl std::fmt::Display for SdrOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The playback surface uses SDR.")
    }
}
impl std::error::Error for SdrOutput {}

#[derive(Debug)]
pub enum OutputLost {
    DeviceChanged,
}
impl std::fmt::Display for OutputLost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The audio output is unavailable.")
    }
}
impl std::error::Error for OutputLost {}

pub mod endpoints {
    pub(crate) fn mpv_name(id: Option<&str>) -> String {
        id.unwrap_or("auto").to_owned()
    }
}

pub mod local {
    pub struct LocalSource;
    impl LocalSource {
        pub fn has_text(&self, _: i32) -> bool {
            false
        }
        pub fn seek_missed_text(&self, _: i32, _: f64) -> bool {
            false
        }
        pub fn text_at(&self, _: i32, _: f64) -> String {
            String::new()
        }
    }
}

pub mod transport {
    pub enum MediaCommand {
        Play,
        Pause,
        Stop,
        Next,
        Restart,
    }

    pub struct Transport;
    impl Transport {
        pub fn poll(&mut self, _: bool, _: bool) -> Option<MediaCommand> {
            None
        }
    }
}
