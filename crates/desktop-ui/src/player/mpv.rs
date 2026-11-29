use std::{
    env,
    ffi::{CStr, CString, c_char, c_int, c_void},
    io::Read,
    path::Path,
    ptr::{self, NonNull},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use libloading::Library;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HWND;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/video.rs"]
mod video;

use super::Status;
use crate::preferences::{Channels, MpvSettings, ScalingQuality, Shader, SubtitleStyle};

mod metrics;
mod rtx;
mod scaling;
pub use metrics::Metric;
use metrics::Metrics;
use rtx::RtxVsr;

type Handle = *mut c_void;
type SetOption = unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int;
type GetProperty = unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
type GetPropertyAsync = unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int;
type Command = unsafe extern "C" fn(Handle, *const *const c_char) -> c_int;
type SetProperty = unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
type RequestLog = unsafe extern "C" fn(Handle, *const c_char) -> c_int;

// Layouts and identifiers come from libmpv's public client API v2 (mpv/client.h).
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    reply: u64,
    data: *mut c_void,
}
impl Event {
    fn property_string(&self) -> Option<&CStr> {
        if self.error < 0 || self.data.is_null() {
            return None;
        }
        let property = unsafe { &*self.data.cast::<EventProperty>() };
        if property.format != FORMAT_STRING || property.data.is_null() {
            return None;
        }
        // mpv owns the string until the next mpv_wait_event call.
        let string = unsafe { *property.data.cast::<*const c_char>() };
        (!string.is_null()).then(|| unsafe { CStr::from_ptr(string) })
    }
}
#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
union NodeValue {
    string: *const c_char,
    list: *mut NodeList,
    integer: i64,
    double: f64,
}

#[repr(C)]
struct Node {
    value: NodeValue,
    format: c_int,
}

#[repr(C)]
struct NodeList {
    count: c_int,
    values: *mut Node,
    keys: *mut *mut c_char,
}

impl Node {
    // Node pointers and keys remain owned by libmpv until the root node is freed.
    unsafe fn field(&self, key: &[u8]) -> Option<&Node> {
        if self.format != FORMAT_NODE_MAP {
            return None;
        }
        unsafe {
            let map = self.value.list.as_ref()?;
            (0..map.count).find_map(|i| {
                let i = i as usize;
                (CStr::from_ptr(*map.keys.add(i)).to_bytes() == key).then(|| &*map.values.add(i))
            })
        }
    }

    fn number(&self) -> Option<f64> {
        let value = unsafe {
            match self.format {
                FORMAT_DOUBLE => self.value.double,
                FORMAT_INT64 => self.value.integer as f64,
                _ => return None,
            }
        };
        value.is_finite().then_some(value)
    }
}

#[repr(C)]
struct LogMessage {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
    log_level: c_int,
}

#[repr(C)]
struct EventProperty {
    name: *const c_char,
    format: c_int,
    data: *const c_void,
}

const FORMAT_STRING: c_int = 1;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;
const FORMAT_NODE: c_int = 6;
const FORMAT_NODE_ARRAY: c_int = 7;
const FORMAT_NODE_MAP: c_int = 8;
const SHADER_PROBE_REPLY: u64 = 1;
const FEL_PROBE_REPLY: u64 = 2;
const EVENT_PLAYBACK_RESTART: c_int = 21;

#[derive(Default)]
struct FelProbe {
    checking_since: Option<Instant>,
    last_request: Option<Instant>,
    pending: bool,
    confirmed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShaderStatus {
    Off,
    Checking,
    Running {
        passes: usize,
        milliseconds: Option<f64>,
    },
    BelowScale {
        scale: f64,
        required: f64,
    },
    NoPasses,
    Unavailable,
    Failed,
    RtxRunning {
        scale: f64,
        driver_accepted: bool,
    },
    RtxAtUhd,
    RtxUnavailable(&'static str),
}

#[derive(serde::Deserialize)]
struct RenderPasses<'a> {
    #[serde(borrow)]
    fresh: Vec<RenderPass<'a>>,
    #[serde(borrow)]
    redraw: Vec<RenderPass<'a>>,
}

#[derive(serde::Deserialize)]
struct RenderPass<'a> {
    desc: std::borrow::Cow<'a, str>,
    last: u64,
}

impl RenderPasses<'_> {
    fn has_enhancement_layer(&self) -> bool {
        self.fresh.iter().chain(&self.redraw).any(|pass| {
            pass.desc
                .split(", ")
                .any(|stage| stage == "enhancement layer")
        })
    }

    fn shader_status(&self, shader: &Shader, names: &[String]) -> Option<ShaderStatus> {
        for passes in [&self.fresh, &self.redraw] {
            // The 16-feature FSRCNNX shader shares many descriptions with the
            // 8-feature variant. Ignore the previous preset's cached frame.
            if matches!(shader, Shader::Fsrcnnx8 | Shader::Fsrcnnx16)
                && passes.iter().any(|p| p.desc == "feature map 3")
                    != (*shader == Shader::Fsrcnnx16)
            {
                continue;
            }
            let mut count = 0;
            let mut nanoseconds = 0f64;
            let mut has_timings = true;
            for pass in passes {
                if names.iter().any(|name| pass.desc == name.as_str()) {
                    count += 1;
                    nanoseconds += pass.last as f64;
                    has_timings &= pass.last > 0;
                }
            }
            if count > 0 {
                return Some(ShaderStatus::Running {
                    passes: count,
                    milliseconds: has_timings.then_some(nanoseconds / 1_000_000.),
                });
            }
        }
        None
    }
}

fn shader_pass_names(path: &Path) -> Result<Vec<String>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 32 * 1024 * 1024,
        "The shader file exceeds 32 MB."
    );
    Ok(bytes
        .split(|&byte| byte == b'\n')
        .filter_map(|line| line.strip_prefix(b"//!DESC"))
        .map(|name| String::from_utf8_lossy(name).trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect())
}

fn minimum_scale(shader: &Shader) -> Option<f64> {
    Some(match shader {
        Shader::Fsrcnnx8
        | Shader::Fsrcnnx16
        | Shader::ArtCnn16
        | Shader::ArtCnn32
        | Shader::ArtCnn16Ds => 1.3,
        Shader::Anime4k => 1.2,
        Shader::RavuLite | Shader::Nnedi3 => 1. / 0.707106,
        Shader::RavuZoom | Shader::SsimSuperRes => 1.,
        _ => return None,
    })
}

pub struct Mpv {
    handle: NonNull<c_void>,
    destroy: unsafe extern "C" fn(Handle),
    command: Command,
    property: GetProperty,
    property_async: GetPropertyAsync,
    set_property: SetProperty,
    request_log: RequestLog,
    free: unsafe extern "C" fn(*mut c_void),
    free_node: unsafe extern "C" fn(*mut Node),
    event: unsafe extern "C" fn(Handle, f64) -> *const Event,
    loaded: bool,
    video_presented: bool,
    passthrough_enabled: bool,
    pcm_output: bool,
    pcm_filters: Option<(bool, bool)>,
    pub shader: Shader,
    pub scaling: ScalingQuality,
    scaling_options: Vec<scaling::ScalingOption>,
    pub shader_error: Option<String>,
    pub shader_status: ShaderStatus,
    shader_pass_names: Vec<String>,
    shader_selected_at: Instant,
    shader_probe_at: Instant,
    shader_probe_pending: bool,
    metrics: Metrics,
    rtx: RtxVsr,
    profile7: bool,
    fel: Option<FelProbe>,
    selection: Option<(Option<i32>, Option<i32>, Option<url::Url>)>,
    #[cfg(target_os = "linux")]
    video: Option<video::Video>,
    _library: Library,
}

impl Mpv {
    pub fn open(
        #[cfg(target_os = "windows")] hwnd: HWND,
        #[cfg(target_os = "linux")] _: (),
        request: &crate::jellyfin::PlayRequest,
        settings: &MpvSettings,
        endpoint: Option<&str>,
        buffer_seconds: Option<u32>,
    ) -> Result<Self> {
        #[cfg(target_os = "windows")]
        let dir = env::current_exe()?
            .parent()
            .context("Missing executable directory")?
            .to_owned();
        #[cfg(target_os = "windows")]
        let path = ["libmpv-2.dll", "mpv-2.dll"].iter().map(|name| dir.join(name)).find(|p| p.is_file())
            .context("Place the x64 libmpv DLL beside rustyfin.exe. The project’s scripts/Get-Mpv.ps1 installs it for a debug build.")?;
        #[cfg(target_os = "linux")]
        let path = "libmpv.so.2";
        unsafe {
            let lib = Library::new(path).context("Opening libmpv")?;
            let version = lib
                .get::<unsafe extern "C" fn() -> std::ffi::c_ulong>(b"mpv_client_api_version\0")?(
            );
            ensure!(
                version >> 16 == 2,
                "RustyFin needs libmpv client API version 2."
            );
            let initialize =
                *lib.get::<unsafe extern "C" fn(Handle) -> c_int>(b"mpv_initialize\0")?;
            let set = *lib.get::<SetOption>(b"mpv_set_option_string\0")?;
            let destroy = *lib.get(b"mpv_terminate_destroy\0")?;
            let command = *lib.get(b"mpv_command\0")?;
            let free = *lib.get(b"mpv_free\0")?;
            let property = *lib.get(b"mpv_get_property\0")?;
            let property_async = *lib.get(b"mpv_get_property_async\0")?;
            let set_property = *lib.get(b"mpv_set_property\0")?;
            let request_log = *lib.get::<RequestLog>(b"mpv_request_log_messages\0")?;
            let event = *lib.get(b"mpv_wait_event\0")?;
            let create = *lib.get::<unsafe extern "C" fn() -> Handle>(b"mpv_create\0")?;
            let free_node = *lib.get(b"mpv_free_node_contents\0")?;
            let handle = NonNull::new(create()).context("Creating an mpv player")?;
            let mut player = Self {
                handle,
                destroy,
                command,
                property,
                property_async,
                set_property,
                request_log,
                free,
                free_node,
                event,
                loaded: false,
                video_presented: false,
                passthrough_enabled: request.allow_passthrough,
                pcm_output: false,
                pcm_filters: Some((
                    settings.normalize,
                    settings.center && settings.channels == Channels::Stereo,
                ))
                .filter(|(normalize, center)| *normalize || *center),
                shader: Shader::Off,
                scaling: settings.scaling,
                scaling_options: Vec::new(),
                shader_error: None,
                shader_status: ShaderStatus::Off,
                shader_pass_names: Vec::new(),
                shader_selected_at: Instant::now(),
                shader_probe_at: Instant::now(),
                shader_probe_pending: false,
                metrics: Metrics::default(),
                rtx: RtxVsr::default(),
                profile7: request.route.mpv_profile7().is_some(),
                fel: (request.route.mpv_profile7() == Some(true)).then(FelProbe::default),
                selection: Some((
                    request.audio_index,
                    request.subtitle_index,
                    request.external_subtitle.clone(),
                )),
                #[cfg(target_os = "linux")]
                video: None,
                _library: lib,
            };
            // The demuxer uses the larger of the local and network read-ahead targets.
            // Keep either target independent of initial playback and underrun recovery.
            let local = request.url.scheme() == "file";
            let seconds = buffer_seconds.unwrap_or(if local { 1 } else { i32::MAX as u32 });
            let ahead = seconds.to_string();
            let bitrate = request.source.bitrate.unwrap_or(64_000_000);
            let estimated_bytes = bitrate.saturating_mul(seconds.into()) / 8;
            let disk_cache = !local
                && request.seekable
                && (buffer_seconds.is_none() || estimated_bytes > 256 * 1024 * 1024);
            let byte_limit = if disk_cache {
                // mpv counts only packet metadata against this limit with disk caching.
                1024 * 1024 * 1024
            } else {
                estimated_bytes
                    .saturating_mul(2)
                    .clamp(128 * 1024 * 1024, 1024 * 1024 * 1024)
            };
            for (key, value) in [
                #[cfg(target_os = "windows")]
                ("wid", (hwnd.0 as usize).to_string()),
                ("cache", if disk_cache { "yes" } else { "auto" }.into()),
                ("cache-secs", ahead.clone()),
                ("demuxer-readahead-secs", ahead),
                ("demuxer-max-bytes", byte_limit.to_string()),
                (
                    "cache-on-disk",
                    if disk_cache { "yes" } else { "no" }.into(),
                ),
                ("cache-pause-initial", "no".into()),
                ("cache-pause-wait", "1".into()),
                #[cfg(target_os = "windows")]
                ("hwdec", "auto-safe".into()),
                #[cfg(target_os = "windows")]
                ("vo", "gpu-next".into()),
                #[cfg(target_os = "linux")]
                (
                    "vo",
                    if request.audio_only { "null" } else { "libmpv" }.into(),
                ),
                ("vid", if request.audio_only { "no" } else { "auto" }.into()),
                #[cfg(target_os = "windows")]
                ("ao", "wasapi".into()),
                ("audio-device", super::endpoints::mpv_name(endpoint)),
                (
                    "audio-channels",
                    match settings.channels {
                        Channels::System => "auto-safe",
                        Channels::Stereo => "stereo",
                        Channels::Surround => "5.1,5.1(side),stereo",
                    }
                    .into(),
                ),
                (
                    "audio-spdif",
                    if request.allow_passthrough {
                        "ac3,eac3,dts,dts-hd,truehd"
                    } else {
                        ""
                    }
                    .into(),
                ),
                ("start", request.resume.to_string()),
                (
                    "pause",
                    if request.start_paused { "yes" } else { "no" }.into(),
                ),
                ("sub-font-size", request.subtitle_size.to_string()),
                ("config", "no".into()),
                ("terminal", "no".into()),
                ("input-default-bindings", "no".into()),
            ] {
                check(set(
                    handle.as_ptr(),
                    CString::new(key)?.as_ptr(),
                    CString::new(value)?.as_ptr(),
                ))
                .with_context(|| format!("Setting mpv option {key}"))?;
            }
            #[cfg(target_os = "windows")]
            if !request.audio_only {
                if let Ok(cache) = crate::preferences::shader_cache_path()
                    && let Some(cache) = cache.to_str()
                {
                    let cache = CString::new(cache.replace('\\', "/"))?;
                    check(set(
                        handle.as_ptr(),
                        c"gpu-shader-cache-dir".as_ptr(),
                        cache.as_ptr(),
                    ))
                    .context("Setting the mpv shader cache directory")?;
                }
                let base_layer = request.route.hdr10_base_layer();
                let sdr = matches!(request.route, crate::jellyfin::Route::Sdr { .. });
                // Let gpu-next negotiate the output with the display that owns wid.
                // PQ's reference black is zero even when DXGI reports a higher floor.
                for (key, value) in [
                    (c"gpu-api", c"auto"),
                    (c"dither-depth", c"auto"),
                    (c"gpu-shader-cache", c"yes"),
                    (
                        c"target-colorspace-hint",
                        if base_layer || sdr { c"yes" } else { c"auto" },
                    ),
                    (c"target-contrast", c"inf"),
                    (c"tone-mapping", c"auto"),
                    (c"hdr-compute-peak", c"auto"),
                ] {
                    check(set(handle.as_ptr(), key.as_ptr(), value.as_ptr()))
                        .with_context(|| format!("Setting mpv option {}", key.to_string_lossy()))?;
                }
                if base_layer {
                    // Profile 7 has an HDR10-compatible base layer. Profile 5 needs
                    // the Dolby Vision metadata for mpv to reconstruct its colors.
                    check(set(
                        handle.as_ptr(),
                        c"vf".as_ptr(),
                        c"format=dolbyvision=no:enhancement-layer=no".as_ptr(),
                    ))
                    .context("Configuring HDR10 base-layer playback")?;
                    if request.route != crate::jellyfin::Route::MelHdr10 {
                        // The default mpv video chain still opens the dependent
                        // decoder even when the format filter drops its frames.
                        // Select only the base video through a separate filter graph.
                        check(set(
                            handle.as_ptr(),
                            c"lavfi-complex".as_ptr(),
                            c"[vid1]null[vo]".as_ptr(),
                        ))
                        .context("Selecting the Profile 7 base video")?;
                    }
                }
                if sdr {
                    for (key, value) in [
                        (c"target-colorspace-hint-mode", c"target"),
                        (c"target-trc", c"srgb"),
                        (c"target-prim", c"bt.709"),
                        (c"target-gamut", c"bt.709"),
                        (c"d3d11-output-csp", c"srgb"),
                    ] {
                        check(set(handle.as_ptr(), key.as_ptr(), value.as_ptr())).with_context(
                            || format!("Configuring SDR output: {}", key.to_string_lossy()),
                        )?;
                    }
                } else if base_layer {
                    check(set(
                        handle.as_ptr(),
                        c"target-colorspace-hint-mode".as_ptr(),
                        c"source".as_ptr(),
                    ))
                    .context("Configuring HDR10 base-layer output")?;
                }
            }
            if !matches!(settings.subtitle, SubtitleStyle::Authored) {
                let color = if settings.subtitle == SubtitleStyle::YellowOutline {
                    c"#ffff00"
                } else {
                    c"#ffffff"
                };
                for (name, value) in [
                    (c"sub-ass-override", c"force"),
                    (c"sub-color", color),
                    (c"sub-border-size", c"3"),
                    (c"sub-border-color", c"#000000"),
                ] {
                    check(set(handle.as_ptr(), name.as_ptr(), value.as_ptr()))?;
                }
            }
            #[cfg(target_os = "linux")]
            if !request.audio_only {
                check(set(
                    handle.as_ptr(),
                    c"dither-depth".as_ptr(),
                    c"8".as_ptr(),
                ))?;
            }
            check(initialize(handle.as_ptr())).context("Starting mpv")?;
            #[cfg(target_os = "linux")]
            if !request.audio_only {
                player.video = Some(video::Video::new(handle.as_ptr(), &player._library)?);
            }
            #[cfg(target_os = "windows")]
            let shader_renderer = !request.audio_only;
            #[cfg(target_os = "linux")]
            let shader_renderer = player
                .video
                .as_ref()
                .is_some_and(video::Video::supports_shaders);
            if shader_renderer {
                player.read_scaling_defaults()?;
                check(request_log(handle.as_ptr(), c"v".as_ptr()))?;
                if cfg!(target_os = "windows") && settings.shader == Shader::RtxVsr {
                    // The GPU is only known after mpv initializes the renderer.
                    player.shader = Shader::RtxVsr;
                    player.shader_status = ShaderStatus::Checking;
                } else if settings.shader != Shader::Off
                    && settings.shader.disabled_reason().is_none()
                {
                    if let Err(error) = player.install_shader(settings.shader.clone()) {
                        player.shader = settings.shader.clone();
                        player.shader_status = ShaderStatus::Failed;
                        player.shader_error = Some(format!("{error:#}"));
                    }
                } else {
                    player.set_scaling_active(true)?;
                }
            }
            player.run(&["loadfile", request.url.as_str()])?;
            Ok(player)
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
    pub fn renderer_label(&self) -> String {
        self.video
            .as_ref()
            .map_or_else(|| "mpv".into(), video::Video::label)
    }

    pub fn set_shader(&mut self, shader: Shader) -> Result<()> {
        #[cfg(target_os = "linux")]
        if shader != Shader::Off
            && !self
                .video
                .as_ref()
                .is_some_and(video::Video::supports_shaders)
        {
            bail!("Shaders require a GPU video renderer. The current renderer is software.");
        }

        if let Some(reason) = shader.disabled_reason() {
            bail!(reason);
        }
        if shader == Shader::RtxVsr {
            self.rtx_support().map_err(anyhow::Error::msg)?;
        }
        if self.scaling_options.is_empty()
            || (shader == Shader::Off) == (self.shader == Shader::Off)
        {
            return self.install_shader(shader);
        }
        // Remove the old scaler before enabling its replacement, including on
        // the frames mpv may present between these synchronous commands.
        if shader == Shader::Off {
            let previous = self.shader.clone();
            self.install_shader(shader)?;
            if let Err(error) = self.set_scaling_active(true) {
                self.install_shader(previous)
                    .with_context(|| format!("Restoring shader after {error:#}"))?;
                return Err(error);
            }
        } else {
            self.set_scaling_active(false)?;
            if let Err(error) = self.install_shader(shader) {
                self.set_scaling_active(true)
                    .with_context(|| format!("Restoring scaling after {error:#}"))?;
                return Err(error);
            }
        }
        Ok(())
    }

    fn install_shader(&mut self, shader: Shader) -> Result<()> {
        if shader == Shader::RtxVsr {
            check(unsafe { (self.request_log)(self.handle.as_ptr(), c"v".as_ptr()) })?;
        }
        let path = match &shader {
            Shader::Custom(path) => Some(path.clone()),
            preset => preset
                .asset()
                .map(|file| {
                    Ok::<_, std::io::Error>(
                        env::current_exe()?.with_file_name("shaders").join(file),
                    )
                })
                .transpose()?,
        };
        let (path, names) = match path {
            Some(path) => {
                let names = shader_pass_names(&path)
                    .with_context(|| format!("Could not read shader file {}", path.display()))?;
                let path = CString::new(path.to_str().context("Invalid shader path encoding.")?)?;
                (Some(path), names)
            }
            None => (None, Vec::new()),
        };
        let mut entry = Node {
            value: NodeValue {
                string: path.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
            },
            format: FORMAT_STRING,
        };
        let mut list = NodeList {
            count: c_int::from(path.is_some()),
            values: &raw mut entry,
            keys: ptr::null_mut(),
        };
        let mut node = Node {
            value: NodeValue {
                list: &raw mut list,
            },
            format: FORMAT_NODE_ARRAY,
        };
        if self.shader == Shader::RtxVsr && shader != Shader::RtxVsr {
            self.remove_rtx_filter()?;
            unsafe { (self.request_log)(self.handle.as_ptr(), c"error".as_ptr()) };
        }
        // Set a real list so semicolons and other legal Windows filename characters
        // are passed unchanged. An empty array clears the shaders in one operation.
        check(unsafe {
            (self.set_property)(
                self.handle.as_ptr(),
                c"glsl-shaders".as_ptr(),
                FORMAT_NODE,
                (&raw mut node).cast(),
            )
        })
        .context("Could not change the mpv shader.")?;
        self.shader = shader;
        self.shader_error = None;
        self.shader_status = if self.shader != Shader::Off {
            ShaderStatus::Checking
        } else {
            ShaderStatus::Off
        };
        self.shader_pass_names = names;
        self.shader_selected_at = Instant::now();
        Ok(())
    }

    fn probe_shader(&mut self) {
        if matches!(self.shader, Shader::Off | Shader::RtxVsr)
            || self.shader_status == ShaderStatus::Failed
            || self.shader_probe_pending
            || self.shader_probe_at.elapsed() < Duration::from_millis(550)
            || self.shader_selected_at.elapsed() < Duration::from_millis(300)
        {
            return;
        }
        self.shader_probe_at = Instant::now();
        // Use the asynchronous request so the UI doesn't wait on the video
        // thread for performance counters.
        let result = unsafe {
            (self.property_async)(
                self.handle.as_ptr(),
                SHADER_PROBE_REPLY,
                c"vo-passes".as_ptr(),
                FORMAT_STRING,
            )
        };
        self.shader_probe_pending = result >= 0;
        if result < 0 {
            self.shader_status = ShaderStatus::Unavailable;
        }
    }

    fn shader_probe_reply(&mut self, event: &Event) {
        self.shader_probe_pending = false;
        if self.shader_probe_at < self.shader_selected_at
            || self.shader == Shader::RtxVsr
            || matches!(self.shader_status, ShaderStatus::Off | ShaderStatus::Failed)
        {
            return;
        }
        let passes = event
            .property_string()
            .and_then(|string| serde_json::from_slice::<RenderPasses<'_>>(string.to_bytes()).ok());
        if let Some(status) = passes
            .as_ref()
            .and_then(|passes| passes.shader_status(&self.shader, &self.shader_pass_names))
        {
            self.shader_status = status;
        } else if self.shader_selected_at.elapsed() >= Duration::from_secs(2) {
            self.shader_status = if let (Some(required), Some(scale)) =
                (minimum_scale(&self.shader), self.render_scale())
                && scale <= required
            {
                ShaderStatus::BelowScale { scale, required }
            } else if passes.is_some() {
                ShaderStatus::NoPasses
            } else {
                ShaderStatus::Unavailable
            };
        }
    }

    fn render_size(&self) -> (f64, f64) {
        let rendered_width = self.number(c"osd-width")
            - self.number(c"osd-dimensions/ml").max(0.)
            - self.number(c"osd-dimensions/mr").max(0.);
        let rendered_height = self.number(c"osd-height")
            - self.number(c"osd-dimensions/mt").max(0.)
            - self.number(c"osd-dimensions/mb").max(0.);
        (rendered_width, rendered_height)
    }

    fn render_scale(&self) -> Option<f64> {
        let mut width = self.number(c"video-out-params/w");
        let mut height = self.number(c"video-out-params/h");
        if self.number(c"video-out-params/rotate") as i32 % 180 != 0 {
            std::mem::swap(&mut width, &mut height);
        }
        let (rendered_width, rendered_height) = self.render_size();
        (width > 0. && height > 0. && rendered_width > 0. && rendered_height > 0.).then(|| {
            let (x, y) = (rendered_width / width, rendered_height / height);
            match self.shader {
                Shader::Nnedi3 => x.max(y),
                Shader::SsimSuperRes => y,
                _ => x.min(y),
            }
        })
    }

    pub fn audio_device(&self, id: Option<&str>) -> Result<()> {
        self.run(&["set", "audio-device", &super::endpoints::mpv_name(id)])
    }
    fn run(&self, args: &[&str]) -> Result<()> {
        let args = args
            .iter()
            .map(|v| CString::new(*v))
            .collect::<Result<Vec<_>, _>>()?;
        let mut pointers: Vec<_> = args.iter().map(|s| s.as_ptr()).collect();
        pointers.push(ptr::null());
        check(unsafe { (self.command)(self.handle.as_ptr(), pointers.as_ptr()) })
    }

    fn number(&self, name: &std::ffi::CStr) -> f64 {
        let mut result = 0.0f64;
        unsafe {
            (self.property)(
                self.handle.as_ptr(),
                name.as_ptr(),
                5,
                (&raw mut result).cast(),
            )
        };
        result
    }

    pub fn poll(&mut self, inspect_shader: bool) -> Result<Status> {
        let mut ended = false;
        unsafe {
            loop {
                let e = &*(self.event)(self.handle.as_ptr(), 0.0);
                match e.id {
                    0 => break,
                    1 => ended = true,
                    2 if !e.data.is_null() => {
                        let log = &*e.data.cast::<LogMessage>();
                        let message = std::ffi::CStr::from_ptr(log.text).to_string_lossy();
                        if self.profile7
                            && (message.contains("rendering base layer only")
                                || message.contains("Failed to set up enhancement-layer pairing"))
                        {
                            bail!("mpv could not render the Profile 7 enhancement layer");
                        }
                        self.rtx_log(
                            CStr::from_ptr(log.prefix).to_bytes(),
                            &message,
                            log.log_level,
                        );
                        if self.shader != Shader::Off
                            && [
                                "Failed to parse user shader",
                                "Failed to load user shader",
                                "Failed compiling shader",
                                "Failed dispatching COMPUTE shader",
                            ]
                            .iter()
                            .any(|error| message.contains(error))
                        {
                            self.shader_status = ShaderStatus::Failed;
                            self.shader_error = Some(
                                "mpv reported a shader error. Choose Off or another shader.".into(),
                            );
                        }
                    }
                    3 if e.reply == SHADER_PROBE_REPLY => self.shader_probe_reply(e),
                    3 if e.reply == FEL_PROBE_REPLY => {
                        if let Some(fel) = self.fel.as_mut() {
                            fel.pending = false;
                            if e.property_string()
                                .and_then(|data| {
                                    serde_json::from_slice::<RenderPasses<'_>>(data.to_bytes()).ok()
                                })
                                .is_some_and(|passes| passes.has_enhancement_layer())
                            {
                                fel.confirmed = true;
                                fel.checking_since = None;
                            }
                        }
                    }
                    3 => self.performance_reply(e),
                    7 if !e.data.is_null() => {
                        let end = &*e.data.cast::<EndFile>();
                        if end.reason == 4 {
                            bail!("mpv could not play this file (error {}).", end.error);
                        }
                        ended = true;
                    }
                    8 => self.loaded = true,
                    EVENT_PLAYBACK_RESTART => {
                        self.video_presented = true;
                        if let Some(fel) = self.fel.as_mut() {
                            fel.checking_since = Some(Instant::now());
                            fel.last_request = None;
                        }
                    }
                    _ => {}
                }
            }
        }
        if !ended
            && let Some(fel) = self.fel.as_mut()
            && let Some(since) = fel.checking_since
        {
            ensure!(
                since.elapsed() < Duration::from_secs(3),
                "mpv did not render the Profile 7 enhancement layer"
            );
            if !fel.pending
                && fel
                    .last_request
                    .is_none_or(|at| at.elapsed() >= Duration::from_millis(250))
            {
                fel.last_request = Some(Instant::now());
                fel.pending = unsafe {
                    (self.property_async)(
                        self.handle.as_ptr(),
                        FEL_PROBE_REPLY,
                        c"vo-passes".as_ptr(),
                        FORMAT_STRING,
                    ) >= 0
                };
            }
        }
        if self.loaded
            && !ended
            && let Some((audio, sub, external)) = self.selection.take()
        {
            if let Some(index) = audio {
                self.select_index("audio", "aid", index)?;
            }
            if let Some(url) = external {
                self.run(&["sub-add", url.as_str(), "select"])?;
            } else if let Some(index) = sub {
                self.select_index("sub", "sid", index)?;
            } else {
                self.run(&["set", "sid", "no"])?;
            }
        }
        if self.loaded && !ended {
            self.update_audio_output()?;
            self.update_rtx();
        }
        let mut paused = 0i32;
        unsafe {
            (self.property)(
                self.handle.as_ptr(),
                c"pause".as_ptr(),
                3,
                (&raw mut paused).cast(),
            )
        };
        let status = Status {
            ready: self.loaded && self.route_notice_ready(),
            video_presented: self.video_presented,
            position: self.number(c"time-pos"),
            duration: self.number(c"duration"),
            buffered_end: self.number(c"demuxer-cache-time"),
            buffered_ranges: self.buffered_ranges().into(),
            paused: paused != 0,
            ended,
        };
        if inspect_shader && status.ready && !status.ended {
            self.probe_shader();
        }
        Ok(status)
    }

    pub(super) fn route_notice_ready(&self) -> bool {
        self.fel.as_ref().is_none_or(|fel| fel.confirmed)
    }

    fn update_audio_output(&mut self) -> Result<()> {
        let output = self.string_property(c"audio-out-params/format");
        self.pcm_output = output.as_deref().is_some_and(|f| !f.starts_with("spdif"));
        // After WASAPI rejects a bitstream, mpv can switch to a PCM decoder
        // but keep the encoded input and wait indefinitely for an audio clock.
        // Clearing audio-spdif reopens the output at the current playhead.
        if self.passthrough_enabled
            && output.is_none()
            && stale_bitstream_input(
                self.string_property(c"audio-params/format").as_deref(),
                self.string_property(c"current-tracks/audio/decoder")
                    .as_deref(),
            )
        {
            self.run(&["set", "audio-spdif", ""])?;
            self.passthrough_enabled = false;
        }
        if self.pcm_output
            && let Some((normalize, center)) = self.pcm_filters.take()
        {
            if center && self.number(c"audio-params/channel-count") > 2. {
                self.run(&["af","add","lavfi=[pan=stereo|FL<FL+1.4*FC+0.707*BL+0.707*SL|FR<FR+1.4*FC+0.707*BR+0.707*SR]"])?;
            }
            if normalize {
                self.run(&["af", "add", "lavfi=[dynaudnorm=f=150:g=9]"])?;
            }
        }
        Ok(())
    }

    fn buffered_ranges(&self) -> Vec<(f64, f64)> {
        let mut node = Node {
            format: 0,
            value: NodeValue { integer: 0 },
        };
        // seekable-ranges is a field of the returned map, not an mpv subproperty.
        unsafe {
            if (self.property)(
                self.handle.as_ptr(),
                c"demuxer-cache-state".as_ptr(),
                FORMAT_NODE,
                (&raw mut node).cast(),
            ) < 0
            {
                return Vec::new();
            }
            let mut ranges = Vec::new();
            if let Some(array) = node.field(b"seekable-ranges")
                && array.format == FORMAT_NODE_ARRAY
                && let Some(list) = array.value.list.as_ref()
            {
                for i in 0..list.count {
                    let entry = &*list.values.add(i as usize);
                    if let Some((start, end)) = entry
                        .field(b"start")
                        .and_then(Node::number)
                        .zip(entry.field(b"end").and_then(Node::number))
                    {
                        let start = start.max(0.);
                        if end > start {
                            ranges.push((start, end));
                        }
                    }
                }
            }
            (self.free_node)(&mut node);
            ranges
        }
    }

    fn string_property(&self, name: &std::ffi::CStr) -> Option<String> {
        let mut out: *mut c_char = ptr::null_mut();
        unsafe {
            let result = (self.property)(
                self.handle.as_ptr(),
                name.as_ptr(),
                1,
                (&raw mut out).cast(),
            );
            if result < 0 || out.is_null() {
                return None;
            }
            let value = std::ffi::CStr::from_ptr(out).to_string_lossy().into_owned();
            (self.free)(out.cast());
            Some(value)
        }
    }

    fn select_index(&self, kind: &str, option: &str, index: i32) -> Result<()> {
        for n in 0..self.number(c"track-list/count") as usize {
            let property =
                |key| self.string_property(&CString::new(format!("track-list/{n}/{key}")).ok()?);
            if property("type").as_deref() == Some(kind)
                && property("ff-index").and_then(|s| s.parse::<i32>().ok()) == Some(index)
                && let Some(id) = property("id")
            {
                return self.run(&["set", option, &id]);
            }
        }
        bail!("mpv could not find the selected {kind} stream {index}.")
    }

    pub fn set_number(&self, name: &str, value: f64) -> Result<()> {
        self.run(&["set", name, &value.to_string()])
    }

    pub fn audio_output(&self) -> Option<String> {
        let format = self.string_property(c"audio-out-params/format")?;
        if format.starts_with("spdif") {
            return Some("Digital bitstream".into());
        }
        let layout = self.string_property(c"audio-out-params/channels");
        Some(layout.map_or_else(|| "PCM".into(), |channels| format!("PCM · {channels}")))
    }
    pub fn has_pcm_output(&self) -> bool {
        self.pcm_output
    }

    pub fn set_volume(&self, volume: f64) -> Result<()> {
        self.run(&["set", "volume", &(volume * 100.).to_string()])
    }

    pub fn toggle(&self) -> Result<()> {
        self.run(&["cycle", "pause"])
    }
    pub fn seek(&self, seconds: f64) -> Result<()> {
        self.run(&["seek", &seconds.to_string(), "relative"])
    }

    pub fn seek_to(&self, seconds: f64) -> Result<()> {
        self.run(&["seek", &seconds.to_string(), "absolute+exact"])
    }
}

fn stale_bitstream_input(format: Option<&str>, decoder: Option<&str>) -> bool {
    format.is_some_and(|f| f.starts_with("spdif-"))
        && decoder.is_some_and(|d| !d.is_empty() && !d.starts_with("spdif_"))
}

fn check(code: c_int) -> Result<()> {
    ensure!(code >= 0, "libmpv returned {code}");
    Ok(())
}

impl Drop for Mpv {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        drop(self.video.take());
        unsafe { (self.destroy)(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::{RenderPasses, Shader, ShaderStatus, stale_bitstream_input};

    #[test]
    fn dolby_reshaping_alone_does_not_confirm_fel() {
        let fel: RenderPasses<'_> = serde_json::from_str(
            r#"{"fresh":[{"desc":"color decoding, reshaping, enhancement layer","last":100}],"redraw":[]}"#,
        )
        .unwrap();
        let base: RenderPasses<'_> = serde_json::from_str(
            r#"{"fresh":[{"desc":"color decoding, reshaping","last":100}],"redraw":[]}"#,
        )
        .unwrap();
        assert!(fel.has_enhancement_layer());
        assert!(!base.has_enhancement_layer());
    }

    #[test]
    fn verifies_only_passes_for_the_selected_shader() {
        let large: RenderPasses<'_> = serde_json::from_str(
            r#"{"fresh":[{"desc":"feature map 1","last":100000},{"desc":"feature map 3","last":200000}],"redraw":[{"desc":"dithering","last":5000}]}"#,
        )
        .unwrap();
        let names = vec!["feature map 1".into(), "feature map 3".into()];
        assert_eq!(large.shader_status(&Shader::Fsrcnnx8, &names), None);
        assert_eq!(
            large.shader_status(&Shader::Fsrcnnx16, &names),
            Some(ShaderStatus::Running {
                passes: 2,
                milliseconds: Some(0.3)
            })
        );

        let small: RenderPasses<'_> =
            serde_json::from_str(r#"{"fresh":[{"desc":"feature map 1","last":0}],"redraw":[]}"#)
                .unwrap();
        assert_eq!(small.shader_status(&Shader::Fsrcnnx16, &names), None);
        assert_eq!(
            small.shader_status(&Shader::Fsrcnnx8, &names),
            Some(ShaderStatus::Running {
                passes: 1,
                milliseconds: None
            })
        );
    }

    #[test]
    fn distinguishes_pcm_fallback_from_bitstream_startup() {
        assert!(stale_bitstream_input(Some("spdif-eac3"), Some("eac3")));
        assert!(stale_bitstream_input(Some("spdif-dts-hd"), Some("dca")));
        assert!(!stale_bitstream_input(
            Some("spdif-eac3"),
            Some("spdif_eac3")
        ));
        assert!(!stale_bitstream_input(
            Some("spdif-dts-hd"),
            Some("spdif_dts_hd")
        ));
        assert!(!stale_bitstream_input(Some("spdif-eac3"), None));
        assert!(!stale_bitstream_input(None, Some("eac3")));
        assert!(!stale_bitstream_input(Some("floatp"), Some("eac3")));
    }
}
