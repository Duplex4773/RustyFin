use super::mpv_config::MpvConfig;
#[cfg(windows)]
use super::mpv_config::value;
use crate::jellyfin::PlayRequest;
#[cfg(target_os = "linux")]
use crate::preferences::Channels;
use crate::preferences::MpvSettings;
use anyhow::{Context, Result};
pub use rustyfin_mpv::{Metric, ShaderStatus};
use rustyfin_mpv::{Mpv as Client, OutputOptions};

#[cfg(target_os = "linux")]
#[path = "../platform/linux/video.rs"]
mod video;
#[cfg(target_os = "linux")]
use video::direct_wayland::DirectWayland;
#[cfg(target_os = "linux")]
pub(crate) use video::{
    NeedsSdrStream,
    direct_wayland::{DirectWaylandFailure, wait_for_retirement},
};

pub struct Mpv {
    // libmpv requires the render context to be freed before the client.
    #[cfg(target_os = "linux")]
    video: Option<video::Video>,
    client: Option<Client>,
    #[cfg(windows)]
    hdr_display: Option<super::display::PlaybackHdrDisplay>,
    #[cfg(windows)]
    hdr_requested: bool,
    #[cfg(target_os = "linux")]
    direct: Option<DirectWayland>,
    #[cfg(target_os = "linux")]
    wayland_shaders: bool,
}

impl std::ops::Deref for Mpv {
    type Target = Client;
    fn deref(&self) -> &Client {
        self.client.as_ref().expect("live libmpv client")
    }
}
impl std::ops::DerefMut for Mpv {
    fn deref_mut(&mut self) -> &mut Client {
        self.client.as_mut().expect("live libmpv client")
    }
}

#[cfg(target_os = "linux")]
impl Drop for Mpv {
    fn drop(&mut self) {
        if let Some(host) = self.direct.take() {
            let client = self.client.take().expect("live hosted libmpv client");
            let lease = client.render_lease();
            drop(client);
            host.retire(lease);
        }
    }
}

impl Mpv {
    pub fn open(
        #[cfg(windows)] hwnd: windows::Win32::Foundation::HWND,
        #[cfg(target_os = "linux")] window: &gpui::Window,
        #[cfg(target_os = "linux")] allow_direct: bool,
        request: &PlayRequest,
        settings: &MpvSettings,
        custom: &MpvConfig,
        endpoint: Option<&str>,
        buffer_seconds: Option<u32>,
        #[cfg(target_os = "linux")] wake: async_channel::Sender<()>,
    ) -> Result<Self> {
        let exe = std::env::current_exe()?;
        #[cfg(windows)]
        let path = ["libmpv-2.dll", "mpv-2.dll"].iter().map(|name| exe.with_file_name(name)).find(|p| p.is_file())
            .context("Place the x64 libmpv DLL beside rustyfin.exe. scripts/Get-Mpv.ps1 installs it for a debug build.")?;

        let overrides = if request.audio_only {
            Vec::new()
        } else {
            custom.options()?
        };
        #[cfg(windows)]
        let display_sync = value(&overrides, "video-sync").unwrap_or_default();
        #[cfg(windows)]
        let resamples_audio =
            display_sync.starts_with("display-resample") || display_sync == "display-tempo";
        let mut settings = settings.clone();
        if overrides.iter().any(|(key, _)| {
            matches!(
                key.as_str(),
                "scale"
                    | "cscale"
                    | "dscale"
                    | "scale-antiring"
                    | "cscale-antiring"
                    | "dscale-antiring"
            )
        }) {
            settings.scaling = crate::preferences::ScalingQuality::Standard;
        }
        #[cfg(windows)]
        let eligible_hdr = !request.audio_only
            && request.route == crate::jellyfin::Route::Mpv
            && request
                .source
                .media_streams
                .iter()
                .flatten()
                .find(|stream| stream.kind == "Video" && !stream.is_attached_pic)
                .and_then(|stream| stream.range())
                .as_deref()
                == Some("SDR");
        #[cfg(windows)]
        let mut renderer_options = windows_options(request, hwnd, eligible_hdr);
        #[cfg(target_os = "linux")]
        let mut renderer_options = if request.audio_only {
            vec![("vo".into(), "null".into())]
        } else {
            vec![
                ("vo".into(), "libmpv".into()),
                // Copy-back also works with the software renderer and other GL vendors.
                ("hwdec".into(), "auto-copy".into()),
                ("dither-depth".into(), "8".into()),
                ("audio-fallback-to-null".into(), "yes".into()),
                // Keep codec buffers independent of the advanced render thread.
                ("vd-lavc-dr".into(), "no".into()),
            ]
        };
        #[cfg(target_os = "linux")]
        if matches!(request.route, crate::jellyfin::Route::Sdr { .. }) {
            renderer_options.extend([
                ("target-trc".into(), "srgb".into()),
                ("target-prim".into(), "bt.709".into()),
            ]);
        }
        #[cfg(target_os = "linux")]
        let allow_passthrough = {
            let stereo = settings.channels == Channels::Stereo;
            if stereo {
                // Keep the native channel layout until mpv's output mixer can downmix it.
                renderer_options.extend([
                    ("ad-lavc-downmix".into(), "no".into()),
                    ("audio-normalize-downmix".into(), "yes".into()),
                ]);
                if settings.center {
                    renderer_options
                        .push(("audio-swresample-o".into(), "center_mix_level=1".into()));
                    settings.center = false;
                }
            }
            request.allow_passthrough && !stereo
        };
        #[cfg(windows)]
        let allow_passthrough = request.allow_passthrough && !resamples_audio;
        #[cfg(windows)]
        let library = unsafe { libloading::Library::new(path) }.context("Opening libmpv")?;
        #[cfg(target_os = "linux")]
        let (library, direct, wayland_shaders) = {
            let library = open_linux_library(&exe)?;
            let presenter = std::env::var("RUSTYFIN_PRESENTER");
            let shader_enabled = settings.shader != crate::preferences::Shader::Off;
            let shader_device =
                hosted_shader_device(&library, presenter.as_deref(), &settings.shader);
            let direct = if allow_direct
                && can_host_wayland(
                    request,
                    &settings,
                    presenter.as_deref(),
                    overrides.is_empty(),
                )
                && (!shader_enabled || shader_device.is_some())
            {
                DirectWayland::new(window, &library, wake.clone()).map_err(DirectWaylandFailure)?
            } else {
                None
            };
            let wayland_shaders = direct.is_some() && shader_enabled;
            if direct.is_some() {
                if let Some(device) = shader_device {
                    let hwdec = match device {
                        HostedShaderDevice::Automatic => {
                            renderer_options
                                .push(("rustyfin-wayland-auto-device".into(), "yes".into()));
                            "nvdec"
                        }
                        HostedShaderDevice::Nvdec => "nvdec",
                        HostedShaderDevice::Vaapi => "vaapi",
                    };
                    renderer_options.extend([
                        ("vo".into(), "gpu-next".into()),
                        ("hwdec".into(), hwdec.into()),
                        ("profile".into(), "fast".into()),
                        ("cscale".into(), "bilinear".into()),
                        ("gamut-mapping-mode".into(), "clip".into()),
                        ("gpu-context".into(), "wayland".into()),
                        ("gpu-api".into(), "opengl".into()),
                        ("target-colorspace-hint".into(), "no".into()),
                    ]);
                    if dolby_rendering(request) == video::DolbyRendering::CompatibleBase {
                        renderer_options.push((
                            "vf".into(),
                            "format=dolbyvision=no:enhancement-layer=no".into(),
                        ));
                    }
                } else {
                    renderer_options.extend([
                        ("vo".into(), "dmabuf-wayland".into()),
                        ("hwdec".into(), "vaapi".into()),
                    ]);
                }
                if request.frame_rate.is_some_and(|fps| fps >= 50.0) {
                    renderer_options.extend([
                        ("video-sync".into(), "display-resample".into()),
                        ("video-sync-max-audio-change".into(), "1".into()),
                    ]);
                }
            }
            (library, direct, wayland_shaders)
        };
        renderer_options.extend(overrides);
        let output = OutputOptions {
            renderer_options,
            shader_directory: exe.with_file_name("shaders"),
            audio_device: super::endpoints::mpv_name(endpoint),
            buffer_seconds,
            allow_passthrough,
            start_paused: request.start_paused,
            subtitle_size: request.subtitle_size,
            profile7_fel: request.route.mpv_profile7(),
        };
        // The native host owns the window and loads its trusted libmpv distribution.
        let client = unsafe {
            Client::initialize_hardware_video(library, &request.original, &settings, output)
        };
        #[cfg(target_os = "linux")]
        let client = if direct.is_some() {
            client.map_err(DirectWaylandFailure)?
        } else {
            client?
        };
        #[cfg(windows)]
        let client = client?;
        #[cfg(target_os = "linux")]
        if let Some(host) = &direct {
            host.bind(&client).map_err(DirectWaylandFailure)?;
        }
        #[cfg(target_os = "linux")]
        let video = if request.audio_only || direct.is_some() {
            None
        } else {
            let (ctx, lib) = client.render_context_inputs();
            Some(video::Video::new(ctx, lib, wake, dolby_rendering(request))?)
        };
        let mut player = Self {
            #[cfg(target_os = "linux")]
            video,
            client: Some(client),
            #[cfg(windows)]
            hdr_display: eligible_hdr.then(Default::default),
            #[cfg(windows)]
            hdr_requested: eligible_hdr && settings.rtx_video_hdr,
            #[cfg(target_os = "linux")]
            direct,
            #[cfg(target_os = "linux")]
            wayland_shaders,
        };
        #[cfg(windows)]
        player.load()?;
        #[cfg(target_os = "linux")]
        {
            if player
                .video
                .as_ref()
                .is_some_and(video::Video::prefers_direct_nvdec)
            {
                player.prefer_direct_nvdec()?;
            }
            let shaders = player.supports_shaders();
            let loaded = player.load_with_shader_support(shaders);
            if player.uses_direct_wayland() {
                loaded.map_err(DirectWaylandFailure)?;
            } else {
                loaded?;
            }
        }
        Ok(player)
    }
    #[cfg(windows)]
    pub(super) fn update_hdr_display(&mut self, hwnd: windows::Win32::Foundation::HWND) {
        if let Some(display) = &mut self.hdr_display {
            let display_active = display.active(hwnd);
            let enable = self.hdr_requested && display_active;
            self.set_rtx_hdr_display(enable);
        }
    }

    #[cfg(windows)]
    pub(super) fn hdr_switch(&self) -> Result<bool, &'static str> {
        let display = self
            .hdr_display
            .as_ref()
            .ok_or("RTX Video HDR requires an SDR source playing directly through mpv.")?;
        if !display.hdr_active() {
            return Err("Turn on HDR on the playback display to use RTX Video HDR.");
        }
        self.rtx_hdr_support()?;
        Ok(self.hdr_requested)
    }

    #[cfg(windows)]
    pub(super) fn toggle_hdr(&mut self, hwnd: windows::Win32::Foundation::HWND) -> Result<()> {
        self.update_hdr_display(hwnd);
        self.hdr_requested = !self.hdr_switch().map_err(anyhow::Error::msg)?;
        self.update_hdr_display(hwnd);
        Ok(())
    }

    pub fn audio_device(&self, id: Option<&str>) -> Result<()> {
        Client::audio_device(self, &super::endpoints::mpv_name(id))
    }
    #[cfg(target_os = "linux")]
    pub fn renderer_label(&self) -> String {
        if self.wayland_shaders {
            return "mpv · Wayland DMA-BUF · GPU shaders".into();
        }
        if self.uses_direct_wayland() {
            return "mpv · dmabuf-wayland · direct decoder buffers".into();
        }
        self.video
            .as_ref()
            .map_or_else(|| "mpv".into(), video::Video::label)
    }
    #[cfg(target_os = "linux")]
    pub(super) fn raw_wayland_output(&self) -> bool {
        self.uses_direct_wayland() && !self.wayland_shaders
    }

    #[cfg(target_os = "linux")]
    pub fn route_notice(&self, request: &PlayRequest) -> Option<&'static str> {
        if self.wayland_shaders && matches!(request.route, crate::jellyfin::Route::Sdr { .. }) {
            return Some("Wayland GPU shaders · SDR output");
        }
        if self.uses_direct_wayland() && matches!(request.route, crate::jellyfin::Route::Sdr { .. })
        {
            return Some("Wayland is managing this video’s output colour");
        }
        if dolby_rendering(request).has_compatible_base()
            && self
                .video
                .as_ref()
                .is_some_and(|video| !video.reshapes_dolby())
        {
            return Some("Dolby Vision · Playing the compatible base layer in SDR");
        }
        request.startup_notice()
    }
    pub fn supports_shaders(&self) -> bool {
        #[cfg(windows)]
        return true;
        #[cfg(target_os = "linux")]
        {
            self.wayland_shaders
                || self
                    .video
                    .as_ref()
                    .is_some_and(video::Video::supports_shaders)
        }
    }
    #[cfg(target_os = "linux")]
    pub fn frame(&mut self, width: u32, height: u32) -> Result<Option<image::RgbaImage>> {
        match self.video.as_mut() {
            Some(video) => video.frame(width, height),
            None => Ok(None),
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn render_update(&mut self) -> bool {
        // The native VO wakes GPUI only when the first frame can be revealed
        // or when new geometry needs a commit of the parent surface.
        self.direct.is_some() || self.video.as_mut().is_some_and(video::Video::render_update)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn uses_direct_wayland(&self) -> bool {
        self.direct.is_some()
    }

    #[cfg(target_os = "linux")]
    pub(super) fn can_reopen_on_wayland(
        &self,
        window: &gpui::Window,
        request: &PlayRequest,
        settings: &MpvSettings,
        custom: &MpvConfig,
        shader: &crate::preferences::Shader,
    ) -> bool {
        use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

        let presenter = std::env::var("RUSTYFIN_PRESENTER");
        let (_, library) = self.render_context_inputs();
        matches!(
            window.display_handle().map(|handle| handle.as_raw()),
            Ok(RawDisplayHandle::Wayland(_))
        ) && has_mpv_interface(library, b"mpv_rustyfin_wayland_host_v2\0")
            && can_host_wayland(
                request,
                settings,
                presenter.as_deref(),
                custom.options().is_ok_and(|options| options.is_empty()),
            )
            && (shader == &crate::preferences::Shader::Off
                || hosted_shader_device(library, presenter.as_deref(), shader).is_some())
    }

    #[cfg(target_os = "linux")]
    pub(super) fn direct_picture(&self) -> bool {
        self.direct.as_ref().is_some_and(DirectWayland::visible)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn direct_layout(&self) -> Option<gpui::Canvas<()>> {
        self.direct.as_ref().map(DirectWayland::layout)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn poll(&mut self, inspect_shader: bool) -> Result<rustyfin_mpv::Status> {
        if let Some(host) = &self.direct {
            host.check_failure().map_err(DirectWaylandFailure)?;
        }
        let inspect_shader = inspect_shader && self.supports_shaders();
        let status = Client::poll(self, inspect_shader);
        let Some(host) = &self.direct else {
            return status;
        };
        host.check_failure().map_err(DirectWaylandFailure)?;
        match status {
            Ok(mut status) => {
                let submitted = host.visible();
                status.ready &= submitted;
                status.video_presented &= submitted;
                Ok(status)
            }
            Err(error)
                if error.is::<rustyfin_mpv::VideoDecoderUnavailable>()
                    || error.is::<rustyfin_mpv::HardwareVideoDecoderUnavailable>() =>
            {
                Err(DirectWaylandFailure(error).into())
            }
            Err(error) => Err(error),
        }
    }
}

#[cfg(target_os = "linux")]
fn can_host_wayland(
    request: &PlayRequest,
    settings: &MpvSettings,
    presenter: Result<&str, &std::env::VarError>,
    no_overrides: bool,
) -> bool {
    request.seekable
        && !request.audio_only
        && presenter != Ok("opengl")
        && settings.scaling == crate::preferences::ScalingQuality::Standard
        && no_overrides
        && dolby_rendering(request).can_present_raw()
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostedShaderDevice {
    Automatic,
    Nvdec,
    Vaapi,
}

#[cfg(target_os = "linux")]
fn select_hosted_shader_device(
    presenter: Result<&str, &std::env::VarError>,
    hwdec: Result<&str, &std::env::VarError>,
    supports_auto: bool,
) -> Option<HostedShaderDevice> {
    use std::env::VarError::NotPresent;
    match (presenter, hwdec) {
        (Ok("wayland-shaders"), Ok("nvdec")) | (Err(NotPresent), Ok("nvdec")) => {
            Some(HostedShaderDevice::Nvdec)
        }
        (Ok("wayland-shaders"), _) => Some(HostedShaderDevice::Vaapi),
        (Err(NotPresent), Err(NotPresent)) if supports_auto => Some(HostedShaderDevice::Automatic),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn has_mpv_interface(library: &libloading::Library, symbol: &[u8]) -> bool {
    // The caller supplies a known RustyFin export name. Only its presence matters here.
    unsafe { library.get::<*const std::ffi::c_void>(symbol).is_ok() }
}

#[cfg(target_os = "linux")]
fn hosted_shader_device(
    library: &libloading::Library,
    presenter: Result<&str, &std::env::VarError>,
    shader: &crate::preferences::Shader,
) -> Option<HostedShaderDevice> {
    use crate::preferences::Shader;
    if matches!(shader, Shader::Off | Shader::RtxVsr)
        || !has_mpv_interface(library, b"mpv_rustyfin_wayland_shader_v1\0")
    {
        return None;
    }
    let hwdec = std::env::var("RUSTYFIN_WAYLAND_SHADER_HWDEC");
    select_hosted_shader_device(
        presenter,
        hwdec.as_deref(),
        has_mpv_interface(library, b"mpv_rustyfin_wayland_shader_auto_v1\0"),
    )
}

#[cfg(all(target_os = "linux", test))]
#[test]
fn hosted_wayland_shader_selection_respects_explicit_configuration() {
    use HostedShaderDevice::{Automatic, Nvdec, Vaapi};
    use std::env::VarError;

    let unset = Err(&VarError::NotPresent);
    let invalid = VarError::NotUnicode("invalid".into());
    for (presenter, hwdec, supports_auto, expected) in [
        (unset, unset, true, Some(Automatic)),
        (unset, unset, false, None),
        (unset, Ok("nvdec"), false, Some(Nvdec)),
        (unset, Ok("vaapi"), true, None),
        (Ok("wayland-shaders"), unset, true, Some(Vaapi)),
        (Ok("wayland-shaders"), Ok("nvdec"), true, Some(Nvdec)),
        (Ok("opengl"), unset, true, None),
        (Ok("opengl"), Ok("nvdec"), true, None),
        (Ok(""), unset, true, None),
        (Err(&invalid), unset, true, None),
    ] {
        assert_eq!(
            select_hosted_shader_device(presenter, hwdec, supports_auto),
            expected
        );
    }
}

#[cfg(target_os = "linux")]
fn open_linux_library(exe: &std::path::Path) -> Result<libloading::Library> {
    let adjacent = exe.with_file_name("libmpv-rustyfin.so.2");
    let configured = std::env::var_os("RUSTYFIN_WAYLAND_MPV")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute());
    for path in configured.iter().chain(std::iter::once(&adjacent)) {
        if path.is_file() {
            if let Ok(library) = unsafe { libloading::Library::new(path) } {
                return Ok(library);
            }
            eprintln!("Could not open the RustyFin libmpv build. Trying the system library.");
        }
    }
    unsafe { libloading::Library::new("libmpv.so.2") }.context("Opening libmpv")
}

#[cfg(target_os = "linux")]
fn dolby_rendering(request: &PlayRequest) -> video::DolbyRendering {
    if request.audio_only || request.server_tone_mapped() {
        return video::DolbyRendering::None;
    }
    dolby_rendering_for_streams(request.source.media_streams.as_deref().unwrap_or_default())
}

#[cfg(target_os = "linux")]
fn dolby_rendering_for_streams(streams: &[crate::jellyfin::Stream]) -> video::DolbyRendering {
    use crate::jellyfin::hdr::VideoFacts;
    use video::DolbyRendering;

    let mut result = DolbyRendering::None;
    for stream in streams.iter().filter(|stream| !stream.is_attached_pic) {
        if let Some(dolby) = VideoFacts::from_streams(std::slice::from_ref(stream)).dolby {
            if !dolby.has_standard_base_layer() {
                return DolbyRendering::RequiresReshaping;
            }
            let hlg = match stream.dv_bl_signal_compatibility_id {
                Some(id) => id == 4,
                None => stream
                    .video_range_type
                    .as_deref()
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("DOVIWithHLG")),
            };
            if hlg && matches!(dolby.profile(), Some(8) | None) && dolby.metadata_valid() {
                result = DolbyRendering::HlgBasePrefersReshaping;
            } else if result == DolbyRendering::None {
                result = DolbyRendering::CompatibleBase;
            }
        }
    }
    result
}

#[cfg(all(test, target_os = "linux"))]
mod linux_dolby_tests {
    use super::{dolby_rendering_for_streams, video::DolbyRendering::*};

    #[test]
    fn keeps_hdr10_base_eligible_and_routes_profile_eight_hlg_for_reshaping() {
        for (profile, compatibility, kind, expected) in [
            (Option::None, Option::None, "HDR10", None),
            (Some(7), Some(6), "DOVIWithELHDR10", CompatibleBase),
            (Some(8), Some(1), "DOVIWithHDR10", CompatibleBase),
            (Some(8), Some(2), "DOVIWithSDR", CompatibleBase),
            (Some(8), Some(4), "DOVIWithHDR10", HlgBasePrefersReshaping),
            (
                Some(8),
                Option::None,
                "DOVIWithHLG",
                HlgBasePrefersReshaping,
            ),
            (Some(5), Some(0), "DOVI", RequiresReshaping),
            (Some(8), Option::None, "DOVI", RequiresReshaping),
        ] {
            let stream = serde_json::from_value(serde_json::json!({
                "Type": "Video",
                "Codec": "hevc",
                "VideoRangeType": kind,
                "DvProfile": profile,
                "DvBlSignalCompatibilityId": compatibility,
            }))
            .unwrap();
            let rendering = dolby_rendering_for_streams(&[stream]);
            assert_eq!(rendering, expected, "{profile:?} {compatibility:?}");
            assert_eq!(
                rendering.can_present_raw(),
                matches!(expected, None | CompatibleBase)
            );
        }
    }
}

#[cfg(windows)]
fn windows_options(
    request: &PlayRequest,
    hwnd: windows::Win32::Foundation::HWND,
    rtx_hdr: bool,
) -> Vec<(String, String)> {
    use crate::jellyfin::Route;
    let mut options = vec![("wid".into(), (hwnd.0 as usize).to_string())];
    let mut set = |key: &str, value: &str| options.push((key.into(), value.into()));
    set("hwdec", "auto-safe");
    set("vo", "gpu-next");
    set("ao", "wasapi");
    if !request.audio_only {
        if let Ok(path) = crate::preferences::shader_cache_path()
            && let Some(path) = path.to_str()
        {
            set("gpu-shader-cache-dir", &path.replace('\\', "/"));
        }
        let base = request.route.hdr10_base_layer();
        let sdr = matches!(request.route, Route::Sdr { .. });
        set("gpu-api", "auto");
        set("dither-depth", "auto");
        set("gpu-shader-cache", "yes");
        set(
            "target-colorspace-hint",
            if base || sdr || rtx_hdr {
                "yes"
            } else {
                "auto"
            },
        );
        set("target-contrast", "inf");
        set("tone-mapping", "auto");
        set("hdr-compute-peak", "auto");
        if base {
            // The format filter drops both RPU and EL. Keeping the normal video
            // chain lets mpv report the active hardware decoder during startup.
            set("vf", "format=dolbyvision=no:enhancement-layer=no");
        }
        if sdr {
            set("target-colorspace-hint-mode", "target");
            set("target-trc", "srgb");
            set("target-prim", "bt.709");
            set("target-gamut", "bt.709");
            set("d3d11-output-csp", "srgb");
        } else if base || rtx_hdr {
            set("target-colorspace-hint-mode", "source");
        }
    }
    options
}

#[cfg(all(windows, test))]
#[path = "../platform/windows/rtx_playback_test.rs"]
mod rtx_playback_test;

#[cfg(all(windows, test))]
#[path = "../platform/windows/dolby_display_test.rs"]
mod dolby_display_test;
