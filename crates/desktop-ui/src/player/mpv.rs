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
pub(crate) use video::NeedsSdrStream;

pub struct Mpv {
    // libmpv requires the render context to be freed before the client.
    #[cfg(target_os = "linux")]
    video: Option<video::Video>,
    #[cfg(target_os = "linux")]
    native_window: bool,
    client: Client,
}

impl std::ops::Deref for Mpv {
    type Target = Client;
    fn deref(&self) -> &Client {
        &self.client
    }
}
impl std::ops::DerefMut for Mpv {
    fn deref_mut(&mut self) -> &mut Client {
        &mut self.client
    }
}

impl Mpv {
    pub fn open(
        #[cfg(windows)] hwnd: windows::Win32::Foundation::HWND,
        #[cfg(target_os = "linux")] window: &gpui::Window,
        request: &PlayRequest,
        settings: &MpvSettings,
        endpoint: Option<&str>,
        buffer_seconds: Option<u32>,
        #[cfg(target_os = "linux")] wake: async_channel::Sender<()>,
    ) -> Result<Self> {
        let exe = std::env::current_exe()?;
        #[cfg(windows)]
        let path = ["libmpv-2.dll", "mpv-2.dll"].iter().map(|name| exe.with_file_name(name)).find(|p| p.is_file())
            .context("Place the x64 libmpv DLL beside rustyfin.exe. scripts/Get-Mpv.ps1 installs it for a debug build.")?;
        #[cfg(target_os = "linux")]
        let path = "libmpv.so.2";

        #[cfg(target_os = "linux")]
        let native_window = {
            use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            !request.audio_only
                && window
                    .display_handle()
                    .is_ok_and(|handle| matches!(handle.as_raw(), RawDisplayHandle::Wayland(_)))
        };
        #[cfg(windows)]
        let renderer_options = windows_options(request, hwnd);
        #[cfg(target_os = "linux")]
        let mut renderer_options = if native_window {
            [
                ("vo", "gpu-next"),
                ("gpu-context", "wayland"),
                // Prefer zero-copy decoding on the GPU that owns the Wayland output.
                // The shared mpv wrapper still forbids software-video fallback.
                ("hwdec", "auto-safe"),
                ("dither-depth", "8"),
                ("audio-fallback-to-null", "yes"),
                ("input-vo-keyboard", "yes"),
                ("osc", "yes"),
                ("idle", "yes"),
                ("drag-and-drop", "no"),
                ("autofit-larger", "90%"),
                (
                    "fullscreen",
                    if window.is_fullscreen() { "yes" } else { "no" },
                ),
            ]
            .into_iter()
            .map(|(key, value)| (key.into(), value.into()))
            .collect()
        } else if request.audio_only {
            vec![("vo".into(), "null".into())]
        } else {
            vec![
                ("vo".into(), "libmpv".into()),
                // The embedded surface accepts CPU frames without native decoder interop.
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
        let (settings, allow_passthrough) = {
            let mut settings = settings.clone();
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
            (settings, request.allow_passthrough && !stereo)
        };
        #[cfg(target_os = "linux")]
        let settings = &settings;
        #[cfg(windows)]
        let allow_passthrough = request.allow_passthrough;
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
        let mut client = unsafe {
            Client::initialize_hardware_video(
                libloading::Library::new(path).context("Opening libmpv")?,
                &request.original,
                settings,
                output,
            )?
        };
        #[cfg(target_os = "linux")]
        if native_window {
            client.enable_native_window(request.start_paused)?;
        }
        #[cfg(target_os = "linux")]
        let video = if native_window || request.audio_only {
            None
        } else {
            let (ctx, lib) = client.render_context_inputs();
            Some(video::Video::new(ctx, lib, wake, dolby_rendering(request))?)
        };
        #[cfg(windows)]
        client.load()?;
        #[cfg(target_os = "linux")]
        client.load_with_shader_support(
            native_window || video.as_ref().is_some_and(video::Video::supports_shaders),
        )?;
        Ok(Self {
            #[cfg(target_os = "linux")]
            video,
            #[cfg(target_os = "linux")]
            native_window,
            client,
        })
    }
    pub fn audio_device(&self, id: Option<&str>) -> Result<()> {
        self.client.audio_device(&super::endpoints::mpv_name(id))
    }
    #[cfg(target_os = "linux")]
    pub fn renderer_label(&self) -> String {
        if self.native_window {
            "mpv · native Wayland · gpu-next".into()
        } else {
            self.video
                .as_ref()
                .map_or_else(|| "mpv".into(), video::Video::label)
        }
    }
    #[cfg(target_os = "linux")]
    pub fn route_notice(&self, request: &PlayRequest) -> Option<&'static str> {
        if !self.native_window
            && dolby_rendering(request) == video::DolbyRendering::CompatibleBase
            && self
                .video
                .as_ref()
                .is_some_and(|video| !video.reshapes_dolby())
        {
            return Some("Dolby Vision · Playing the compatible base layer in SDR");
        }
        request.route.startup_notice()
    }
    pub fn supports_shaders(&self) -> bool {
        #[cfg(windows)]
        {
            true
        }
        #[cfg(target_os = "linux")]
        {
            self.native_window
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
        self.video.as_mut().is_some_and(video::Video::render_update)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn mpv_owns_presentation(&self) -> bool {
        self.native_window
    }
}

#[cfg(target_os = "linux")]
fn dolby_rendering(request: &PlayRequest) -> video::DolbyRendering {
    use crate::jellyfin::hdr::VideoFacts;
    use video::DolbyRendering;
    if request.audio_only || request.server_tone_mapped() {
        return DolbyRendering::None;
    }
    let mut result = DolbyRendering::None;
    for stream in request.source.media_streams.iter().flatten() {
        if let Some(dolby) = VideoFacts::from_streams(std::slice::from_ref(stream)).dolby {
            if !dolby.has_standard_base_layer() {
                return DolbyRendering::RequiresReshaping;
            }
            result = DolbyRendering::CompatibleBase;
        }
    }
    result
}

#[cfg(windows)]
fn windows_options(
    request: &PlayRequest,
    hwnd: windows::Win32::Foundation::HWND,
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
            if base || sdr { "yes" } else { "auto" },
        );
        set("target-contrast", "inf");
        set("tone-mapping", "auto");
        set("hdr-compute-peak", "auto");
        if base {
            set("vf", "format=dolbyvision=no:enhancement-layer=no");
            if request.route != Route::MelHdr10 {
                set("lavfi-complex", "[vid1]null[vo]");
            }
        }
        if sdr {
            set("target-colorspace-hint-mode", "target");
            set("target-trc", "srgb");
            set("target-prim", "bt.709");
            set("target-gamut", "bt.709");
            set("d3d11-output-csp", "srgb");
        } else if base {
            set("target-colorspace-hint-mode", "source");
        }
    }
    options
}
