use rustyfin_core::buffering::{BufferedRange, MpvBufferBudget, buffered_range};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    io::Read,
    path::Path,
    ptr::{self, NonNull},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use libloading::Library;
#[derive(Default, Clone)]
pub struct Status {
    pub ready: bool,
    pub video_presented: bool,
    pub video_format: VideoFormat,
    pub rtx_hdr_active: bool,
    pub paused: bool,
    pub buffering: bool,
    pub seeking: bool,
    pub ended: bool,
    pub position: f64,
    pub duration: f64,
    pub buffered_end: f64,
    pub buffered_ranges: std::sync::Arc<[BufferedRange]>,
}

use rustyfin_core::preferences::{Channels, MpvSettings, ScalingQuality, Shader, SubtitleStyle};

mod commands;
pub mod diagnostics;
mod hardware_startup;
mod metrics;
mod observed;
mod open_failure;
mod rtx;
mod scaling;
mod video_format;
use diagnostics::RenderPasses;
pub use diagnostics::{ShaderPass, ShaderStatus};
use hardware_startup::HardwareStartup;
pub use rustyfin_core::playback_info::{Transfer, VideoFormat};
pub mod render;
pub use commands::NumericProperty;
pub use metrics::Metric;
use metrics::Metrics;
use observed::{NativeTrack, ObservedPlayback};
use rtx::RtxVideo;

type Handle = *mut c_void;
type SetOption = unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int;
type GetProperty = unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
type GetPropertyAsync = unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int;
type Command = unsafe extern "C" fn(Handle, *const *const c_char) -> c_int;
type CommandAsync = unsafe extern "C" fn(Handle, u64, *const *const c_char) -> c_int;
type SetProperty = unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
type SetPropertyAsync =
    unsafe extern "C" fn(Handle, u64, *const c_char, c_int, *mut c_void) -> c_int;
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
    fn property(&self, format: c_int) -> Option<&EventProperty> {
        if self.error < 0 || self.data.is_null() {
            return None;
        }
        let property = unsafe { &*self.data.cast::<EventProperty>() };
        (property.format == format && !property.data.is_null()).then_some(property)
    }

    fn property_string(&self) -> Option<&CStr> {
        let property = self.property(FORMAT_STRING)?;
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
    flag: c_int,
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
    fn field(&self, key: &[u8]) -> Option<&Node> {
        if self.format != FORMAT_NODE_MAP {
            return None;
        }
        unsafe {
            let map = self.value.list.as_ref()?;
            if map.keys.is_null() || map.values.is_null() {
                return None;
            }
            (0..map.count).find_map(|i| {
                let i = i as usize;
                let name = *map.keys.add(i);
                (!name.is_null() && CStr::from_ptr(name).to_bytes() == key)
                    .then(|| &*map.values.add(i))
            })
        }
    }

    fn array(&self) -> Option<&[Node]> {
        if self.format != FORMAT_NODE_ARRAY {
            return None;
        }
        let list = unsafe { self.value.list.as_ref()? };
        if list.count == 0 {
            return Some(&[]);
        }
        if list.count < 0 || list.values.is_null() {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(list.values, list.count as usize) })
    }

    fn string(&self) -> Option<&CStr> {
        if self.format != FORMAT_STRING {
            return None;
        }
        let value = unsafe { self.value.string };
        (!value.is_null()).then(|| unsafe { CStr::from_ptr(value) })
    }

    fn flag(&self) -> Option<bool> {
        if self.format != FORMAT_FLAG {
            return None;
        }
        Some(unsafe { self.value.flag != 0 })
    }

    fn integer(&self) -> Option<i64> {
        if self.format != FORMAT_INT64 {
            return None;
        }
        Some(unsafe { self.value.integer })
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
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;
const FORMAT_NODE: c_int = 6;
const FORMAT_NODE_ARRAY: c_int = 7;
const FORMAT_NODE_MAP: c_int = 8;
const OPTION_NOT_FOUND: c_int = -5;
const LOADING_FAILED_ERROR: c_int = -13;
const NOTHING_TO_PLAY_ERROR: c_int = -16;
const GENERIC_ERROR: c_int = -20;
const SHADER_PROBE_REPLY: u64 = 1;
const FEL_PROBE_REPLY: u64 = 2;
const LOAD_REPLY: u64 = 3;
const CONTROL_REPLY: u64 = 4;
const EXTERNAL_SUBTITLE_REPLY: u64 = 5;
const HARDWARE_FRAME_REPLY: u64 = 6;
const AUDIO_OUTPUT_REPLY: u64 = 7;
const AUDIO_OUTPUT_PROPERTIES: [&CStr; 4] = [
    c"audio-params/format",
    c"current-tracks/audio/decoder",
    c"current-ao",
    c"audio-out-params/format",
];
const EVENT_PLAYBACK_RESTART: c_int = 21;
const EVENT_PROPERTY_CHANGE: c_int = 22;
const MAX_EVENTS_PER_POLL: usize = 256;

#[derive(Default)]
struct FelProbe {
    checking_since: Option<Instant>,
    last_request: Option<Instant>,
    pending: bool,
    confirmed: bool,
}

fn shader_pass_names(path: &Path) -> Result<Vec<String>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(rustyfin_core::shader_file::MAX_SHADER_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= rustyfin_core::shader_file::MAX_SHADER_BYTES,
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
        // Match the literal HOOKED / OUTPUT threshold in both bundled hooks.
        Shader::RavuLite | Shader::Nnedi3 => 1_000_000. / 707_106.,
        Shader::RavuZoom | Shader::SsimSuperRes => 1.,
        _ => return None,
    })
}

/// Keeps the native client and library live through asynchronous renderer retirement.
#[doc(hidden)]
pub struct RenderLease {
    handle: NonNull<c_void>,
    destroy: unsafe extern "C" fn(Handle),
    library: Library,
    source: rustyfin_core::jellyfin::OriginalPlayback,
}

// libmpv permits client and render API calls on distinct threads. The lease
// owns only the handle lifetime, and does not expose client event polling.
unsafe impl Send for RenderLease {}
unsafe impl Sync for RenderLease {}

impl RenderLease {
    pub fn inputs(&self) -> (*mut c_void, &Library) {
        (self.handle.as_ptr(), &self.library)
    }
}

impl Drop for RenderLease {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.handle.as_ptr()) };
    }
}

pub struct Mpv {
    render_lease: std::sync::Arc<RenderLease>,
    handle: NonNull<c_void>,
    command: Command,
    command_async: CommandAsync,
    property: GetProperty,
    property_async: GetPropertyAsync,
    set_property: SetProperty,
    set_property_async: SetPropertyAsync,
    subtitle_defaults: std::cell::OnceCell<commands::SubtitleDefaults>,
    shader_write_id: u64,
    request_log: RequestLog,
    free: unsafe extern "C" fn(*mut c_void),
    free_node: unsafe extern "C" fn(*mut Node),
    event: unsafe extern "C" fn(Handle, f64) -> *const Event,
    loaded: bool,
    transcode_http_error: Option<u16>,
    observed: Option<ObservedPlayback>,
    video_format: VideoFormat,
    video_presented: bool,
    hardware_video_required: bool,
    hardware_video_seen: bool,
    hardware_startup: HardwareStartup,
    passthrough_enabled: bool,
    #[cfg(target_os = "linux")]
    pipewire_bitstream_opened: bool,
    audio_probe_at: Option<Instant>,
    audio_probe_pending: usize,
    pcm_output: bool,
    pcm_filters: Option<(bool, bool)>,
    pub shader: Shader,
    pub scaling: ScalingQuality,
    scaling_options: Vec<scaling::ScalingOption>,
    pub shader_error: Option<String>,
    pub track_warning: Option<String>,
    pub shader_status: ShaderStatus,
    shader_pass_names: Vec<String>,
    shader_passes: Vec<ShaderPass>,
    shader_selected_at: Instant,
    shader_probe_at: Instant,
    shader_probe_pending: bool,
    metrics: Metrics,
    rtx: RtxVideo,
    profile7: bool,
    fel: Option<FelProbe>,
    selection: Option<(Option<i32>, Option<i32>, Option<url::Url>)>,
    startup_shader: Option<Shader>,
    shaders: std::path::PathBuf,
}

/// mpv exhausted the local decoders for the selected video stream.
#[derive(Debug)]
pub struct VideoDecoderUnavailable;

impl std::fmt::Display for VideoDecoderUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("mpv could not initialize a decoder for this video.")
    }
}

impl std::error::Error for VideoDecoderUnavailable {}

#[derive(Debug)]
pub struct HardwareVideoDecoderUnavailable;

impl std::fmt::Display for HardwareVideoDecoderUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("No usable hardware video decoder is available for this stream.")
    }
}

impl std::error::Error for HardwareVideoDecoderUnavailable {}

/// Native host inputs selected for this session. Output options are passed before initialization.
pub struct OutputOptions {
    pub renderer_options: Vec<(String, String)>,
    pub shader_directory: std::path::PathBuf,
    pub audio_device: String,
    pub buffer_seconds: Option<u32>,
    pub allow_passthrough: bool,
    pub start_paused: bool,
    pub subtitle_size: u32,
    pub profile7_fel: Option<bool>,
}

impl Mpv {
    /// Initialize libmpv without opening the stream. Attach any host render surface, then call load.
    ///
    /// # Safety
    /// The library must implement the libmpv v2 C ABI. Native handles in renderer_options
    /// must remain valid until the player has been destroyed.
    pub unsafe fn initialize(
        lib: Library,
        request: &rustyfin_core::jellyfin::OriginalPlayback,
        settings: &MpvSettings,
        output: OutputOptions,
    ) -> Result<Self> {
        unsafe { Self::initialize_with_decode_policy(lib, request, settings, output, false) }
    }

    /// Initialize a player that requires hardware video decoding, including for server transcodes.
    /// The host may supply `hwdec` to choose a hardware backend or let mpv try copy-back backends.
    ///
    /// # Safety
    /// The library and native handles must meet the requirements of [`Self::initialize`].
    pub unsafe fn initialize_hardware_video(
        lib: Library,
        request: &rustyfin_core::jellyfin::OriginalPlayback,
        settings: &MpvSettings,
        output: OutputOptions,
    ) -> Result<Self> {
        unsafe { Self::initialize_with_decode_policy(lib, request, settings, output, true) }
    }

    unsafe fn initialize_with_decode_policy(
        lib: Library,
        request: &rustyfin_core::jellyfin::OriginalPlayback,
        settings: &MpvSettings,
        output: OutputOptions,
        hardware_only: bool,
    ) -> Result<Self> {
        let buffer_seconds = output.buffer_seconds;
        let server_sdr = request.is_server_sdr();
        let hardware_video_required = hardware_only && !request.audio_only;
        unsafe {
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
            let command_async = *lib.get(b"mpv_command_async\0")?;
            let free = *lib.get(b"mpv_free\0")?;
            let property = *lib.get(b"mpv_get_property\0")?;
            let property_async = *lib.get(b"mpv_get_property_async\0")?;
            let set_property = *lib.get(b"mpv_set_property\0")?;
            let set_property_async = *lib.get(b"mpv_set_property_async\0")?;
            let request_log = *lib.get::<RequestLog>(b"mpv_request_log_messages\0")?;
            let event = *lib.get(b"mpv_wait_event\0")?;
            let create = *lib.get::<unsafe extern "C" fn() -> Handle>(b"mpv_create\0")?;
            let free_node = *lib.get(b"mpv_free_node_contents\0")?;
            let handle = NonNull::new(create()).context("Creating an mpv player")?;
            let mut player = Self {
                handle,
                command,
                command_async,
                property,
                property_async,
                set_property,
                set_property_async,
                subtitle_defaults: Default::default(),
                shader_write_id: 0,
                request_log,
                free,
                free_node,
                event,
                loaded: false,
                transcode_http_error: None,
                observed: None,
                video_format: VideoFormat::default(),
                video_presented: false,
                hardware_video_required,
                hardware_video_seen: false,
                hardware_startup: HardwareStartup::default(),
                passthrough_enabled: output.allow_passthrough,
                #[cfg(target_os = "linux")]
                pipewire_bitstream_opened: false,
                audio_probe_at: None,
                audio_probe_pending: 0,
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
                track_warning: None,
                shader_status: ShaderStatus::Off,
                shader_pass_names: Vec::new(),
                shader_passes: Vec::new(),
                shader_selected_at: Instant::now(),
                shader_probe_at: Instant::now(),
                shader_probe_pending: false,
                metrics: Metrics::default(),
                rtx: RtxVideo::default(),
                profile7: output.profile7_fel.is_some(),
                fel: (output.profile7_fel == Some(true)).then(FelProbe::default),
                selection: Some((
                    if server_sdr {
                        None
                    } else {
                        request.audio_index
                    },
                    if server_sdr {
                        None
                    } else {
                        request.subtitle_index
                    },
                    request.external_subtitle.clone(),
                )),
                startup_shader: Some(if !cfg!(windows) && settings.shader == Shader::RtxVsr {
                    Shader::Off
                } else {
                    settings.shader.clone()
                }),
                shaders: output.shader_directory,
                render_lease: std::sync::Arc::new(RenderLease {
                    handle,
                    destroy,
                    library: lib,
                    source: request.clone(),
                }),
            };
            let budget = MpvBufferBudget::new(
                buffer_seconds,
                request.url.scheme() == "file",
                request.seekable,
                request.source.bitrate,
            );
            // Give demanding original streams enough data to ride out short gaps in delivery.
            // mpv uses the same bounded target after a seek and after an underrun.
            let prefill = if cfg!(target_os = "linux")
                && matches!(request.url.scheme(), "http" | "https")
                && request.seekable
                && !request.audio_only
                && !request.source.requires_opening
                && !server_sdr
                && request.source.bitrate.is_some_and(|bps| bps >= 50_000_000)
            {
                budget.seconds.min(8)
            } else {
                0
            };
            let ahead = budget.seconds.to_string();
            for (key, value) in [
                (
                    "cache",
                    if budget.back_bytes.is_some() {
                        "yes"
                    } else {
                        "auto"
                    }
                    .into(),
                ),
                ("cache-secs", ahead.clone()),
                ("demuxer-readahead-secs", ahead),
                ("demuxer-max-bytes", budget.max_bytes.to_string()),
                (
                    "cache-on-disk",
                    if budget.disk_cache { "yes" } else { "no" }.into(),
                ),
                (
                    "cache-pause-initial",
                    if prefill > 0 { "yes" } else { "no" }.into(),
                ),
                ("cache-pause-wait", prefill.max(1).to_string()),
                ("vid", if request.audio_only { "no" } else { "auto" }.into()),
                ("audio-device", output.audio_device),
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
                    if output.allow_passthrough {
                        "ac3,eac3,dts,dts-hd,truehd"
                    } else {
                        ""
                    }
                    .into(),
                ),
                (
                    "start",
                    if server_sdr && request.resume <= 0. {
                        // Opening from the playlist start preserves HLS preroll.
                        "none".into()
                    } else {
                        request.resume.to_string()
                    },
                ),
                (
                    "pause",
                    if output.start_paused { "yes" } else { "no" }.into(),
                ),
                ("sub-font-size", output.subtitle_size.to_string()),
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
            if let Some(back_bytes) = budget.back_bytes {
                let value = CString::new(back_bytes.to_string())?;
                check(set(
                    handle.as_ptr(),
                    c"demuxer-max-back-bytes".as_ptr(),
                    value.as_ptr(),
                ))
                .context("Setting mpv rewind buffer")?;
            }
            // Embedded native windows can publish their caption through accessibility APIs.
            // Never let the fallback filename (an authenticated URL) become that caption.
            let embedded = output
                .renderer_options
                .iter()
                .rev()
                .find(|(key, _)| key == "vo")
                .is_some_and(|(_, value)| {
                    matches!(value.as_str(), "libmpv" | "dmabuf-wayland")
                        || cfg!(target_os = "linux") && value == "gpu-next"
                });
            if embedded
                && request.seekable
                && request
                    .source
                    .container
                    .as_deref()
                    .is_some_and(|container| {
                        container.eq_ignore_ascii_case("mkv")
                            || container.eq_ignore_ascii_case("matroska")
                    })
                && request
                    .source
                    .media_streams
                    .iter()
                    .flatten()
                    .any(|track| track.kind == "Subtitle" && !track.is_external)
            {
                // A cue can start well before a paused seek. Keep preroll bounded
                // and let the host continue drawing while the demuxer catches up.
                for (name, value) in [
                    (c"demuxer-mkv-subtitle-preroll", c"yes"),
                    (c"demuxer-mkv-subtitle-preroll-secs", c"30"),
                ] {
                    check(set(handle.as_ptr(), name.as_ptr(), value.as_ptr()))?;
                }
            }
            if hardware_video_required {
                ensure!(
                    !output.renderer_options.iter().any(|(key, value)| {
                        key == "hwdec" && value.split(',').any(|mode| mode.trim() == "no")
                    }),
                    "Hardware-only playback requires a hardware decoding mode."
                );
                check(set(
                    handle.as_ptr(),
                    c"hwdec".as_ptr(),
                    c"auto-copy".as_ptr(),
                ))?;
            }
            for (key, value) in output.renderer_options.into_iter().chain([
                ("force-media-title".into(), "RustyFin Player".into()),
                ("title".into(), "RustyFin Player".into()),
            ]) {
                check(set(
                    handle.as_ptr(),
                    CString::new(key.as_str())?.as_ptr(),
                    CString::new(value)?.as_ptr(),
                ))
                .with_context(|| format!("Setting mpv output option {key}"))?;
            }
            if hardware_video_required {
                // Let every hardware backend try the selected codec. The fallback option
                // was renamed after libmpv 0.37, which is still shipped by some distros.
                check(set(
                    handle.as_ptr(),
                    c"hwdec-codecs".as_ptr(),
                    c"all".as_ptr(),
                ))?;
                let code = set(
                    handle.as_ptr(),
                    c"hwdec-software-fallback".as_ptr(),
                    c"no".as_ptr(),
                );
                check(if code == OPTION_NOT_FOUND {
                    set(
                        handle.as_ptr(),
                        c"vd-lavc-software-fallback".as_ptr(),
                        c"no".as_ptr(),
                    )
                } else {
                    code
                })
                .context("Disabling mpv software video decoding fallback")?;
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
            check(initialize(handle.as_ptr())).context("Starting mpv")?;
            if !request.audio_only {
                video_format::observe(handle.as_ptr(), &player.render_lease.library)?;
            }
            if embedded {
                player.observed = Some(ObservedPlayback::register(
                    handle.as_ptr(),
                    &player.render_lease.library,
                    output.start_paused,
                )?);
            }
            Ok(player)
        }
    }

    /// Borrow the native context for the host render API. Release render resources before dropping Mpv.
    pub fn render_context_inputs(&self) -> (*mut c_void, &Library) {
        self.render_lease.inputs()
    }

    /// Keep the client alive until a Linux render worker has retired.
    #[cfg(target_os = "linux")]
    #[doc(hidden)]
    pub fn render_lease(&self) -> std::sync::Arc<RenderLease> {
        self.render_lease.clone()
    }

    /// Load the prepared stream once, after the host has attached its render context.
    pub fn load(&mut self) -> Result<()> {
        self.load_with_shader_support(true)
    }

    /// Software render contexts can decode video but cannot run GPU scaling or shaders.
    pub fn load_with_shader_support(&mut self, supports_shaders: bool) -> Result<()> {
        let shader = self
            .startup_shader
            .take()
            .context("This mpv session has already loaded its source")?;
        check(unsafe { (self.request_log)(self.handle.as_ptr(), c"warn".as_ptr()) })?;
        if self.hardware_video_required && !supports_shaders {
            // Track backend changes even on renderers without shader diagnostics.
            check(unsafe { (self.request_log)(self.handle.as_ptr(), c"v".as_ptr()) })?;
            self.hardware_startup.quiet_after_ready = true;
        }
        if !self.render_lease.source.audio_only && supports_shaders {
            self.read_scaling_defaults()?;
            check(unsafe { (self.request_log)(self.handle.as_ptr(), c"v".as_ptr()) })?;
            if cfg!(target_os = "windows") && shader == Shader::RtxVsr {
                // The GPU is only known after mpv initializes the renderer.
                self.shader = Shader::RtxVsr;
                self.shader_status = ShaderStatus::Checking;
            } else if shader != Shader::Off && shader.disabled_reason().is_none() {
                if let Err(error) = self.install_shader(shader.clone()) {
                    self.shader = shader.clone();
                    self.shader_status = ShaderStatus::Failed;
                    self.shader_error = Some(format!("{error:#}"));
                }
            } else {
                self.set_scaling_active(true)?;
            }
        }
        self.run_with_reply(
            LOAD_REPLY,
            &["loadfile", self.render_lease.source.url.as_str()],
        )?;
        Ok(())
    }

    pub fn set_shader(&mut self, shader: Shader) -> Result<()> {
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
            preset => preset.asset().map(|file| self.shaders.join(file)),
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
            if !self.rtx.hdr_display {
                unsafe { (self.request_log)(self.handle.as_ptr(), c"warn".as_ptr()) };
            }
        }
        // Set a real list so semicolons and other legal Windows filename characters
        // are passed unchanged. An empty array clears the shaders in one operation.
        let code = unsafe {
            if self.observed.is_some() {
                self.shader_write_id += 1;
                (self.set_property_async)(
                    self.handle.as_ptr(),
                    self.shader_write_id,
                    c"glsl-shaders".as_ptr(),
                    FORMAT_NODE,
                    (&raw mut node).cast(),
                )
            } else {
                (self.set_property)(
                    self.handle.as_ptr(),
                    c"glsl-shaders".as_ptr(),
                    FORMAT_NODE,
                    (&raw mut node).cast(),
                )
            }
        };
        check(code).context("Could not change the mpv shader.")?;
        self.shader = shader;
        self.shader_error = None;
        self.shader_status = if self.shader != Shader::Off {
            ShaderStatus::Checking
        } else {
            ShaderStatus::Off
        };
        self.shader_pass_names = names;
        self.shader_passes.clear();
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
        if let Some((status, stages)) = passes
            .as_ref()
            .and_then(|passes| passes.shader_stats(&self.shader, &self.shader_pass_names))
        {
            self.shader_status = status;
            self.shader_passes = stages;
        } else if self.shader_selected_at.elapsed() >= Duration::from_secs(2) {
            self.shader_passes.clear();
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

    pub fn shader_passes(&self) -> &[ShaderPass] {
        if matches!(self.shader_status, ShaderStatus::Running { .. }) {
            &self.shader_passes
        } else {
            &[]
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

    pub fn audio_device(&self, name: &str) -> Result<()> {
        self.run(&["set", "audio-device", name])
    }
    fn run(&self, args: &[&str]) -> Result<()> {
        self.run_with_reply(CONTROL_REPLY, args)
    }

    fn run_with_reply(&self, reply: u64, args: &[&str]) -> Result<()> {
        let args = args
            .iter()
            .map(|v| CString::new(*v))
            .collect::<Result<Vec<_>, _>>()?;
        let mut pointers: Vec<_> = args.iter().map(|s| s.as_ptr()).collect();
        pointers.push(ptr::null());
        check(unsafe {
            if self.observed.is_some() {
                (self.command_async)(self.handle.as_ptr(), reply, pointers.as_ptr())
            } else {
                (self.command)(self.handle.as_ptr(), pointers.as_ptr())
            }
        })
    }

    fn number(&self, name: &CStr) -> f64 {
        if let Some(observed) = &self.observed {
            return observed.number(name).unwrap_or_default();
        }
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
        // Some libmpv versions deliver the end event before queued decoder diagnostics.
        let mut file_error = None;
        unsafe {
            // FFmpeg can fill the log queue faster than we drain it when hardware
            // initialization fails. Always get back to the startup checks.
            for _ in 0..MAX_EVENTS_PER_POLL {
                let e = &*(self.event)(self.handle.as_ptr(), 0.0);
                match e.id {
                    0 => break,
                    1 => bail!("libmpv shut down before playback completed"),
                    2 if !e.data.is_null() => {
                        let log = &*e.data.cast::<LogMessage>();
                        let message = std::ffi::CStr::from_ptr(log.text).to_string_lossy();
                        let prefix = CStr::from_ptr(log.prefix).to_bytes();
                        #[cfg(target_os = "linux")]
                        if self.passthrough_enabled {
                            self.handle_pipewire_bitstream_log(prefix, &message)?;
                        }
                        if !self.loaded
                            && self.render_lease.source.is_server_sdr()
                            && let Some(status) = open_failure::http_status(prefix, &message)
                        {
                            self.transcode_http_error = Some(status);
                        }
                        if prefix == b"vd" {
                            if self.hardware_video_required && !self.hardware_video_seen {
                                self.hardware_startup.decoder_log(&message, Instant::now());
                            }
                            if self.hardware_video_required
                                && message.trim() == "Software decoding fallback is disabled."
                            {
                                bail!(HardwareVideoDecoderUnavailable);
                            }
                            // The wrapper emits this only after exhausting its decoder candidates.
                            if message.starts_with("Failed to initialize a decoder for codec '") {
                                if self.hardware_video_required {
                                    bail!(HardwareVideoDecoderUnavailable);
                                }
                                bail!(VideoDecoderUnavailable);
                            }
                        }
                        if self.profile7
                            && (message.contains("rendering base layer only")
                                || message.contains("Failed to set up enhancement-layer pairing"))
                        {
                            bail!("mpv could not render the Profile 7 enhancement layer");
                        }
                        self.rtx_log(prefix, &message, log.log_level);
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
                    3 if e.reply == HARDWARE_FRAME_REPLY => {
                        self.hardware_startup.frame_probe_pending = false;
                        // The boolean value describes interlacing. Its availability proves a frame exists.
                        self.hardware_startup.frame_confirmed = e.property(FORMAT_FLAG).is_some();
                    }
                    3 => {
                        if let Some(&name) = e
                            .reply
                            .checked_sub(AUDIO_OUTPUT_REPLY)
                            .and_then(|index| AUDIO_OUTPUT_PROPERTIES.get(index as usize))
                        {
                            self.audio_probe_pending = self.audio_probe_pending.saturating_sub(1);
                            if let Some(observed) = &mut self.observed {
                                observed.read_string(name, e);
                            }
                        } else {
                            self.performance_reply(e);
                        }
                    }
                    4 if self.observed.is_some()
                        && e.reply == self.shader_write_id
                        && e.error < 0 =>
                    {
                        self.shader_status = ShaderStatus::Failed;
                        self.shader_error = Some("Could not change the mpv shader.".into());
                    }
                    5 if e.error < 0 => match e.reply {
                        LOAD_REPLY => file_error = Some(("open", e.error)),
                        EXTERNAL_SUBTITLE_REPLY => {
                            self.track_warning =
                                Some("The selected external subtitle could not be loaded.".into())
                        }
                        CONTROL_REPLY => {
                            self.track_warning = Some(format!(
                                "mpv could not apply a playback command (error {}).",
                                e.error
                            ))
                        }
                        _ => {}
                    },
                    7 if !e.data.is_null() => {
                        let end = &*e.data.cast::<EndFile>();
                        if end.reason == 4 {
                            file_error.get_or_insert(("play", end.error));
                        }
                        // A redirect continues playback. Only MPV_END_FILE_REASON_EOF completes a title.
                        ended |= end.reason == 0;
                    }
                    8 => self.loaded = true,
                    EVENT_PLAYBACK_RESTART => {
                        self.video_presented = true;
                        if let Some(fel) = self.fel.as_mut() {
                            fel.checking_since = Some(Instant::now());
                            fel.last_request = None;
                        }
                    }
                    EVENT_PROPERTY_CHANGE => {
                        video_format::update(&mut self.video_format, e);
                        if let Some(observed) = &mut self.observed {
                            observed.property_changed(e);
                        }
                    }
                    _ => {}
                }
            }
        }
        if self.hardware_video_required
            && !self.hardware_video_seen
            && match file_error {
                // For video-only media mpv can give up immediately after switching decoders.
                // Keep the earlier decode error as evidence, even if the new attempt logged nothing.
                Some(("play", NOTHING_TO_PLAY_ERROR)) => {
                    self.hardware_startup.decode_failed_before_frame()
                }
                None | Some(("play", GENERIC_ERROR)) => self
                    .hardware_startup
                    .failed(Instant::now(), ended || file_error.is_some()),
                _ => false,
            }
        {
            bail!(HardwareVideoDecoderUnavailable);
        }
        if let Some((action, code)) = file_error {
            if !self.loaded
                && code == LOADING_FAILED_ERROR
                && self.render_lease.source.is_server_sdr()
            {
                bail!(open_failure::TranscodeOpenFailure(
                    self.transcode_http_error
                ));
            }
            bail!("mpv could not {action} this file (error {code}).");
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
        let needs_embedded_tracks =
            self.selection
                .as_ref()
                .is_some_and(|(audio, sub, external)| {
                    audio.is_some() || (external.is_none() && sub.is_some())
                });
        if self.loaded
            && !ended
            && (!needs_embedded_tracks
                || self
                    .observed
                    .as_ref()
                    .is_none_or(|state| state.tracks.is_some() || self.video_presented))
            && let Some((audio, sub, external)) = self.selection.take()
        {
            if let Some(index) = audio
                && let Err(error) = self.select_audio(index)
            {
                self.track_warning = Some(error.to_string());
            }
            if let Some(url) = external {
                if self
                    .run_with_reply(
                        EXTERNAL_SUBTITLE_REPLY,
                        &["sub-add", url.as_str(), "select"],
                    )
                    .is_err()
                {
                    self.track_warning =
                        Some("The selected external subtitle could not be loaded.".into());
                }
            } else if let Err(error) = self.select_subtitle(sub) {
                self.track_warning = Some(error.to_string());
            }
        }
        if self.loaded && !ended {
            self.update_audio_output()?;
            if self.observed.is_none() {
                self.update_rtx();
            }
        }
        if self.hardware_video_required && self.video_presented && !ended {
            match self.string_property(c"hwdec-current").as_deref() {
                // The property can be unavailable while mpv configures or resets the decoder.
                Some("no") if self.number(c"video-out-params/w") > 0. => {
                    bail!(HardwareVideoDecoderUnavailable);
                }
                Some(name) if !name.is_empty() && name != "no" && !self.hardware_video_seen => {
                    if self.hardware_startup.frame_confirmed {
                        self.hardware_video_seen = true;
                        if self.hardware_startup.quiet_after_ready {
                            unsafe { (self.request_log)(self.handle.as_ptr(), c"warn".as_ptr()) };
                        } else {
                            self.finish_rtx_log_probe();
                        }
                    } else if !self.hardware_startup.frame_probe_pending {
                        // PLAYBACK_RESTART can be emitted for audio alone. Query the video
                        // output asynchronously so embedded rendering can keep servicing mpv.
                        self.hardware_startup.frame_probe_pending = unsafe {
                            (self.property_async)(
                                self.handle.as_ptr(),
                                HARDWARE_FRAME_REPLY,
                                c"video-frame-info/interlaced".as_ptr(),
                                FORMAT_FLAG,
                            ) >= 0
                        };
                    }
                }
                _ => {}
            }
        }
        ensure!(
            !ended || !self.hardware_video_required || self.hardware_video_seen,
            "Playback ended before mpv confirmed hardware video decoding."
        );
        let video_ready = !self.hardware_video_required || self.hardware_video_seen;
        let status = Status {
            ready: self.loaded
                && self.selection.is_none()
                && self.route_notice_ready()
                && video_ready,
            video_presented: self.video_presented && video_ready,
            video_format: self.video_format,
            rtx_hdr_active: self.rtx_hdr_active(),
            position: self.number(c"time-pos"),
            duration: self.number(c"duration"),
            buffered_end: self.number(c"demuxer-cache-time"),
            buffered_ranges: self.buffered_ranges(),
            paused: self.paused(),
            buffering: self.flag(c"paused-for-cache"),
            seeking: self.flag(c"seeking"),
            ended,
        };
        if inspect_shader && status.ready && !status.ended {
            self.probe_shader();
        }
        Ok(status)
    }

    pub fn route_notice_ready(&self) -> bool {
        self.fel.as_ref().is_none_or(|fel| fel.confirmed)
    }

    #[cfg(target_os = "linux")]
    fn handle_pipewire_bitstream_log(&mut self, prefix: &[u8], message: &str) -> Result<()> {
        if prefix == b"cplayer" && message.starts_with("AO: [") {
            self.pipewire_bitstream_opened = message.starts_with("AO: [pipewire] ")
                && message
                    .split_ascii_whitespace()
                    .last()
                    .is_some_and(is_bitstream);
        } else if prefix == b"ao/pipewire"
            && self.pipewire_bitstream_opened
            && message.starts_with("Error during playback:")
            && message.trim_end().ends_with("no target node available")
        {
            // PipeWire can accept the stream before WirePlumber rejects its encoded
            // format. mpv may be left waiting for an audio clock with no output.
            self.fall_back_to_pcm()?;
        }
        Ok(())
    }

    fn fall_back_to_pcm(&mut self) -> Result<()> {
        self.run(&["set", "audio-spdif", ""])?;
        self.passthrough_enabled = false;
        Ok(())
    }

    fn update_audio_output(&mut self) -> Result<()> {
        let output = self.string_property(c"audio-out-params/format");
        let silent = self.silent_audio_output();
        self.pcm_output = !silent && output.as_deref().is_some_and(|f| !f.starts_with("spdif"));
        let track_reconfiguring = self
            .observed
            .as_ref()
            .and_then(|state| state.audio_track_changed_at)
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2));
        if self.passthrough_enabled && (output.is_none() || silent || track_reconfiguring) {
            let input = self.string_property(c"audio-params/format");
            let decoder = self.string_property(c"current-tracks/audio/decoder");
            // A rejected bitstream may leave mpv waiting on an audio clock
            // with the old encoded input. Reopen that output as PCM in place.
            if self.audio_probe_pending == 0
                && bitstream_refused(
                    output.as_deref(),
                    input.as_deref(),
                    decoder.as_deref(),
                    silent,
                )
            {
                self.fall_back_to_pcm()?;
            } else if track_reconfiguring
                || output.is_none()
                || input.is_none()
                || input.as_deref().is_some_and(is_bitstream)
            {
                self.probe_missing_audio_output();
            }
        }
        if self.pcm_output
            && let Some((normalize, center)) = self.pcm_filters
        {
            let channels = if center {
                self.number(c"audio-params/channel-count")
            } else {
                0.
            };
            if center && self.observed.is_some() && channels <= 0. {
                return Ok(());
            }
            self.pcm_filters = None;
            if center && channels > 2. {
                self.run(&["af","add","lavfi=[pan=stereo|FL<FL+1.4*FC+0.707*BL+0.707*SL|FR<FR+1.4*FC+0.707*BR+0.707*SR]"])?;
            }
            if normalize {
                self.run(&["af", "add", "lavfi=[dynaudnorm=f=150:g=9]"])?;
            }
        }
        Ok(())
    }

    fn probe_missing_audio_output(&mut self) {
        if !self
            .observed
            .as_ref()
            .and_then(|state| state.tracks.as_ref())
            .is_some_and(|tracks| !tracks.audio.is_empty())
            || self.audio_probe_pending > 0
            || self
                .audio_probe_at
                .is_some_and(|at| at.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        // The audio properties may not notify observers when output setup
        // fails. Refresh them without blocking the embedded render thread.
        self.audio_probe_at = Some(Instant::now());
        for (index, name) in AUDIO_OUTPUT_PROPERTIES.into_iter().enumerate() {
            let result = unsafe {
                (self.property_async)(
                    self.handle.as_ptr(),
                    AUDIO_OUTPUT_REPLY + index as u64,
                    name.as_ptr(),
                    FORMAT_STRING,
                )
            };
            self.audio_probe_pending += usize::from(result >= 0);
        }
    }

    fn paused(&self) -> bool {
        self.flag(c"pause")
    }

    fn flag(&self, name: &CStr) -> bool {
        if let Some(observed) = &self.observed {
            return observed.flag(name);
        }
        let mut value = 0i32;
        unsafe {
            (self.property)(
                self.handle.as_ptr(),
                name.as_ptr(),
                FORMAT_FLAG,
                (&raw mut value).cast(),
            );
        }
        value != 0
    }

    fn buffered_ranges(&self) -> std::sync::Arc<[BufferedRange]> {
        if let Some(observed) = &self.observed {
            return observed.ranges.clone();
        }
        let mut node = Node {
            format: 0,
            value: NodeValue { integer: 0 },
        };
        unsafe {
            if (self.property)(
                self.handle.as_ptr(),
                c"demuxer-cache-state".as_ptr(),
                FORMAT_NODE,
                (&raw mut node).cast(),
            ) < 0
            {
                return Default::default();
            }
            let ranges = node_buffered_ranges(&node).into();
            (self.free_node)(&mut node);
            ranges
        }
    }

    fn string_property(&self, name: &CStr) -> Option<String> {
        if let Some(observed) = &self.observed {
            return observed.string(name).map(str::to_owned);
        }
        self.query_string_property(name)
    }

    fn query_string_property(&self, name: &CStr) -> Option<String> {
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

    /// Select embedded audio by the Jellyfin stream index without reopening the original file.
    pub fn select_audio(&self, index: i32) -> Result<()> {
        self.select_embedded("Audio", "audio", "aid", index)
    }

    fn select_embedded(
        &self,
        source_kind: &str,
        kind: &str,
        option: &str,
        index: i32,
    ) -> Result<()> {
        ensure!(
            !self.render_lease.source.is_server_sdr(),
            "Changing an embedded track on Jellyfin SDR playback requires a new stream."
        );
        // Jellyfin can number sidecars ahead of the original file streams. The file and
        // the server still agree on the order of embedded streams of each type.
        let mut server_indices: Vec<_> = self
            .render_lease
            .source
            .source
            .media_streams
            .iter()
            .flatten()
            .filter(|track| track.kind == source_kind && !track.is_external)
            .map(|track| track.index)
            .collect::<Option<Vec<_>>>()
            .context("The server did not identify every embedded track.")?;
        server_indices.sort_unstable();
        let mut native = match &self.observed {
            Some(state) => {
                let tracks = state
                    .tracks
                    .as_ref()
                    .context("mpv has not reported embedded tracks yet.")?;
                if kind == "audio" {
                    tracks.audio.clone()
                } else {
                    tracks.subtitles.clone()
                }
            }
            None => self.query_embedded_tracks(kind)?,
        };
        // A demuxer without ff-index exposes its tracks in native order.
        if native.iter().all(|track| track.ff_index.is_some()) {
            native.sort_by_key(|track| track.ff_index);
        }
        ensure!(
            native.len() == server_indices.len()
                && !server_indices.windows(2).any(|w| w[0] == w[1]),
            "Could not match the server’s {kind} tracks to this file."
        );
        let position = server_indices
            .binary_search(&index)
            .ok()
            .with_context(|| format!("The selected {kind} track is unavailable."))?;
        self.run(&["set", option, &native[position].id])
    }

    fn query_embedded_tracks(&self, kind: &str) -> Result<Vec<NativeTrack>> {
        let mut native = Vec::new();
        for n in 0..self.number(c"track-list/count") as usize {
            let property =
                |key| self.string_property(&CString::new(format!("track-list/{n}/{key}")).ok()?);
            if property("type").as_deref() != Some(kind)
                || property("external").as_deref() == Some("yes")
            {
                continue;
            }
            let id = property("id").context("mpv did not identify an embedded track.")?;
            let ff_index = property("ff-index").and_then(|s| s.parse::<u32>().ok());
            native.push(NativeTrack { ff_index, id });
        }
        Ok(native)
    }

    pub fn set_number(&self, name: &str, value: f64) -> Result<()> {
        self.run(&["set", name, &value.to_string()])
    }

    pub fn audio_output(&self) -> Option<String> {
        if self.silent_audio_output() {
            return Some("No audio device".into());
        }
        let format = self.string_property(c"audio-out-params/format")?;
        if format.starts_with("spdif") {
            return Some("Digital bitstream".into());
        }
        let layout = self.string_property(c"audio-out-params/channels");
        Some(layout.map_or_else(|| "PCM".into(), |channels| format!("PCM · {channels}")))
    }

    /// Whether the embedded renderer is currently using mpv's silent audio output.
    pub fn silent_audio_output(&self) -> bool {
        self.observed
            .as_ref()
            .and_then(|state| state.string(c"current-ao"))
            == Some("null")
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
        self.run(&["seek", &seconds.to_string(), "relative+exact"])
    }

    pub fn seek_to(&self, seconds: f64) -> Result<()> {
        self.run(&["seek", &seconds.to_string(), "absolute+exact"])
    }
}

fn node_buffered_ranges(node: &Node) -> Vec<BufferedRange> {
    node.field(b"seekable-ranges")
        .and_then(Node::array)
        .into_iter()
        .flatten()
        .filter_map(|range| {
            buffered_range(
                range.field(b"start")?.number()?,
                range.field(b"end")?.number()?,
            )
        })
        .collect()
}

fn stale_bitstream_input(format: Option<&str>, decoder: Option<&str>) -> bool {
    format.is_some_and(is_bitstream)
        && decoder.is_some_and(|d| !d.is_empty() && !d.starts_with("spdif_"))
}

fn is_bitstream(format: &str) -> bool {
    format.starts_with("spdif-")
}

fn bitstream_refused(
    output: Option<&str>,
    input: Option<&str>,
    decoder: Option<&str>,
    silent: bool,
) -> bool {
    (output.is_none() && stale_bitstream_input(input, decoder))
        || (silent && (output.is_some_and(is_bitstream) || input.is_some_and(is_bitstream)))
}

fn check(code: c_int) -> Result<()> {
    ensure!(code >= 0, "libmpv returned {code}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{RenderPasses, Shader, ShaderStatus, bitstream_refused, stale_bitstream_input};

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
        assert_eq!(large.shader_stats(&Shader::Fsrcnnx8, &names), None);
        assert_eq!(
            large
                .shader_stats(&Shader::Fsrcnnx16, &names)
                .map(|(status, _)| status),
            Some(ShaderStatus::Running {
                passes: 2,
                milliseconds: Some(0.3)
            })
        );

        let small: RenderPasses<'_> =
            serde_json::from_str(r#"{"fresh":[{"desc":"feature map 1","last":0}],"redraw":[]}"#)
                .unwrap();
        assert_eq!(small.shader_stats(&Shader::Fsrcnnx16, &names), None);
        assert_eq!(
            small
                .shader_stats(&Shader::Fsrcnnx8, &names)
                .map(|(status, _)| status),
            Some(ShaderStatus::Running {
                passes: 1,
                milliseconds: None
            })
        );
    }

    #[test]
    fn recognizes_opengl_shader_stages_in_combined_passes() {
        let passes: RenderPasses<'_> = serde_json::from_str(r#"{"fresh":[{"desc":"scale + user shader: feature map 1 (LUMA)","last":200000}],"redraw":[]}"#).unwrap();
        let names = vec!["feature map 1".into()];
        let (status, timings) = passes.shader_stats(&Shader::Fsrcnnx8, &names).unwrap();
        assert_eq!(
            status,
            ShaderStatus::Running {
                passes: 1,
                milliseconds: Some(0.2)
            }
        );
        assert_eq!(
            timings[0].description,
            "scale + user shader: feature map 1 (LUMA)"
        );
        assert_eq!(timings[0].nanoseconds, 200_000);
        assert_eq!(passes.shader_stats(&Shader::Fsrcnnx16, &names), None);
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

    #[test]
    fn preserves_negotiated_bitstream_and_retries_null_audio_as_pcm() {
        assert!(!bitstream_refused(
            Some("spdif-eac3"),
            Some("spdif-eac3"),
            Some("eac3"),
            false,
        ));
        assert!(bitstream_refused(
            Some("spdif-eac3"),
            Some("spdif-eac3"),
            Some("spdif_eac3"),
            true,
        ));
        assert!(!bitstream_refused(
            Some("float"),
            Some("floatp"),
            Some("eac3"),
            true,
        ));
    }
}
