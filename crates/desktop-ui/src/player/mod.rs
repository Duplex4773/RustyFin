use rustyfin_core::session::{PendingReport, SessionReports};
use rustyfin_mpv::NumericProperty;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/platform.rs"]
mod linux;
pub(crate) mod reporting;
pub(crate) use reporting::report as submit_report;
pub(crate) mod software_video;

/// Host integrations available to both the full Settings screen and the player menu.
pub(crate) struct PlaybackCapabilities {
    pub display_controls: bool,
    pub audio_endpoints: bool,
    pub native_dolby: bool,
    pub rtx_vsr: bool,
}
pub(crate) const PLAYBACK_CAPS: PlaybackCapabilities = PlaybackCapabilities {
    display_controls: cfg!(windows),
    audio_endpoints: cfg!(windows),
    native_dolby: cfg!(windows),
    rtx_vsr: cfg!(windows),
};

pub(crate) fn playback_display_limit(
    prefs: &crate::preferences::DesktopSettings,
    window: &gpui::Window,
    cx: &gpui::App,
) -> Option<crate::jellyfin::VideoResolution> {
    if !prefs.video.transcoding.above_display {
        return None;
    }
    display_resolution(window, cx)
}

pub(crate) fn display_resolution(
    window: &gpui::Window,
    #[cfg_attr(windows, allow(unused_variables))] cx: &gpui::App,
) -> Option<crate::jellyfin::VideoResolution> {
    #[cfg(windows)]
    {
        refresh::display_resolution(parent(window).ok()?)
    }
    #[cfg(target_os = "linux")]
    {
        linux::playback_display_resolution(window, cx)
    }
}
#[cfg(target_os = "linux")]
pub use linux::{
    HdrSettings, OutputLost, SdrOutput, audio_devices, display_label, endpoints, hdr_settings,
    local, prepare_route, sdr_output, transport,
};

#[cfg(target_os = "windows")]
pub fn hdr_settings(window: &Window) -> Option<HdrSettings> {
    parent(window).and_then(HdrSettings::read).ok()
}
#[cfg(target_os = "windows")]
#[path = "../platform/windows/display.rs"]
mod display;
#[cfg(target_os = "windows")]
#[path = "../platform/windows/endpoints.rs"]
mod endpoints;
#[cfg(target_os = "windows")]
pub use display::{Hdr10Output, HdrSettings, SdrOutput};
#[cfg(target_os = "windows")]
pub use endpoints::devices as audio_devices;
#[cfg(target_os = "windows")]
#[path = "../platform/windows/local.rs"]
mod local;
mod mel;
pub use mel::LayerError;
mod mpv;
pub(crate) mod mpv_config;
pub use mpv::Metric;
pub use mpv::ShaderStatus;
#[cfg(target_os = "linux")]
pub(crate) use mpv::{DirectWaylandFailure, NeedsSdrStream, wait_for_retirement};
#[cfg(target_os = "windows")]
#[path = "../platform/windows/native.rs"]
mod native;
mod performance;
#[cfg(target_os = "windows")]
#[path = "../platform/windows/refresh.rs"]
mod refresh;
#[cfg(target_os = "windows")]
#[path = "../platform/windows/transport.rs"]
pub mod transport;
#[cfg(target_os = "windows")]
pub(crate) use native::NativeDolbyUnavailable;
#[cfg(target_os = "windows")]
pub use native::OutputLost;

use crate::jellyfin::{PlayRequest, Route};
use crate::preferences::Shader;
use anyhow::{Context, Result, ensure};
use gpui::Window;
#[cfg(target_os = "windows")]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::{Duration, Instant};
#[cfg(target_os = "windows")]
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const CONTROLS_IDLE: Duration = Duration::from_millis(2600);
const CONTROLS_REVEAL: Duration = Duration::from_millis(150);
const CONTROLS_FADE: Duration = Duration::from_millis(180);

struct ControlsVisibility {
    #[cfg(target_os = "linux")]
    pinned: bool,
    last_activity: Instant,
    fade_start: Option<Instant>,
    reveal: Option<(Instant, f32)>,
    visible: f32,
}

impl ControlsVisibility {
    fn wake(&mut self, now: Instant) {
        if self.fade_start.is_some() || self.visible == 0. && self.reveal.is_none() {
            self.reveal = Some((now, self.visible));
        }
        self.last_activity = now;
        self.fade_start = None;
    }

    fn opacity(&mut self, now: Instant, pinned: bool, animate: bool) -> f32 {
        #[cfg(target_os = "linux")]
        {
            self.pinned = pinned;
        }
        if pinned {
            self.wake(now);
        }
        if now.duration_since(self.last_activity) < CONTROLS_IDLE {
            self.visible = if animate && let Some((start, from)) = self.reveal {
                let t = (now.duration_since(start).as_secs_f32() / CONTROLS_REVEAL.as_secs_f32())
                    .min(1.);
                // Keep the control interactive on its first frame.
                (1. - (1. - from) * (1. - t).powi(3)).max(0.001)
            } else {
                1.
            };
            if self.visible >= 1. {
                self.reveal = None;
            }
            return self.visible;
        }
        self.reveal = None;
        if !animate {
            self.visible = 0.;
            return 0.;
        }
        // Playback status is polled at 5 Hz. Start the fade on the first frame
        // after the timeout, then render the transition at the display cadence.
        let start = *self.fade_start.get_or_insert(now);
        let t = (now.duration_since(start).as_secs_f32() / CONTROLS_FADE.as_secs_f32()).min(1.);
        self.visible = 1. - t * t * (3. - 2. * t);
        self.visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_fade_from_the_first_idle_frame_and_wake_on_input() {
        let now = Instant::now();
        let mut controls = ControlsVisibility {
            #[cfg(target_os = "linux")]
            pinned: false,
            last_activity: now,
            fade_start: None,
            reveal: None,
            visible: 1.,
        };
        let idle_frame = now + CONTROLS_IDLE + Duration::from_millis(160);
        assert_eq!(controls.opacity(idle_frame, false, true), 1.);
        assert!(
            (controls.opacity(idle_frame + CONTROLS_FADE / 2, false, true) - 0.5).abs() < 0.001
        );
        assert_eq!(
            controls.opacity(idle_frame + CONTROLS_FADE, false, true),
            0.
        );

        let input = idle_frame + Duration::from_secs(2);
        controls.wake(input);
        assert!(controls.opacity(input, false, true) < 0.01);
        controls.wake(input + Duration::from_millis(40));
        assert!(controls.opacity(input + Duration::from_millis(65), false, true) > 0.5);
        assert_eq!(controls.opacity(input + CONTROLS_REVEAL, false, true), 1.);
        let paused = input + CONTROLS_IDLE;
        assert_eq!(controls.opacity(paused, true, false), 1.);
        assert_eq!(controls.opacity(paused + CONTROLS_IDLE, false, false), 0.);
    }
}

#[cfg(target_os = "windows")]
pub fn display_label(id: gpui::DisplayId) -> Option<String> {
    let device =
        refresh::monitor_device(windows::Win32::Graphics::Gdi::HMONITOR(u64::from(id) as _))?;
    let name = String::from_utf16_lossy(
        &device[..device.iter().position(|v| *v == 0).unwrap_or(device.len())],
    );
    let number = name.rsplit("DISPLAY").next()?.parse::<u32>().ok()?;
    Some(format!("Display {number}"))
}

#[derive(Clone, Copy)]
pub enum PlaybackOutput {
    Default,
    #[cfg(windows)]
    Hdr10,
    #[cfg(windows)]
    Sdr(SdrOutput),
}

impl PlaybackOutput {
    pub fn apply(self, request: &mut PlayRequest) {
        if let Some(preferred) = request.hdr_route.take() {
            request.route = preferred;
        }
        match self {
            Self::Default => {}
            #[cfg(windows)]
            Self::Sdr(output) => request.tone_map_to_sdr(output.hdr_available),
            #[cfg(windows)]
            Self::Hdr10 => {
                if let Some(route) = request
                    .route
                    .for_hdr10_display(request.source.media_streams.as_deref().unwrap_or_default())
                {
                    request.hdr_route = Some(std::mem::replace(&mut request.route, route));
                }
            }
        }
    }
}

pub fn playback_output(window: &gpui::Window) -> PlaybackOutput {
    #[cfg(windows)]
    if let Some(output) = parent(window).ok().and_then(display::playback_output) {
        return output;
    }
    #[cfg(not(windows))]
    let _ = window;
    PlaybackOutput::Default
}

#[cfg(windows)]
pub fn sdr_output(window: &Window) -> Option<SdrOutput> {
    match playback_output(window) {
        PlaybackOutput::Sdr(output) => Some(output),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
pub fn prepare_route(
    request: &mut PlayRequest,
    output: PlaybackOutput,
    prefs: &crate::preferences::DesktopSettings,
) {
    match request.route {
        Route::Profile7 => {
            use crate::jellyfin::hdr::{Profile7Playback, profile7_playback};
            request.route = match profile7_playback(
                local::profile7_is_fel(request.url.as_str()).ok(),
                !prefs.video.mel_to_81,
                prefs.video.windows_dolby && !matches!(output, PlaybackOutput::Sdr(_)),
            ) {
                Profile7Playback::ReconstructFel => Route::MpvProfile7 { fel: true },
                Profile7Playback::Hdr10Base => Route::MelHdr10,
                Profile7Playback::NativeMel81 => Route::Mel81,
                Profile7Playback::DynamicMetadata => Route::MpvProfile7 { fel: false },
            };
        }
        Route::Dolby(_) if !prefs.video.windows_dolby => request.route = Route::MpvDolby,
        _ => {}
    }
    output.apply(request);
}

pub use rustyfin_mpv::Status;

enum Engine {
    Mpv(Box<mpv::Mpv>),
    #[cfg(target_os = "windows")]
    Native(native::Native),
}
#[cfg(target_os = "windows")]
struct Surface(HWND);
#[cfg(target_os = "windows")]
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

pub struct Player {
    #[cfg(target_os = "linux")]
    pub render_wake_task: Option<gpui::Task<()>>,
    // The engine must release its presentation resources before destroying the HWND.
    engine: Engine,
    #[cfg(target_os = "windows")]
    surface: Surface,
    pub label: String,
    pub opening_request: PlayRequest,
    pub route_notice: Option<&'static str>,
    pub performance: performance::Performance,
    #[cfg(target_os = "linux")]
    frame_error: Option<anyhow::Error>,
    #[cfg(target_os = "linux")]
    pub(crate) last_video_frame: Option<Instant>,
    pub local_file: bool,
    buffered_local_file: bool,
    pub status: Status,
    #[cfg(target_os = "windows")]
    refresh: Option<refresh::RefreshMatch>,
    pub transport: Option<transport::Transport>,
    reports: SessionReports,
    #[cfg(target_os = "windows")]
    surface_rect: RECT,
    opened: Instant,
    last_pointer: gpui::Point<gpui::Pixels>,
    controls: ControlsVisibility,
    keyboard_controls: bool,
    pub audio_only: bool,
    pub seekable: bool,
    pub panel_open: bool,
    pub caption_height: f32,
    subtitle_position: u8,
    pub pcm_volume: Option<f64>,
}

#[cfg(target_os = "windows")]
pub(crate) fn parent(window: &Window) -> Result<HWND> {
    match HasWindowHandle::window_handle(window)
        .map_err(|e| anyhow::anyhow!("Reading the player window handle: {e}"))?
        .as_raw()
    {
        RawWindowHandle::Win32(w) => Ok(HWND(w.hwnd.get() as *mut _)),
        _ => anyhow::bail!("RustyFin requires Windows."),
    }
}

#[cfg(target_os = "windows")]
fn surface_rect(window: &Window) -> RECT {
    let bounds = window.viewport_size();
    let scale = window.scale_factor();
    let top = (f32::from(crate::ui::titlebar::height(window)) * scale).round() as i32;
    RECT {
        left: 0,
        top,
        right: (f32::from(bounds.width) * scale).round().max(1.) as i32,
        bottom: ((f32::from(bounds.height) * scale).round() as i32).max(top + 1),
    }
}

impl Player {
    pub fn open(
        window: &Window,
        request: &PlayRequest,
        item: &crate::jellyfin::Item,
        prefs: &crate::preferences::DesktopSettings,
        custom_mpv: &mpv_config::MpvConfig,
        #[cfg(target_os = "linux")] wake: async_channel::Sender<()>,
        #[cfg(target_os = "linux")] allow_direct: bool,
    ) -> Result<Self> {
        #[cfg(target_os = "windows")]
        let surface_rect = surface_rect(window);
        #[cfg(target_os = "windows")]
        let surface = Surface(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("RustyFin Player"),
                WS_CHILD
                    | WS_CLIPSIBLINGS
                    | WS_DISABLED
                    | if request.audio_only {
                        WINDOW_STYLE::default()
                    } else {
                        WS_VISIBLE
                    },
                surface_rect.left,
                surface_rect.top,
                surface_rect.right,
                surface_rect.bottom - surface_rect.top,
                Some(parent(window)?),
                None,
                None,
                None,
            )?
        });
        let seekable = request.seekable;
        let online = request.reporter.is_some();
        let endpoints = prefs
            .playback
            .audio_endpoint
            .as_ref()
            .map(|_| audio_devices().unwrap_or_default());
        let endpoint = prefs.playback.audio_endpoint.as_deref().filter(|id| {
            endpoints
                .iter()
                .flatten()
                .any(|(available, _)| available == id)
        });
        let buffer_seconds = prefs.playback.buffer(!seekable);
        #[cfg(target_os = "windows")]
        let (engine, label) = match &request.route {
            Route::Mpv
            | Route::MpvDolby
            | Route::MpvProfile7 { .. }
            | Route::DolbyHdr10Base
            | Route::FelHdr10
            | Route::MelHdr10
            | Route::ServerSdr
            | Route::Sdr { .. } => (
                Engine::Mpv(Box::new(mpv::Mpv::open(
                    surface.0,
                    request,
                    &prefs.video.mpv,
                    custom_mpv,
                    endpoint,
                    buffer_seconds,
                )?)),
                match request.route {
                    Route::Mpv => "mpv",
                    Route::MpvDolby => "mpv · Dolby Vision rendering",
                    Route::MpvProfile7 { .. } => "mpv · Profile 7 rendering",
                    Route::Sdr { .. } if request.route.hdr10_base_layer() => {
                        "mpv · HDR10 base layer · SDR tone mapping"
                    }
                    Route::Sdr { .. } => "mpv · SDR tone mapping",
                    Route::ServerSdr => "mpv · Jellyfin SDR transcode",
                    _ => "mpv · HDR10 base layer",
                }
                .into(),
            ),
            Route::Profile7 => {
                anyhow::bail!("The Profile 7 source still needs enhancement-layer inspection.")
            }
            Route::Dolby(_) | Route::Mel81 => {
                let native = native::Native::open(surface.0, request, buffer_seconds, endpoint)?;
                let label = native.label();
                (Engine::Native(native), label)
            }
        };
        #[cfg(target_os = "windows")]
        let transport =
            transport::Transport::new(parent(window)?, item, request.audio_only, seekable)
                .map_err(|e| eprintln!("Windows media controls unavailable: {e:#}"))
                .ok();
        #[cfg(target_os = "linux")]
        let (engine, label, transport, route_notice) = {
            let mpv = mpv::Mpv::open(
                window,
                allow_direct,
                request,
                &prefs.video.mpv,
                custom_mpv,
                endpoint,
                buffer_seconds,
                wake,
            )?;
            let label = mpv.renderer_label();
            let route_notice = mpv.route_notice(request);
            (Engine::Mpv(Box::new(mpv)), label, None, route_notice)
        };
        let mut performance = performance::Performance::default();
        performance.set_enabled(prefs.playback.performance_overlay);
        Ok(Self {
            #[cfg(target_os = "linux")]
            render_wake_task: None,
            transport,
            #[cfg(target_os = "windows")]
            refresh: request
                .frame_rate
                .filter(|_| prefs.video.match_refresh && !request.audio_only)
                .map(refresh::RefreshMatch::new),
            engine,
            #[cfg(target_os = "windows")]
            surface,
            label,
            opening_request: request.clone(),
            #[cfg(windows)]
            route_notice: request.startup_notice(),
            #[cfg(target_os = "linux")]
            route_notice,
            #[cfg(target_os = "linux")]
            frame_error: None,
            #[cfg(target_os = "linux")]
            last_video_frame: None,
            local_file: !online,
            buffered_local_file: !online && buffer_seconds.is_none(),
            performance,
            #[cfg(target_os = "windows")]
            surface_rect,
            reports: SessionReports::new(request.reporter.clone()),
            status: Status {
                position: request.resume,
                ..Default::default()
            },
            opened: Instant::now(),
            last_pointer: window.mouse_position(),
            controls: ControlsVisibility {
                #[cfg(target_os = "linux")]
                pinned: false,
                last_activity: Instant::now(),
                fade_start: None,
                reveal: None,
                visible: 1.,
            },
            keyboard_controls: false,
            audio_only: request.audio_only,
            seekable,
            panel_open: false,
            caption_height: 0.,
            subtitle_position: 100,
            pcm_volume: None,
        })
    }

    #[cfg(target_os = "linux")]
    pub fn render_update(&mut self) -> bool {
        let Engine::Mpv(mpv) = &mut self.engine;
        mpv.render_update()
    }

    #[cfg(target_os = "linux")]
    pub(super) fn uses_direct_wayland(&self) -> bool {
        let Engine::Mpv(mpv) = &self.engine;

        mpv.uses_direct_wayland()
    }

    #[cfg(target_os = "linux")]
    pub(super) fn direct_picture(&self) -> bool {
        let Engine::Mpv(mpv) = &self.engine;

        self.status.video_presented && mpv.direct_picture()
    }

    #[cfg(target_os = "linux")]
    pub(super) fn direct_layout(&self) -> Option<gpui::Canvas<()>> {
        let Engine::Mpv(mpv) = &self.engine;

        mpv.direct_layout()
    }

    #[cfg(target_os = "linux")]
    pub fn video_frame(&mut self, window: &Window) -> Option<std::sync::Arc<gpui::RenderImage>> {
        if self.audio_only || self.frame_error.is_some() {
            return None;
        }
        let size = window.viewport_size();
        let scale = window.scale_factor();
        let width = (f32::from(size.width) * scale).round().max(1.) as u32;
        let height = (f32::from(size.height - crate::ui::titlebar::height(window)) * scale)
            .round()
            .max(1.) as u32;
        let Engine::Mpv(mpv) = &mut self.engine;
        match mpv.frame(width, height) {
            Ok(frame) => frame.map(|frame| {
                self.last_video_frame = Some(Instant::now());
                std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(frame)]))
            }),
            Err(error) => {
                self.frame_error = Some(error);
                None
            }
        }
    }

    pub fn wake_controls(&mut self) {
        self.controls.wake(Instant::now());
    }

    pub fn use_keyboard_controls(&mut self) {
        self.keyboard_controls = true;
        self.wake_controls();
    }

    pub fn use_pointer_controls(&mut self) {
        self.keyboard_controls = false;
        self.wake_controls();
    }

    pub(crate) fn compositor_manages_video_colour(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            let Engine::Mpv(mpv) = &self.engine;
            mpv.raw_wayland_output()
        }
        #[cfg(windows)]
        {
            false
        }
    }

    pub(crate) fn native_dolby(&self) -> bool {
        #[cfg(windows)]
        return matches!(&self.engine, Engine::Native(_));
        #[cfg(target_os = "linux")]
        false
    }

    pub fn keyboard_controls(&self) -> bool {
        self.keyboard_controls
    }

    pub fn pointer_moved(&mut self, pointer: gpui::Point<gpui::Pixels>, window: &Window) -> bool {
        if self.last_pointer == pointer {
            return false;
        }
        self.last_pointer = pointer;
        if pointer.y < crate::ui::titlebar::height(window)
            || !gpui::Bounds::new(Default::default(), window.viewport_size()).contains(&pointer)
        {
            return false;
        }
        let repaint =
            self.keyboard_controls || self.controls.last_activity.elapsed() >= CONTROLS_IDLE;
        self.use_pointer_controls();
        repaint
    }

    #[cfg(target_os = "linux")]
    pub fn dock_visible(&self) -> bool {
        self.controls.visible > 0.
    }

    #[cfg(target_os = "linux")]
    pub fn dock_transition_due(&self, now: Instant) -> bool {
        (!self.dock_visible() && self.controls.reveal.is_some())
            || (self.dock_visible()
                && !self.controls.pinned
                && self.controls.fade_start.is_none()
                && now.saturating_duration_since(self.controls.last_activity) >= CONTROLS_IDLE)
    }

    pub fn controls_opacity(&mut self, interacting: bool, animate: bool, window: &Window) -> f32 {
        let pinned = interacting
            || self.panel_open
            || self.audio_only
            || self.status.paused
            || !self.status.ready
            || !self.status.video_presented;
        let opacity = self.controls.opacity(Instant::now(), pinned, animate);
        if (self.controls.fade_start.is_some() || self.controls.reveal.is_some()) && opacity > 0. {
            window.request_animation_frame();
        }
        opacity
    }

    pub fn poll(&mut self, window: &Window, defer_reports: bool) -> Result<()> {
        #[cfg(target_os = "linux")]
        if let Some(error) = self.frame_error.take() {
            return Err(error);
        }
        self.pointer_moved(window.mouse_position(), window);
        #[cfg(target_os = "windows")]
        {
            if let Some(refresh) = &mut self.refresh {
                refresh.update(self.surface.0, window.is_fullscreen());
            }
            let rect = surface_rect(window);
            if self.surface_rect != rect {
                unsafe {
                    SetWindowPos(
                        self.surface.0,
                        None,
                        rect.left,
                        rect.top,
                        rect.right,
                        rect.bottom - rect.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    )?;
                }
                if let Engine::Native(p) = &self.engine
                    && self.status.ready
                {
                    p.resize()?;
                }
                self.surface_rect = rect;
            }
        }
        let mut s = match &mut self.engine {
            Engine::Mpv(p) => {
                #[cfg(windows)]
                p.update_hdr_display(self.surface.0);
                let status =
                    p.poll((self.panel_open || self.performance.enabled) && !self.audio_only)?;
                if self.performance.enabled && status.ready && !status.ended {
                    p.probe_performance();
                }
                status
            }
            #[cfg(target_os = "windows")]
            Engine::Native(p) => {
                let status = p.poll()?;
                self.label = p.label();
                status
            }
        };
        if self.buffered_local_file && s.duration.is_finite() && s.duration > 0. {
            s.buffered_end = s.duration;
            s.buffered_ranges = [(0., s.duration)].into();
        }
        let startup_timeout = Duration::from_secs(
            if matches!(&self.engine, Engine::Mpv(p) if !p.route_notice_ready()) {
                15
            } else {
                40
            },
        );
        if !s.ready && self.opened.elapsed() >= startup_timeout {
            let error = anyhow::anyhow!("Timed out opening the video source.");
            #[cfg(target_os = "linux")]
            if self.uses_direct_wayland() && !self.direct_picture() {
                return Err(DirectWaylandFailure(error).into());
            }
            return Err(error);
        }
        let pcm = match &self.engine {
            Engine::Mpv(p) => s.ready && p.has_pcm_output(),
            #[cfg(target_os = "windows")]
            Engine::Native(p) => s.ready && p.has_pcm_output(),
        };
        self.pcm_volume = pcm.then_some(self.pcm_volume.unwrap_or(1.));
        let last_position = self.status.position;
        self.status = s;
        if self.performance.due() {
            #[cfg(target_os = "windows")]
            {
                let native = match &self.engine {
                    #[cfg(target_os = "windows")]
                    Engine::Native(p) => Some(p),
                    Engine::Mpv(_) => None,
                };
                self.performance.sample(self.surface.0, native);
            }
            #[cfg(target_os = "linux")]
            self.performance.sample();
        }
        if self.status.ended && self.status.position <= 0.0 {
            self.status.position = last_position;
        }
        if self.status.ready {
            self.opening_request
                .resume_checkpoint
                .observe(self.status.position);
        }
        if !defer_reports {
            self.report_status();
        }
        Ok(())
    }

    pub(crate) fn report_status(&mut self) {
        let position = self.checkpoint_position();
        if let Some(report) = self.reports.observe(
            self.status.ready,
            position,
            self.status.paused,
            Instant::now(),
        ) {
            self.send(report);
        }
    }

    pub(crate) fn take_reports(&mut self) -> SessionReports {
        std::mem::replace(&mut self.reports, SessionReports::new(None))
    }

    pub(crate) fn restore_reports(&mut self, reports: SessionReports) {
        self.reports = reports;
    }

    fn send(&self, report: PendingReport) {
        submit_report(report);
    }

    pub fn checkpoint_position(&self) -> f64 {
        self.opening_request
            .resume_checkpoint
            .position(self.status.position)
    }

    pub fn clear_resume_checkpoint(&mut self) {
        self.opening_request.resume_checkpoint = Default::default();
    }

    pub fn resume_state(&self) -> rustyfin_core::session::ResumeState {
        rustyfin_core::session::ResumeState::capture(
            self.seekable,
            self.status.position,
            self.status.paused,
        )
    }

    pub fn set_volume(&mut self, volume: f64) -> Result<()> {
        if self.pcm_volume.is_some() {
            let volume = rustyfin_core::session::playback_volume(volume)?;
            match &self.engine {
                Engine::Mpv(p) => p.set_volume(volume)?,
                #[cfg(target_os = "windows")]
                Engine::Native(p) => p.set_volume(volume)?,
            }
            self.pcm_volume = Some(volume);
        }
        Ok(())
    }

    /// Both dimensions are logical pixels in the video surface, so display scaling cancels.
    pub fn position_subtitles(&mut self, clearance: f32, height: f32) {
        if self.audio_only || height <= 0. {
            return;
        }
        let position = (100. * (1. - clearance / height)).clamp(0., 100.).floor() as u8;
        if position != self.subtitle_position
            && let Engine::Mpv(mpv) = &self.engine
            && mpv
                .set_numeric(NumericProperty::SubtitlePosition, position.into())
                .is_ok()
        {
            self.subtitle_position = position;
        }
    }

    pub fn subtitle_style(&self, size: u16, opacity: Option<u8>) -> Result<()> {
        rustyfin_core::session::SubtitleAdjustment { size, opacity }.validate()?;
        if let Engine::Mpv(p) = &self.engine {
            p.adjust_subtitle_style(size, opacity)?;
        }
        Ok(())
    }

    pub fn subtitle_delay(&self, milliseconds: i32) -> Result<()> {
        if let Engine::Mpv(p) = &self.engine {
            p.set_numeric(
                NumericProperty::SubtitleDelay,
                rustyfin_core::session::delay_seconds(milliseconds),
            )?;
        }
        Ok(())
    }

    pub fn audio_output(&self) -> Option<String> {
        match &self.engine {
            #[cfg(target_os = "windows")]
            Engine::Native(p) => p.audio_output(),
            Engine::Mpv(p) => p.audio_output(),
        }
    }

    pub fn metric(&self, metric: Metric) -> Option<&str> {
        match &self.engine {
            Engine::Mpv(p) => p.metric(metric),
            #[cfg(target_os = "windows")]
            Engine::Native(_) => None,
        }
    }

    pub fn native_bitstream(&self) -> bool {
        #[cfg(target_os = "windows")]
        return matches!(&self.engine, Engine::Native(n) if n.bitstreaming());
        #[cfg(target_os = "linux")]
        false
    }
    pub fn switch_mpv_device(&self, id: Option<&str>) -> Result<bool> {
        if let Engine::Mpv(engine) = &self.engine {
            engine.audio_device(id)?;
            return Ok(true);
        }
        Ok(false)
    }
    pub fn select_mpv_audio(&mut self, index: i32) -> Result<()> {
        match &self.engine {
            Engine::Mpv(player) => player.select_audio(index)?,
            #[cfg(windows)]
            Engine::Native(_) => {
                anyhow::bail!("Audio changes on this renderer require reopening the file.")
            }
        }
        self.opening_request.audio_index = Some(index);
        Ok(())
    }

    pub fn select_mpv_subtitle(&mut self, index: Option<i32>) -> Result<()> {
        match &self.engine {
            Engine::Mpv(player) => player.select_subtitle(index)?,
            #[cfg(windows)]
            Engine::Native(_) => anyhow::bail!("This renderer uses native subtitles."),
        }
        self.opening_request.subtitle_index = index;
        self.opening_request.subtitle_track = index
            .and_then(|index| self.opening_request.source.subtitle_track(index))
            .cloned();
        self.opening_request.external_subtitle = None;
        Ok(())
    }

    pub fn mpv(&self) -> bool {
        matches!(self.engine, Engine::Mpv(_))
    }

    pub fn silent_audio_output(&self) -> bool {
        matches!(&self.engine, Engine::Mpv(p) if p.silent_audio_output())
    }

    pub(crate) fn caption_source(&self) -> Option<&local::LocalSource> {
        match &self.engine {
            #[cfg(target_os = "windows")]
            Engine::Native(p) => p.local_source(),
            Engine::Mpv(_) => None,
        }
    }

    pub(crate) fn text_at(&self, index: i32, at: f64) -> String {
        self.caption_source()
            .map_or_else(String::new, |s| s.text_at(index, at))
    }
    pub fn scaling_quality(&self) -> Option<crate::preferences::ScalingQuality> {
        match &self.engine {
            Engine::Mpv(p) if !self.audio_only => Some(p.scaling),
            _ => None,
        }
    }
    pub fn shader(&self) -> Option<&Shader> {
        match &self.engine {
            Engine::Mpv(p) if !self.audio_only && p.supports_shaders() => Some(&p.shader),
            #[cfg(target_os = "linux")]
            Engine::Mpv(p) if p.uses_direct_wayland() => Some(&p.shader),
            _ => None,
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn can_reopen_on_wayland(
        &self,
        window: &gpui::Window,
        settings: &crate::preferences::MpvSettings,
        custom: &mpv_config::MpvConfig,
        shader: &Shader,
    ) -> bool {
        let Engine::Mpv(mpv) = &self.engine;
        mpv.can_reopen_on_wayland(window, &self.opening_request, settings, custom, shader)
    }

    pub fn shader_status(&self) -> Option<ShaderStatus> {
        match &self.engine {
            Engine::Mpv(p) if !self.audio_only && p.supports_shaders() => Some(p.shader_status),
            _ => None,
        }
    }
    pub fn shader_passes(&self) -> &[rustyfin_mpv::ShaderPass] {
        match &self.engine {
            Engine::Mpv(p) => p.shader_passes(),
            #[cfg(target_os = "windows")]
            Engine::Native(_) => &[],
        }
    }
    pub fn rtx_support(&self) -> Result<(), &'static str> {
        match &self.engine {
            Engine::Mpv(p) if !self.audio_only => p.rtx_support(),
            _ => Err("RTX Video Super Resolution requires mpv video playback."),
        }
    }
    #[cfg(windows)]
    pub fn hdr_switch(&self) -> Result<bool, &'static str> {
        match &self.engine {
            Engine::Mpv(p) => p.hdr_switch(),
            Engine::Native(_) => Err("RTX Video HDR requires mpv video playback."),
        }
    }

    #[cfg(windows)]
    pub fn toggle_rtx_hdr(&mut self) -> Result<()> {
        match &mut self.engine {
            Engine::Mpv(p) => p.toggle_hdr(self.surface.0),
            Engine::Native(_) => anyhow::bail!("RTX Video HDR requires mpv video playback."),
        }
    }

    pub fn set_shader(&mut self, shader: Shader) -> Result<()> {
        match &mut self.engine {
            Engine::Mpv(p) if !self.audio_only && !p.supports_shaders() => {
                anyhow::bail!("Shaders require a GPU video renderer.")
            }
            Engine::Mpv(p) if !self.audio_only => p.set_shader(shader),
            _ => anyhow::bail!("Shaders require mpv video playback."),
        }
    }
    pub fn take_playback_warning(&mut self) -> Option<String> {
        match &mut self.engine {
            Engine::Mpv(p) => p.track_warning.take().or_else(|| p.shader_error.take()),
            _ => None,
        }
    }
    pub fn opened_at(&self) -> Instant {
        self.opened
    }
    pub fn supports_speed(&self, rate: f64) -> bool {
        match &self.engine {
            #[cfg(target_os = "windows")]
            Engine::Native(p) => p.supports_speed(rate),
            Engine::Mpv(_) => true,
        }
    }
    pub fn speed(&self, rate: f64) -> Result<()> {
        let rate = rustyfin_core::session::playback_speed(rate)?;
        match &self.engine {
            Engine::Mpv(p) => p.set_numeric(NumericProperty::Speed, rate),
            #[cfg(target_os = "windows")]
            Engine::Native(p) => p.speed(rate),
        }
    }
    pub fn audio_delay(&self, milliseconds: i32) -> Result<()> {
        match &self.engine {
            Engine::Mpv(p) => p.set_numeric(
                NumericProperty::AudioDelay,
                rustyfin_core::session::delay_seconds(milliseconds),
            ),
            _ => anyhow::bail!("Audio offset requires mpv."),
        }
    }
    pub fn zoom(&self, scale: f64) -> Result<()> {
        let scale = rustyfin_core::session::playback_zoom(scale)?;
        match &self.engine {
            Engine::Mpv(p) => p.set_numeric(NumericProperty::VideoZoom, scale.log2()),
            _ => anyhow::bail!("Zoom requires mpv."),
        }
    }
    /// Reapply the saved choices when reopening. Commands unsupported by the
    /// new renderer leave the session values available for a later reopen.
    pub fn apply_adjustments(&self, values: rustyfin_core::session::PlaybackAdjustments) {
        let _ = self.speed(values.speed);
        let _ = self.zoom(values.zoom);
        let _ = self.audio_delay(values.audio_delay_ms);
        let _ = self.subtitle_delay(values.subtitle_delay_ms);
        let style = values.subtitles;
        let _ = self.subtitle_style(style.size, style.opacity);
    }

    pub fn toggle(&self) -> Result<()> {
        match &self.engine {
            Engine::Mpv(p) => p.toggle(),
            #[cfg(target_os = "windows")]
            Engine::Native(p) => p.toggle(),
        }
    }
    pub fn seek(&self, seconds: f64) -> Result<()> {
        if !self.seekable {
            return Ok(());
        }
        let seconds = rustyfin_core::session::seek_offset(seconds)?;
        match &self.engine {
            Engine::Mpv(p) => p.seek(seconds),
            #[cfg(target_os = "windows")]
            Engine::Native(p) => p.seek(seconds),
        }
    }

    pub fn seek_duration(&self) -> Option<f64> {
        let duration = self.status.duration;
        (self.seekable && duration.is_finite() && duration > 0.).then_some(duration)
    }

    pub fn seek_to(&self, seconds: f64) -> Result<()> {
        if !self.seekable {
            return Ok(());
        }
        let seconds = rustyfin_core::session::seek_position(seconds)?;
        let seconds = self.seek_duration().map_or(seconds, |end| seconds.min(end));
        match &self.engine {
            Engine::Mpv(p) => p.seek_to(seconds),
            #[cfg(target_os = "windows")]
            Engine::Native(p) => p.seek_to(seconds),
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        let position = self.checkpoint_position();
        if let Some(report) = self.reports.finish(position, self.status.paused) {
            self.send(report);
        }
    }
}

#[cfg(target_os = "windows")]
pub fn diagnostics(file: Option<std::ffi::OsString>, probe_output: bool, mel: bool) -> Result<()> {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result: Result<String> = (|| {
        let mf = native::Foundation::start()?;
        println!(
            "Media Foundation renderer profiles: {}",
            native::profiles(&mf)?.join(", ")
        );
        ensure!(
            !(probe_output || mel) || file.is_some(),
            "Pass a local Dolby Vision sample to this probe."
        );
        if let Some(file) = file {
            let window = Surface(unsafe {
                CreateWindowExW(
                    if probe_output {
                        WS_EX_NOACTIVATE | WS_EX_TOPMOST
                    } else {
                        WS_EX_NOACTIVATE
                    },
                    w!("STATIC"),
                    w!("RustyFin · Dolby Vision output test"),
                    if probe_output {
                        WS_POPUP | WS_VISIBLE
                    } else {
                        WS_POPUP
                    },
                    40,
                    40,
                    960,
                    540,
                    None,
                    None,
                    None,
                    None,
                )?
            });
            let found = native::inspect(window.0, std::path::Path::new(&file), probe_output, mel)?;
            println!(
                "Selected source renderer profiles: {}",
                if found.is_empty() {
                    "none".into()
                } else {
                    found.join(", ")
                }
            );
        }
        if mel && !probe_output {
            return Ok(String::from("MEL metadata probe complete."));
        }
        Ok(format!(
            "Primary display: {}.",
            display::check(HWND::default()).context("Primary display")?
        ))
    })();
    unsafe {
        RoUninitialize();
    }
    println!("{}", result?);
    Ok(())
}
