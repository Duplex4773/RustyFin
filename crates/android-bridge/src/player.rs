use super::{
    BridgeError, OnlinePlayback, Prepared, Title, Track, action, failure,
    offline::{self, LocalMedia},
};

mod ambient;
mod letterbox;
mod stream;
use anyhow::{Result, ensure};
use jni::{
    JNIEnv,
    objects::{GlobalRef, JObject},
    sys::jlong,
};
use libloading::{Library, Symbol};
use rustyfin_core::{
    buffering::{RemoteQuality, range_to_duration},
    downloads::Coordinator,
    jellyfin::{Chapter, Item, MediaChoice, OriginalPlayback, Segment, Server, hdr::VideoFacts, trickplay},
    preferences::{self, MpvSettings, Shader},
    session::{
        EndAction, PendingReport, PlaybackAdjustments, ReportQueue, ResumeCheckpoint, ResumeState,
        SessionReports, SessionRules, playback_volume, seek_position,
    },
};
use rustyfin_mpv::{HardwareVideoDecoderUnavailable, Metric, Mpv, NumericProperty, OutputOptions, Status, VideoDecoderUnavailable};
use std::{
    collections::{HashMap, VecDeque},
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::{Path, PathBuf},
    ptr,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use stream::{OpeningStream, PendingStream, StreamPreference, StreamQuality};

type Handle = *mut c_void;

const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_DOUBLE: c_int = 5;

static SURFACES: OnceLock<Mutex<HashMap<u64, GlobalRef>>> = OnceLock::new();
static NEXT_SURFACE: AtomicU64 = AtomicU64::new(1);
static ANDROID_CONTEXT: Mutex<Option<AndroidContext>> = Mutex::new(None);
static HDR_MPV: OnceLock<Option<Library>> = OnceLock::new();

struct AndroidContext {
    vm: jni::JavaVM,
    context: GlobalRef,
    _ffmpeg: Library,
    prototype: bool,
}

fn surfaces() -> &'static Mutex<HashMap<u64, GlobalRef>> {
    SURFACES.get_or_init(Mutex::default)
}

fn ffmpeg_library() -> Result<(Library, bool), libloading::Error> {
    unsafe {
        Library::new("libavcodec.so")
            .map(|library| (library, false))
            .or_else(|_| Library::new("libffmpeg.so").map(|library| (library, true)))
    }
}

fn configure_ffmpeg(ffmpeg: &Library, vm: &jni::JavaVM, context: &GlobalRef) -> Result<()> {
    unsafe {
        type SetJni = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
        let set_vm: Symbol<SetJni> = ffmpeg.get(b"av_jni_set_java_vm")?;
        let set_context: Symbol<SetJni> = ffmpeg.get(b"av_jni_set_android_app_ctx")?;
        ensure!(set_vm(vm.get_java_vm_pointer().cast(), ptr::null_mut()) >= 0);
        ensure!(set_context(context.as_obj().as_raw().cast(), ptr::null_mut()) >= 0);
    }
    Ok(())
}

fn native_hdr_library() -> Option<(&'static str, bool)> {
    let context = ANDROID_CONTEXT.lock().unwrap();
    let context = context.as_ref()?;
    if context.prototype {
        return Some(("libmpv.so", true));
    }
    // The companion uses its own FFmpeg build and a different SONAME from stock mpv.
    HDR_MPV
        .get_or_init(|| unsafe {
            let ffmpeg = Library::new("libffmpeg.so").ok()?;
            configure_ffmpeg(&ffmpeg, &context.vm, &context.context).ok()?;
            Library::new("libhdr.so").ok()
        })
        .as_ref()
        .map(|_| ("libhdr.so", false))
}

#[uniffi::export]
pub fn software_video_decoders(names: Vec<String>) -> Option<Vec<String>> {
    let (library, _) = ffmpeg_library().ok()?;
    type FindDecoder = unsafe extern "C" fn(*const c_char) -> *const c_void;
    let find_decoder: Symbol<FindDecoder> =
        unsafe { library.get(b"avcodec_find_decoder_by_name") }.ok()?;
    Some(
        names
            .into_iter()
            .filter(|name| {
                CString::new(name.as_str())
                    .is_ok_and(|name| unsafe { !find_decoder(name.as_ptr()).is_null() })
            })
            .collect(),
    )
}

// FFmpeg's Android bridge retains access to the VM for platform codecs and audio.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_rustyfin_app_NativeSurface_configure(
    env: JNIEnv,
    _receiver: JObject,
    context: JObject,
) -> jni::sys::jboolean {
    let configure = || -> Result<()> {
        let mut configured = ANDROID_CONTEXT.lock().unwrap();
        if configured.is_some() {
            return Ok(());
        }
        let vm = env.get_java_vm()?;
        let context = env.new_global_ref(context)?;
        let (ffmpeg, prototype) = ffmpeg_library()?;
        configure_ffmpeg(&ffmpeg, &vm, &context)?;
        *configured = Some(AndroidContext { vm, context, _ffmpeg: ffmpeg, prototype });
        Ok(())
    };
    u8::from(configure().is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_rustyfin_app_NativeSurface_nativeHdrAvailable(
    _env: JNIEnv,
    _receiver: JObject,
) -> jni::sys::jboolean {
    u8::from(native_hdr_library().is_some())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_rustyfin_app_NativeSurface_retain(
    env: JNIEnv,
    _receiver: JObject,
    surface: JObject,
) -> jlong {
    let Ok(reference) = env.new_global_ref(surface) else {
        return 0;
    };
    let id = NEXT_SURFACE.fetch_add(1, Ordering::Relaxed);
    surfaces().lock().unwrap().insert(id, reference);
    id as jlong
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_rustyfin_app_NativeSurface_release(
    _env: JNIEnv,
    _receiver: JObject,
    token: jlong,
) {
    surfaces().lock().unwrap().remove(&(token as u64));
}

struct Renderer(Mpv);

#[derive(Clone, Copy)]
enum VideoOutput {
    Gpu { hardware: bool },
    DolbyVisionSdr,
    Native { library: &'static str },
}

impl VideoOutput {
    fn for_request(request: &OriginalPlayback, native: bool, hardware: bool) -> Self {
        let facts =
            VideoFacts::from_streams(request.source.media_streams.as_deref().unwrap_or(&[]));
        if !request.is_server_sdr()
            && facts.dolby.is_some_and(|dolby| {
                dolby.profile() == Some(5)
                    || (dolby.profile().is_none() && dolby.base_layer().is_none())
            })
        {
            // Profile 5 needs its RPU for color conversion. Keep it with the software decoder
            // and let libplacebo reshape the Dolby Vision signal before mapping it to SDR.
            Self::DolbyVisionSdr
        } else if native
            && hardware
            && let Some((library, prototype)) = native_hdr_library()
            && (prototype
                || (!request.is_server_sdr() && crate::native_hdr_format(&request.source).is_some()))
        {
            Self::Native { library }
        } else {
            Self::Gpu { hardware }
        }
    }

    fn mpv_name(self) -> &'static str {
        match self {
            Self::Gpu { .. } => "gpu",
            Self::DolbyVisionSdr => "gpu-next",
            Self::Native { .. } => "mediacodec_embed",
        }
    }

    fn hwdec(self, server_sdr: bool) -> &'static str {
        match self {
            // A replacement Jellyfin stream can open a different size on the
            // same Surface. Avoid its direct MediaCodec texture on this path.
            Self::Gpu { hardware: true } if server_sdr => "mediacodec-copy",
            // Prefer the SurfaceTexture path. mpv can try copy-back or software
            // if the codec or the device cannot use it.
            Self::Gpu { hardware: true } => "mediacodec,mediacodec-copy",
            Self::Gpu { hardware: false } | Self::DolbyVisionSdr => "no",
            Self::Native { .. } => "mediacodec",
        }
    }

    fn is_native(self) -> bool {
        matches!(self, Self::Native { .. })
    }

    fn requires_hardware(self) -> bool {
        matches!(self, Self::Gpu { hardware: true })
    }
}

// Android serializes all renderer entry points and explicit teardown on one executor.
// The client API is thread-safe, and this host does not use the libmpv render API.
unsafe impl Send for Renderer {}

impl Renderer {
    fn open(
        request: &OriginalPlayback,
        output: VideoOutput,
        surface: &GlobalRef,
        overlay: Option<&GlobalRef>,
        shader_directory: &Path,
        shader: PlayerShader,
        subtitle_size: u32,
    ) -> Result<Self> {
        let mut options = [
            ("msg-level", "all=no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("gpu-context", "android"),
            ("gpu-api", "opengl"),
            ("hwdec", output.hwdec(request.is_server_sdr())),
            ("hwdec-codecs", "h264,hevc,mpeg4,mpeg2video,vp8,vp9,av1"),
            ("vo", output.mpv_name()),
            ("idle", "yes"),
        ]
        .map(|(key, value)| (key.into(), value.into()))
        .to_vec();
        options.push(("wid".into(), window_id(surface)));
        if matches!(output, VideoOutput::DolbyVisionSdr) {
            options.extend([
                ("target-prim".into(), "bt.709".into()),
                ("target-trc".into(), "srgb".into()),
                ("target-colorspace-hint".into(), "no".into()),
            ]);
        }
        if request.resume > 0.0
            && request.format.eq_ignore_ascii_case("mkv")
            && request.subtitle_index.is_some()
            && request.external_subtitle.is_none()
        {
            // A new renderer can seek past the start of a cue while it is still visible.
            options.extend([
                ("demuxer-mkv-subtitle-preroll".into(), "yes".into()),
                ("demuxer-mkv-subtitle-preroll-secs".into(), "30".into()),
            ]);
        }
        if let Some(overlay) = overlay {
            options.push(("android-osd-wid".into(), window_id(overlay)));
            options.push(("vd-lavc-software-fallback".into(), "no".into()));
        }
        let initialize = if output.requires_hardware() {
            Mpv::initialize_hardware_video
        } else {
            Mpv::initialize
        };
        let library = match output {
            VideoOutput::Native { library } => library,
            _ => "libmpv.so",
        };
        // The JNI refs outlive the renderer. Both packaged libraries use libmpv's v2 ABI.
        unsafe {
            Ok(Self(initialize(
                Library::new(library)?,
                request,
                &MpvSettings {
                    shader: shader.shared(),
                    ..MpvSettings::default()
                },
                OutputOptions {
                    renderer_options: options,
                    shader_directory: shader_directory.to_path_buf(),
                    audio_device: "auto".into(),
                    buffer_seconds: Some(12),
                    allow_passthrough: false,
                    start_paused: true,
                    subtitle_size,
                    profile7_fel: None,
                },
            )?))
        }
    }

    fn property(&self, name: &CStr, value: &str) -> Result<()> {
        type Set = unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int;
        let (handle, lib) = self.0.render_context_inputs();
        let value = CString::new(value)?;
        unsafe {
            let setter: Symbol<Set> = lib.get(b"mpv_set_property_string")?;
            ensure!(setter(handle, name.as_ptr(), value.as_ptr()) >= 0);
        }
        Ok(())
    }

    fn read<T: Default>(&self, name: &CStr, format: c_int) -> Option<T> {
        type Get = unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
        let (handle, lib) = self.0.render_context_inputs();
        let mut value = T::default();
        unsafe {
            let getter: Symbol<Get> = lib.get(b"mpv_get_property").ok()?;
            (getter(
                handle,
                name.as_ptr(),
                format,
                ptr::from_mut(&mut value).cast(),
            ) >= 0)
                .then_some(value)
        }
    }

    fn text(&self, name: &CStr) -> Option<String> {
        let (_, lib) = self.0.render_context_inputs();
        unsafe {
            let free: Symbol<unsafe extern "C" fn(*mut c_void)> = lib.get(b"mpv_free").ok()?;
            let data: *mut c_char = self.read(name, MPV_FORMAT_STRING)?;
            if data.is_null() {
                return None;
            }
            let value = CStr::from_ptr(data).to_string_lossy().into_owned();
            free(data.cast());
            Some(value)
        }
    }
}

fn window_id(surface: &GlobalRef) -> String {
    (surface.as_obj().as_raw() as usize).to_string()
}

#[derive(Clone, Copy, Default, PartialEq, uniffi::Enum)]
pub enum PlayerShader {
    #[default]
    Off,
    Sharpen,
    Soften,
}

impl PlayerShader {
    fn shared(self) -> Shader {
        match self {
            Self::Off => Shader::Off,
            Self::Sharpen => Shader::Sharpen,
            Self::Soften => Shader::Soften,
        }
    }

    fn install(self, directory: &Path) -> Result<()> {
        let bytes: &[u8] = match self {
            Self::Off => return Ok(()),
            Self::Sharpen => include_bytes!("../../../assets/shaders/sharpen.glsl"),
            Self::Soften => include_bytes!("../../../assets/shaders/soften.glsl"),
        };
        let name = self.shared().asset().expect("bundled shader");
        let path = directory.join(name);
        if std::fs::read(&path).ok().as_deref() != Some(bytes) {
            std::fs::create_dir_all(directory)?;
            std::fs::write(path, bytes)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PictureFraming {
    Fit,
    Fill,
    CropBars,
}

#[derive(Clone, Copy, uniffi::Record)]
pub struct PlaybackOptions {
    pub speed: f64,
    pub volume: f64,
    pub zoom: f64,
    pub framing: PictureFraming,
    pub audio_delay_ms: i32,
    pub subtitle_delay_ms: i32,
    pub shader: PlayerShader,
    pub performance: bool,
    pub autoplay: bool,
}

impl Default for PlaybackOptions {
    fn default() -> Self {
        let defaults = PlaybackAdjustments::default();
        Self {
            speed: defaults.speed,
            volume: 1.0,
            zoom: defaults.zoom,
            framing: PictureFraming::Fit,
            audio_delay_ms: defaults.audio_delay_ms,
            subtitle_delay_ms: defaults.subtitle_delay_ms,
            shader: PlayerShader::Off,
            performance: false,
            autoplay: true,
        }
    }
}

impl PlaybackOptions {
    fn adjustments(self) -> PlaybackAdjustments {
        PlaybackAdjustments {
            speed: self.speed,
            zoom: self.zoom,
            audio_delay_ms: self.audio_delay_ms,
            subtitle_delay_ms: self.subtitle_delay_ms,
            ..PlaybackAdjustments::default()
        }
    }

    fn apply(self, old: Self, mpv: &Mpv) -> Result<()> {
        let current = self.adjustments();
        let previous = old.adjustments();
        for (property, value, before) in [
            (NumericProperty::Speed, current.speed, previous.speed),
            (
                NumericProperty::AudioDelay,
                current.audio_delay_seconds(),
                previous.audio_delay_seconds(),
            ),
            (
                NumericProperty::SubtitleDelay,
                current.subtitle_delay_seconds(),
                previous.subtitle_delay_seconds(),
            ),
        ] {
            if value != before {
                mpv.set_numeric(property, value)?;
            }
        }
        if self.volume != old.volume {
            mpv.set_volume(self.volume)?;
        }
        if current.zoom != previous.zoom {
            mpv.set_numeric(NumericProperty::VideoZoom, current.zoom.log2())?;
        }
        let fill = self.framing == PictureFraming::Fill;
        if fill != (old.framing == PictureFraming::Fill) {
            mpv.set_number("panscan", if fill { 1.0 } else { 0.0 })?;
        }
        Ok(())
    }
}

#[derive(uniffi::Record)]
pub struct ChapterCue {
    pub name: Option<String>,
    pub position: f64,
}

#[derive(uniffi::Record)]
pub struct PlaybackInfo {
    pub seekable: bool,
    pub can_apply_series_tracks: bool,
    pub has_seek_previews: bool,
    pub native_output: bool,
    pub native_hdr_format: Option<crate::NativeHdrFormat>,
    pub dolby_vision_sdr: bool,
    pub chapters: Vec<ChapterCue>,
    pub previous: Option<Title>,
    pub next: Option<Title>,
}

#[derive(uniffi::Record)]
pub struct SeekThumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

struct PreviewSheet {
    source: String,
    key: trickplay::Sheet,
    image: image::RgbImage,
}

#[derive(uniffi::Record)]
pub struct PlaybackMetrics {
    pub size: Option<String>,
    pub fps: Option<String>,
    pub decoder: Option<String>,
    pub dropped: Option<String>,
    pub decoder_dropped: Option<String>,
    pub buffer: Option<String>,
}

#[derive(uniffi::Record)]
pub struct PlaybackBufferRange {
    pub start: f64,
    pub end: f64,
}

#[derive(uniffi::Record)]
pub struct VideoRect {
    pub viewport_width: i32,
    pub viewport_height: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl VideoRect {
    fn parse(value: &str) -> Option<Self> {
        let values = value.split(':').map(str::parse).collect::<Result<Vec<i32>, _>>().ok()?;
        let &[viewport_width, viewport_height, left, top, right, bottom] = values.as_slice() else {
            return None;
        };
        (viewport_width > 0 && viewport_height > 0 && right > left && bottom > top).then_some(Self {
            viewport_width, viewport_height, left, top, right, bottom,
        })
    }
}

#[test]
fn native_video_rect_accepts_clipped_coordinates_and_rejects_invalid_bounds() {
    let rect = VideoRect::parse("1920:1080:-200:0:2120:1080").unwrap();
    assert_eq!((rect.viewport_width, rect.left, rect.right), (1920, -200, 2120));
    assert!(VideoRect::parse("1920:1080:100:0:99:0").is_none());
    assert!(VideoRect::parse("0:1080:0:0:1920:1080").is_none());
    assert!(VideoRect::parse("1920:1080:0:0:1920").is_none());
}

#[derive(uniffi::Record)]
pub struct PlayerStatus {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub playing: bool,
    pub buffering: bool,
    pub ended: bool,
    pub next: Option<Title>,
    pub offer_next: bool,
    pub intro_end: Option<f64>,
    pub sleep_at_end: bool,
    pub video_output: Option<String>,
    pub hardware_decoder: Option<String>,
    pub source_transfer: Option<String>,
    pub video_aspect: Option<f64>,
    pub native_video_rect: Option<VideoRect>,
    pub renderer_target_transfer: Option<String>,
    pub audio_label: Option<String>,
    pub subtitle_label: String,
    pub track_warning: Option<String>,
    pub quality: StreamQuality,
    pub options: PlaybackOptions,
    pub speed_boost: bool,
    pub queue: Vec<Title>,
    pub buffered_ranges: Vec<PlaybackBufferRange>,
    pub metrics: Option<PlaybackMetrics>,
}

#[derive(uniffi::Record)]
pub struct PlaybackTracks {
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
}

struct Session {
    renderer: Option<Renderer>,
    request: OriginalPlayback,
    online: Option<Arc<OnlinePlayback>>,
    transcode: Option<super::StreamTranscode>,
    stream_preference: StreamPreference,
    decoder_retry_attempted: bool,
    pending_stream: Option<PendingStream>,
    previous_stream: Option<OpeningStream>,
    remote_quality: RemoteQuality,
    rules: SessionRules,
    resume_checkpoint: ResumeCheckpoint,
    reports: SessionReports,
    worker: Option<ReportQueue>,
    preference: Option<(PathBuf, MediaChoice)>,
    track_warning: Option<String>,
    title: Title,
    chapters: Vec<Chapter>,
    segments: Vec<Segment>,
    previous: Option<Title>,
    next: Option<Title>,
    queue: VecDeque<Title>,
    options: PlaybackOptions,
    letterbox_crop: Option<String>,
    letterbox_scan: Option<(u8, Instant)>,
    preview_sheet: Arc<Mutex<Option<PreviewSheet>>>,
    shader_directory: PathBuf,
    subtitle_size: u32,
    offline: Option<LocalMedia>,
    downloads: Coordinator,
    surfaces: Option<(u64, Option<u64>)>,
    surface_size: (u32, u32),
    surface_refs: Option<(GlobalRef, Option<GlobalRef>)>,
    surface_opened_at: Instant,
    output: VideoOutput,
    renderer_ready: bool,
    rendered: bool,
    played: bool,
    ended: bool,
    natural_end: bool,
    advance_to: Option<Title>,
    sleep_at_end: bool,
    foreground: bool,
    user_paused: bool,
    speed_boost: bool,
    subtitle_position: f64,
    native_caption_to_restore: Option<i32>,
    position: f64,
    duration: f64,
}

impl Session {
    fn apply_options(&mut self, options: PlaybackOptions) -> Result<(), BridgeError> {
        self.apply_options_with_native_crop(options, None)
    }

    fn apply_options_with_native_crop(
        &mut self,
        mut options: PlaybackOptions,
        native_crop: Option<String>,
    ) -> Result<(), BridgeError> {
        let session = self;
        action(
            options.adjustments().validate(),
            "This playback setting is out of range.",
        )?;
        if !(0.25..=3.0).contains(&options.speed)
            || !(1.0..=2.0).contains(&options.zoom)
            || !(-5_000..=5_000).contains(&options.audio_delay_ms)
            || !(-5_000..=5_000).contains(&options.subtitle_delay_ms)
        {
            return Err(failure("This playback setting is out of range."));
        }
        options.volume = action(playback_volume(options.volume), "Invalid volume.")?;
        if session.output.is_native() {
            options.shader = PlayerShader::Off;
        }
        let old = session.options;
        let framing_changed = options.framing != old.framing;
        let crop = if framing_changed && options.framing == PictureFraming::CropBars {
            let renderer = session.renderer.as_ref().filter(|_| session.rendered)
                .ok_or_else(|| failure("Wait for a video frame before cropping the bars."))?;
            let crop = if session.output.is_native() {
                native_crop
            } else {
                action(letterbox::detect(renderer), "Could not read this video frame for cropping.")?
            };
            Some(crop.ok_or_else(|| failure("No clear top and bottom bars found. Try a brighter scene."))?)
        } else {
            None
        };
        if options.shader != old.shader {
            action(
                options.shader.install(&session.shader_directory),
                "Could not load the bundled shader.",
            )?;
        }
        let mut applied = options;
        let mut previous = old;
        if session.speed_boost {
            applied.speed = 2.0;
            previous.speed = 2.0;
        }
        if let Some(renderer) = &mut session.renderer {
            action(
                applied.apply(previous, &renderer.0),
                "Could not change the playback setting.",
            )?;
            if framing_changed && (crop.is_some() || old.framing == PictureFraming::CropBars)
                && let Err(error) = renderer.property(c"video-crop", crop.as_deref().unwrap_or(""))
            {
                let _ = previous.apply(applied, &renderer.0);
                return action(Err(error), "Could not change the video crop.");
            }
            if options.shader != old.shader {
                action(
                    renderer.0.set_shader(options.shader.shared()),
                    "Could not change the shader.",
                )?;
            }
        }
        if framing_changed {
            session.letterbox_crop = crop;
        }
        session.options = options;
        Ok(())
    }

    fn scan_letterbox(&mut self, now: Instant) {
        let Some((remaining, next_sample)) = self.letterbox_scan else {
            return;
        };
        if now < next_sample {
            return;
        }
        let options = PlaybackOptions { framing: PictureFraming::CropBars, ..self.options };
        self.letterbox_scan = if self.apply_options(options).is_err() && remaining > 1 {
            Some((remaining - 1, now + Duration::from_secs(2)))
        } else {
            None
        };
    }

    fn poll_renderer(&mut self) -> Result<Option<Status>, BridgeError> {
        let Some(surface) = self.surfaces.filter(|_| !self.ended) else {
            return Ok(None);
        };
        let Some(renderer) = &mut self.renderer else {
            return Ok(None);
        };
        if self.options.performance {
            renderer.0.probe_performance();
        }
        let frame = renderer.0.poll(self.options.shader != PlayerShader::Off);
        if let Some(warning) = renderer.0.track_warning.take() {
            self.track_warning = Some(warning);
        }
        if self.previous_stream.as_ref().is_some_and(|opening| opening.failed(&frame, self.request.audio_only)) {
            self.restore_stream(surface)?;
            return Ok(None);
        }
        if frame.as_ref().is_err_and(|error| {
            error.is::<VideoDecoderUnavailable>() || error.is::<HardwareVideoDecoderUnavailable>()
        }) {
            if self.retry_decoder()? {
                self.rendered = false;
                return Ok(None);
            }
            if self.offline.is_some() && self.output.requires_hardware() {
                return Err(failure(
                    "Hardware decoding could not open this saved video. Use Software only in Video playback settings.",
                ));
            }
        }
        if frame.as_ref().is_ok_and(|frame| frame.ready) && !self.renderer_ready {
            self.renderer_ready = true;
            if self.apply_pause().is_err() {
                if self.previous_stream.is_some() {
                    self.restore_stream(surface)?;
                    return Ok(None);
                }
                return Err(failure("Could not start playback."));
            }
        }
        action(
            frame.map(Some),
            "libmpv could not play the selected stream or tracks.",
        )
    }

    fn paused(&self) -> bool {
        self.user_paused || !self.foreground
    }

    fn series_context(&self) -> Option<(&Server, &Item)> {
        let context = if let Some(online) = &self.online {
            (&online.owner, &online.item)
        } else {
            let local = self.offline.as_ref()
                .filter(|local| local.download.transcode_codec().is_none())?;
            (&local.owner, &local.download.item)
        };
        (context.1.kind == "Episode" && context.1.series_id.is_some()).then_some(context)
    }

    fn apply_pause(&mut self) -> Result<()> {
        if self.paused() {
            self.set_speed_boost(false)?;
            self.remote_quality.reset_samples();
        }
        if let Some(renderer) = &self.renderer {
            renderer
                .0
                .set_paused(self.paused() || !self.renderer_ready)?;
        }
        Ok(())
    }

    fn set_speed_boost(&mut self, boost: bool) -> Result<()> {
        if self.speed_boost != boost {
            if let Some(renderer) = &self.renderer {
                let speed = if boost { 2.0 } else { self.options.speed };
                renderer.0.set_numeric(NumericProperty::Speed, speed)?;
            }
            self.speed_boost = boost;
        }
        Ok(())
    }

    fn send(&mut self, report: Option<PendingReport>) {
        if let Some(report) = report {
            let worker = self.worker.get_or_insert_with(|| ReportQueue::new(|| {}));
            let _ = worker.submit(report);
        }
    }

    fn observe(&mut self) -> Result<()> {
        let now = Instant::now();
        if self.rendered && !self.played {
            self.downloads.started(now);
            self.played = true;
        }
        if self.rendered {
            self.resume_checkpoint.observe(self.position);
        }
        let position = self.resume_checkpoint.position(self.position);
        let report = self.reports.observe(self.rendered, position, self.paused(), now);
        self.send(report);
        if self.played
            && !self.ended
            && let Some(local) = &self.offline
        {
            offline::checkpoint(&mut self.downloads, local, position, false, false)?;
        }
        Ok(())
    }

    fn detach_video(&mut self, keep_decoder: bool) {
        let _ = self.set_speed_boost(false);
        if self.rendered && !self.ended {
            let position = self
                .renderer
                .as_ref()
                .and_then(|mpv| mpv.read::<f64>(c"time-pos", MPV_FORMAT_DOUBLE))
                .filter(|position| position.is_finite())
                .unwrap_or(self.position);
            self.position =
                ResumeState::capture(self.request.seekable, position, self.paused()).position;
            if keep_decoder && self.output.is_native() && self.request.external_subtitle.is_none() {
                self.native_caption_to_restore = self.request.subtitle_index.filter(|_| {
                    self.renderer.as_ref().is_some_and(|renderer| {
                        renderer.read::<f64>(c"sub-start", MPV_FORMAT_DOUBLE).is_some()
                    })
                });
            }
        }
        if !keep_decoder {
            self.native_caption_to_restore = None;
        }
        let parked = keep_decoder && self.renderer.as_ref().is_some_and(|renderer| {
            if renderer.0.set_paused(true).is_err() {
                return false;
            }
            if self.output.is_native() {
                // The native fork tears down just the MediaCodec video chain when wid
                // is cleared. Keep the demuxer and embedded subtitle decoder alive.
                renderer.property(c"options/wid", "-1").is_ok()
                    && renderer.property(c"options/android-osd-wid", "-1").is_ok()
            } else {
                renderer.property(c"vo", "null").is_ok()
            }
        });
        if !parked {
            // MediaCodec and the OSD release their surfaces during renderer destruction.
            self.renderer.take();
            self.surface_refs.take();
        }
        self.surfaces = None;
        self.renderer_ready = false;
        self.rendered = false;
        self.remote_quality.reset_samples();
    }

    fn finish(&mut self) -> Result<Option<ReportQueue>> {
        self.pending_stream = None;
        self.detach_video(false);
        self.ended = true;
        let position = self.resume_checkpoint.position(self.position);
        let report = if let Some(opening) = self.previous_stream.take() {
            opening.finish_previous()
        } else {
            self.reports.finish(position, self.paused())
        };
        self.send(report);
        if std::mem::take(&mut self.played)
            && let Some(local) = &self.offline
        {
            offline::checkpoint(
                &mut self.downloads,
                local,
                position,
                self.natural_end,
                true,
            )?;
        }
        Ok(self.worker.take())
    }

    fn restore_native_caption(&mut self) {
        // The native fork seeks on Surface rebind. Wait for the replacement
        // frame before checking whether that seek cleared the active cue.
        if self.surface_opened_at.elapsed() < Duration::from_millis(500) {
            return;
        }
        let Some(index) = self.native_caption_to_restore.take() else {
            return;
        };
        let Some(renderer) = &self.renderer else {
            return;
        };
        if self.request.subtitle_index != Some(index)
            || self.request.external_subtitle.is_some()
            || renderer.read::<f64>(c"sub-start", MPV_FORMAT_DOUBLE).is_some()
        {
            return;
        }
        let restored = renderer.0.select_subtitle(Some(index))
            .and_then(|()| renderer.0.select_subtitle(None))
            .and_then(|()| renderer.0.select_subtitle(Some(index)));
        if let Err(error) = restored {
            self.track_warning = Some(error.to_string());
        }
    }

    fn place_subtitles(&self) -> Result<()> {
        let codec = self
            .request
            .subtitle_track
            .as_ref()
            .and_then(|track| track.codec.as_deref());
        if let Some(renderer) = &self.renderer
            && matches!(
                codec,
                Some("subrip" | "srt" | "webvtt" | "vtt" | "mov_text")
            )
        {
            renderer
                .0
                .set_numeric(NumericProperty::SubtitlePosition, self.subtitle_position)?;
        }
        Ok(())
    }

    fn offer_next(&self) -> bool {
        self.rules.offer_next_during_credits(
            self.next_candidate().is_some(),
            self.sleep_at_end,
            self.position,
            self.duration,
            &self.segments,
        )
    }

    fn next_candidate(&self) -> Option<Title> {
        self.queue.front().or(self.next.as_ref()).cloned()
    }

    fn advance_to(&mut self, title: Title) {
        self.queue.retain(|queued| queued.key != title.key);
        self.advance_to = Some(title);
    }

    fn play_episode(&mut self, title: Title) {
        if !self.ended && self.rules.claim_end() {
            self.detach_video(false);
            self.ended = true;
            self.advance_to(title);
        }
    }

    fn active_player(&self) -> Result<&Mpv, BridgeError> {
        self.renderer
            .as_ref()
            .filter(|_| self.renderer_ready && !self.ended)
            .map(|renderer| &renderer.0)
            .ok_or_else(|| failure("Wait for playback to be ready before switching tracks."))
    }

    fn save_tracks(&mut self, update: impl FnOnce(&mut MediaChoice)) -> Result<(), BridgeError> {
        if let Some((path, choice)) = &mut self.preference {
            update(choice);
            action(
                preferences::save(path, choice),
                "Could not save the selected tracks.",
            )?;
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[derive(uniffi::Object)]
pub struct Player(Mutex<Session>);

#[uniffi::export]
impl Prepared {
    pub fn player(
        &self,
        native: bool,
        hardware: bool,
        options: Option<PlaybackOptions>,
        default_framing: PictureFraming,
        shader_directory: String,
        queue: Vec<Title>,
        chapter: Option<u32>,
    ) -> Result<Arc<Player>, BridgeError> {
        let mut request = self.request.clone();
        let resume_checkpoint = if let Some(index) = chapter {
            let cue = self.chapters.get(index as usize).filter(|_| request.seekable)
                .ok_or_else(|| failure("This chapter is unavailable for the selected edition."))?;
            request.resume = cue.start_seconds();
            ResumeCheckpoint::default()
        } else if request.seekable {
            let (position, checkpoint) = self.playback_defaults.resume_rewind.start(request.resume);
            request.resume = position;
            checkpoint
        } else {
            ResumeCheckpoint::default()
        };
        let output = VideoOutput::for_request(&request, native, hardware);
        let mut chapters = self.chapters.clone();
        chapters.sort_by_key(|chapter| chapter.start_position_ticks);
        let mut options = options.unwrap_or_else(|| PlaybackOptions {
            autoplay: self.playback_defaults.autoplay,
            performance: self.playback_defaults.performance,
            ..PlaybackOptions::default()
        });
        // A new title starts with the device preference. Each source needs its own crop.
        let scan_letterbox = !output.is_native() && default_framing == PictureFraming::CropBars;
        options.framing = if default_framing == PictureFraming::Fill {
            PictureFraming::Fill
        } else {
            PictureFraming::Fit
        };
        options.zoom = 1.0;
        Ok(Arc::new(Player(Mutex::new(Session {
            renderer: None,
            online: self.online.clone(),
            transcode: self.transcode,
            stream_preference: StreamPreference::default(),
            decoder_retry_attempted: false,
            pending_stream: None,
            previous_stream: None,
            remote_quality: RemoteQuality::default(),
            rules: SessionRules::default(),
            resume_checkpoint,
            reports: SessionReports::new(request.reporter.clone()),
            worker: None,
            preference: self.preference.clone(),
            track_warning: self.warning.clone(),
            title: self.title.clone(),
            chapters,
            segments: self.segments.clone(),
            previous: self.previous.clone(),
            next: self.next.clone(),
            queue: queue.into(),
            options,
            letterbox_crop: None,
            letterbox_scan: scan_letterbox.then(|| (3, Instant::now())),
            preview_sheet: Arc::default(),
            shader_directory: PathBuf::from(shader_directory),
            subtitle_size: self.playback_defaults.subtitle_size,
            offline: self.offline.clone(),
            downloads: Coordinator::default(),
            position: request.resume,
            request,
            surfaces: None,
            surface_size: (0, 0),
            surface_refs: None,
            surface_opened_at: Instant::now(),
            output,
            renderer_ready: false,
            rendered: false,
            played: false,
            ended: false,
            natural_end: false,
            advance_to: None,
            sleep_at_end: false,
            foreground: false,
            user_paused: false,
            speed_boost: false,
            subtitle_position: 80.0,
            native_caption_to_restore: None,
            duration: 0.0,
        }))))
    }
}

impl Session {
    fn attach_video(
        &mut self,
        ids: (u64, Option<u64>),
        size: (u32, u32),
    ) -> Result<(), BridgeError> {
        let (token, overlay) = ids;
        let (width, height) = size;
        if self.ended {
            return Ok(());
        }
        if self.output.is_native() != overlay.is_some() {
            return Err(failure(
                "The native video and subtitle surfaces must be attached together.",
            ));
        }
        let resize = |renderer: &Renderer| -> Result<()> {
            let size = format!("{width}x{height}");
            renderer.property(c"android-surface-size", &size)?;
            if overlay.is_some() {
                renderer.property(c"android-osd-surface-size", &size)?;
            }
            Ok(())
        };
        if self.surfaces == Some(ids)
            && let Some(renderer) = &self.renderer
        {
            if self.surface_size != size {
                action(resize(renderer), "Could not resize the video surface.")?;
                self.surface_size = size;
            }
            return Ok(());
        }
        if self.surfaces.is_some() {
            self.detach_video(true);
        }
        self.surface_size = size;
        self.surface_opened_at = Instant::now();
        let (surface, overlay_surface) = {
            let refs = surfaces().lock().unwrap();
            let get = |key| {
                refs.get(&key)
                    .cloned()
                    .ok_or_else(|| failure("A playback surface was released."))
            };
            (get(token)?, overlay.map(get).transpose()?)
        };
        if let Some(renderer) = &self.renderer {
            let restore_position = self.played && self.request.seekable
                && (self.user_paused || self.output.is_native());
            let rebound = resize(renderer).and_then(|()| {
                // The native fork can restore the video chain once both windows
                // are available. Set the subtitle window before attaching video.
                if let Some(overlay) = &overlay_surface {
                    renderer.property(c"options/android-osd-wid", &window_id(overlay))?;
                }
                renderer.property(c"options/wid", &window_id(&surface))?;
                if !self.output.is_native() {
                    renderer.property(c"vo", self.output.mpv_name())?;
                }
                // The renderer's own refresh may use a buffered packet timestamp.
                if restore_position {
                    renderer.0.seek_to(self.position)?;
                }
                Ok(())
            });
            if rebound.is_ok() {
                // Keep the previous JNI reference until mpv has accepted the replacement.
                self.surface_refs = Some((surface, overlay_surface));
                self.surfaces = Some(ids);
                return Ok(());
            }
            self.detach_video(false);
        }
        let mut request = self.request.clone();
        request.resume = self.position;
        let shader = if self.output.is_native() {
            PlayerShader::Off
        } else {
            self.options.shader
        };
        action(
            shader.install(&self.shader_directory),
            "Could not load the bundled shader.",
        )?;
        let mut renderer = action(
            Renderer::open(
                &request,
                self.output,
                &surface,
                overlay_surface.as_ref(),
                &self.shader_directory,
                shader,
                self.subtitle_size,
            ),
            "Android could not initialize the selected libmpv output.",
        )?;
        action(resize(&renderer), "Could not size the playback surfaces.")?;
        if let Some(crop) = &self.letterbox_crop {
            action(renderer.property(c"video-crop", crop), "Could not restore the video crop.")?;
        }
        action(
            self.options.apply(
                PlaybackOptions::default(),
                &renderer.0,
            ),
            "Could not restore playback settings.",
        )?;
        action(renderer.0.load(), "Could not open the selected stream.")?;
        self.renderer = Some(renderer);
        self.surfaces = Some(ids);
        self.surface_refs = Some((surface, overlay_surface));
        action(
            self.place_subtitles(),
            "Could not update subtitle placement.",
        )
    }
}

#[uniffi::export]
impl Player {
    pub fn attach_surface(
        &self,
        token: u64,
        overlay: Option<u64>,
        width: u32,
        height: u32,
    ) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        let surfaces = (token, overlay);
        match session.attach_video(surfaces, (width, height)) {
            Err(_) if session.previous_stream.is_some() => session.restore_stream(surfaces),
            result => result,
        }
    }

    pub fn detach_surface(&self, token: u64) {
        let mut session = self.0.lock().unwrap();
        if session
            .surfaces
            .is_some_and(|(video, overlay)| video == token || overlay == Some(token))
        {
            session.detach_video(true);
        }
    }

    pub fn foreground(&self, active: bool) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        session.foreground = active;
        action(
            session.apply_pause(),
            "Could not update the playback state.",
        )
    }

    pub fn toggle_pause(&self) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        session.user_paused = !session.user_paused;
        action(
            session.apply_pause(),
            "Could not update the playback state.",
        )
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        session.user_paused = paused;
        action(
            session.apply_pause(),
            "Could not update the playback state.",
        )
    }

    pub fn hold_speed(&self, hold: bool) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        let boost = hold && session.renderer_ready && !session.paused() && !session.ended;
        action(
            session.set_speed_boost(boost),
            "Could not change playback speed.",
        )
    }

    pub fn info(&self) -> PlaybackInfo {
        let session = self.0.lock().unwrap();
        PlaybackInfo {
            seekable: session.request.seekable,
            can_apply_series_tracks: session.series_context().is_some(),
            has_seek_previews: session.online.as_ref().is_some_and(|online| {
                online
                    .item
                    .trickplay_frame(&session.request.source.id, 0.0, 240)
                    .is_some()
            }),
            native_output: session.output.is_native(),
            native_hdr_format: crate::native_hdr_format(&session.request.source),
            dolby_vision_sdr: matches!(session.output, VideoOutput::DolbyVisionSdr),
            chapters: session
                .chapters
                .iter()
                .map(|chapter| ChapterCue {
                    name: chapter.name.clone(),
                    position: chapter.start_seconds(),
                })
                .collect(),
            previous: session.previous.clone(),
            next: session.next.clone(),
        }
    }

    pub fn seek_thumbnail(&self, seconds: f64) -> Option<SeekThumbnail> {
        let (online, source, frame, cache) = {
            let session = self.0.lock().unwrap();
            let online = session.online.clone()?;
            let source = session.request.source.id.clone();
            let frame = online.item.seek_preview(&source, seconds, 240).tile?;
            (online, source, frame, Arc::clone(&session.preview_sheet))
        };
        // Keep the sheet fetch and decode off the renderer's lock.
        let mut cache = cache.lock().ok()?;
        if cache
            .as_ref()
            .is_none_or(|cached| cached.source != source || cached.key != frame.sheet)
        {
            let image = online
                .owner
                .trickplay_sheet(&online.item.id, &source, frame.sheet)
                .ok()?;
            *cache = Some(PreviewSheet {
                source,
                key: frame.sheet,
                image,
            });
        }
        let tile = frame.crop(&cache.as_ref()?.image).ok()?.into_buffer();
        if tile.width() > 1280 || tile.height() > 720 {
            return None;
        }
        Some(SeekThumbnail {
            width: tile.width(),
            height: tile.height(),
            bgra: tile.into_raw(),
        })
    }

    pub fn options(&self) -> PlaybackOptions {
        self.0.lock().unwrap().options
    }

    pub fn set_options(&self, options: PlaybackOptions) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        if options.zoom != session.options.zoom {
            session.letterbox_scan = None;
        }
        session.apply_options(options)
    }

    pub fn set_framing(&self, framing: PictureFraming) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        session.letterbox_scan = None;
        let options = PlaybackOptions { framing, zoom: 1.0, ..session.options };
        session.apply_options(options)
    }

    pub fn set_native_crop(&self, rgba: Vec<u8>, width: u32, height: u32) -> Result<bool, BridgeError> {
        let mut session = self.0.lock().unwrap();
        if !session.output.is_native() || session.options.framing == PictureFraming::CropBars {
            return Ok(false);
        }
        let Some(renderer) = session.renderer.as_ref().filter(|_| session.rendered) else {
            return Ok(false);
        };
        let dimension = |key| renderer.read::<i64>(key, letterbox::MPV_FORMAT_INT64);
        let (Some(source_width), Some(source_height)) =
            (dimension(c"video-params/w"), dimension(c"video-params/h")) else {
                return Ok(false);
            };
        if source_width <= 0 || source_height <= 0
            || dimension(c"video-params/rotate").unwrap_or(0) != 0
            || dimension(c"video-params/crop-w").is_some_and(|w| w != source_width)
            || dimension(c"video-params/crop-h").is_some_and(|h| h != source_height)
        {
            return Ok(false);
        }

        let stride = width as usize * 4;
        let Some(trim) = crate::letterbox::symmetric_bars(&rgba, width as usize, height as usize, stride) else {
            return Ok(false);
        };
        let trim = trim as i64 * source_height / i64::from(height);
        if trim == 0 {
            return Ok(false);
        }
        let crop = format!("{source_width}x{}+0+{trim}", source_height - 2 * trim);
        let options = PlaybackOptions { framing: PictureFraming::CropBars, zoom: 1.0, ..session.options };
        session.apply_options_with_native_crop(options, Some(crop))?;
        Ok(true)
    }

    pub fn set_subtitle_position(&self, position: f64) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        if !position.is_finite() {
            return Err(failure("Invalid subtitle position."));
        }
        session.subtitle_position = position.clamp(0.0, 100.0);
        action(
            session.place_subtitles(),
            "Could not update subtitle placement.",
        )
    }

    pub fn tracks(&self) -> PlaybackTracks {
        let session = self.0.lock().unwrap();
        let (audio, subtitles) = session
            .request
            .source
            .media_streams
            .iter()
            .flatten()
            .filter(|track| !track.is_external)
            .filter_map(Track::from_stream)
            .partition(|track| track.kind == "Audio");
        PlaybackTracks { audio, subtitles }
    }

    pub fn change_audio(&self, index: i32) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        if session.transcode.is_some() {
            action(
                session.request.source.selected_audio(Some(index)),
                "The selected audio track is unavailable.",
            )?;
            return session.switch_sdr_tracks(|choice| choice.audio = Some(index));
        }
        action(
            session.active_player()?.select_audio(index),
            "The selected audio track is unavailable.",
        )?;
        if session.request.audio_index != Some(index) {
            session.pending_stream = None;
        }
        session.request.audio_index = Some(index);
        session.save_tracks(|choice| choice.audio = Some(index))
    }

    pub fn change_embedded_subtitle(&self, index: Option<i32>) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        let track = index.and_then(|index| {
            session
                .request
                .source
                .media_streams
                .iter()
                .flatten()
                .find(|track| {
                    track.kind == "Subtitle" && !track.is_external && track.index == Some(index)
                })
                .cloned()
        });
        if index.is_some() && track.is_none() {
            return Err(failure("This embedded subtitle track is unavailable."));
        }
        if session.transcode.is_some() {
            return session
                .switch_sdr_tracks(|choice| choice.subtitle = index.or(Some(-1)));
        }
        action(
            session.active_player()?.select_subtitle(index),
            "The selected subtitles are unavailable.",
        )?;
        if session.request.subtitle_index != index {
            session.pending_stream = None;
        }
        session.request.subtitle_index = index;
        session.request.external_subtitle = None;
        session.request.subtitle_track = track;
        session.save_tracks(|choice| choice.subtitle = index.or(Some(-1)))?;
        action(
            session.place_subtitles(),
            "Could not update subtitle placement.",
        )
    }

    pub fn change_quality(&self, preference: StreamPreference) -> Result<(), BridgeError> {
        self.0.lock().unwrap().set_stream_preference(preference)
    }

    pub fn apply_series_tracks(&self) -> Result<(), BridgeError> {
        let session = self.0.lock().unwrap();
        session.active_player()?;
        if session.stream_changing() {
            return Err(failure("Wait for the new stream before saving tracks."));
        }
        let (owner, item) = session.series_context()
            .ok_or_else(|| failure("Series track settings are unavailable for this title."))?;
        action(
            owner.save_series_tracks(
                item, &session.request.source, session.request.audio_index,
                session.request.subtitle_index.or(Some(-1)),
            ),
            "Could not save audio and subtitles for this series.",
        )
    }

    pub fn seek(&self, seconds: f64) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        if session.request.seekable
            && session.renderer_ready
            && let Some(renderer) = &session.renderer
        {
            action(
                seek_position(seconds).and_then(|at| renderer.0.seek_to(at)),
                "Seek failed.",
            )?;
            session.resume_checkpoint = ResumeCheckpoint::default();
            session.remote_quality.after_seek(Instant::now());
        }
        Ok(())
    }

    pub fn seek_chapter(&self, position: f64, forward: bool) -> Result<(), BridgeError> {
        let target = {
            let session = self.0.lock().unwrap();
            let navigation =
                rustyfin_core::timeline::chapter_navigation(&session.chapters, position);
            let index = if forward {
                navigation.next
            } else {
                navigation.previous
            };
            index.map(|index| session.chapters[index].start_seconds())
        };
        if let Some(seconds) = target {
            self.seek(seconds)?;
        }
        Ok(())
    }

    pub fn set_sleep_at_end(&self, value: bool) {
        self.0.lock().unwrap().sleep_at_end = value;
    }

    pub fn watch_credits(&self) {
        self.0.lock().unwrap().rules.watch_credits();
    }

    pub fn play_next(&self) {
        let mut session = self.0.lock().unwrap();
        if let Some(next) = session.next_candidate() {
            session.play_episode(next);
        }
    }

    pub fn play_previous(&self) {
        let mut session = self.0.lock().unwrap();
        if let Some(previous) = session.previous.clone() {
            session.play_episode(previous);
        }
    }

    pub fn choose_episode(&self, title: Title, enqueue: bool) {
        let mut session = self.0.lock().unwrap();
        let queued = session.queue.iter().any(|row| row.key == title.key);
        if session.ended
            || (title.kind != "Episode" && !queued)
            || title.key.origin != session.title.key.origin
            || title.key == session.title.key
        {
            return;
        }
        if enqueue {
            if session.queue.iter().all(|queued| queued.key != title.key) {
                session.queue.push_back(title);
            }
        } else {
            session.play_episode(title);
        }
    }

    pub fn remove_queued_episode(&self, title: Title) {
        self.0
            .lock()
            .unwrap()
            .queue
            .retain(|queued| queued.key != title.key);
    }

    pub fn poll(&self) -> Result<PlayerStatus, BridgeError> {
        let mut session = self.0.lock().unwrap();
        let performance = session.options.performance;
        let mut buffering = false;
        let mut buffered_ranges = Vec::new();
        if session.decoder_retry_pending() && session.foreground {
            session.apply_pending_stream()?;
        }
        let frame = if session.decoder_retry_pending() { None } else { session.poll_renderer()? };
        if let Some(frame) = frame {
            buffering = frame.buffering;
            session.rendered = frame.ready
                && (session.request.audio_only || frame.video_presented)
                && (session.previous_stream.is_none() || (!frame.seeking && !frame.ended));
            if session.rendered {
                session.confirm_stream();
                if !frame.seeking && !frame.buffering {
                    session.restore_native_caption();
                    session.scan_letterbox(Instant::now());
                }
            }
            if frame.duration.is_finite() && frame.duration > 0.0 {
                session.duration = frame.duration;
            }
            // Older mpv builds can report only the end of the current read-ahead window.
            let fallback = frame
                .buffered_ranges
                .is_empty()
                .then_some((frame.position, frame.buffered_end));
            buffered_ranges.extend(
                frame
                    .buffered_ranges
                    .iter()
                    .copied()
                    .chain(fallback)
                    .filter_map(|(start, end)| range_to_duration(start, end, session.duration))
                    .map(|(start, end)| PlaybackBufferRange { start, end }),
            );
            if frame.ended {
                let advance = session.options.autoplay && session.next.is_some();
                let queued = !session.queue.is_empty();
                let sleep = session.sleep_at_end;
                if let Some(end) = session.rules.on_end(advance, queued, sleep) {
                    session.ended = true;
                    session.natural_end = true;
                    if end == EndAction::Advance
                        && let Some(next) = session.next_candidate()
                    {
                        session.advance_to(next);
                    }
                    session.position = session.position.max(session.duration);
                }
            } else if session.rendered && frame.position.is_finite() && frame.position >= 0.0 {
                session.position = frame.position;
            }
            if !session.ended {
                action(session.observe(), "Could not save offline progress.")?;
                session.observe_remote_quality(&frame, Instant::now());
                if session.foreground && session.rendered && !frame.seeking {
                    session.apply_pending_stream()?;
                }
            }
        }
        let track_warning = session.track_warning.take();
        let renderer = session.renderer.as_ref();
        let (request, _) = session.confirmed_stream();
        let source_transfer = renderer.and_then(|mpv| mpv.text(c"video-params/gamma"));
        let renderer_target_transfer = renderer.and_then(|mpv| mpv.text(c"video-target-params/gamma"));
        let quality = session.quality(source_transfer.as_deref(), renderer_target_transfer.as_deref());
        Ok(PlayerStatus {
            position: session.position,
            duration: session.duration,
            paused: session.paused(),
            playing: session.rendered,
            buffering: buffering || session.decoder_retry_pending(),
            ended: session.ended,
            next: session.advance_to.clone(),
            offer_next: session.offer_next(),
            intro_end: session.segments.iter()
                .find(|segment| segment.kind == "Intro" && segment.active(session.position))
                .map(|segment| rustyfin_core::timeline::seconds_from_ticks(segment.end_ticks).min(session.duration))
                .filter(|end| *end > session.position),
            sleep_at_end: session.sleep_at_end,
            video_output: renderer.and_then(|mpv| mpv.text(c"current-vo")),
            hardware_decoder: renderer.and_then(|mpv| mpv.text(c"hwdec-current")),
            source_transfer,
            video_aspect: renderer
                .and_then(|mpv| mpv.read(c"video-params/aspect", MPV_FORMAT_DOUBLE)),
            native_video_rect: renderer.filter(|_| session.output.is_native())
                .and_then(|mpv| mpv.text(c"android-video-rect"))
                .and_then(|value| VideoRect::parse(&value)),
            renderer_target_transfer,
            audio_label: request.audio_index.and_then(|index| {
                request
                    .source
                    .media_streams
                    .iter()
                    .flatten()
                    .find(|stream| stream.kind == "Audio" && stream.index == Some(index))
                    .and_then(Track::from_stream)
                    .map(|track| track.name)
            }),
            subtitle_label: request
                .subtitle_track
                .as_ref()
                .and_then(Track::from_stream)
                .map_or_else(|| "Off".into(), |track| track.name),
            track_warning,
            quality,
            options: session.options,
            speed_boost: session.speed_boost,
            queue: session.queue.iter().cloned().collect(),
            buffered_ranges,
            metrics: renderer.filter(|_| performance).map(|renderer| {
                let metric = |key| renderer.0.metric(key).map(str::to_owned);
                PlaybackMetrics {
                    size: metric(Metric::Width)
                        .zip(metric(Metric::Height))
                        .map(|(w, h)| format!("{w} × {h}")),
                    fps: metric(Metric::SourceFps),
                    decoder: metric(Metric::Decoder),
                    dropped: metric(Metric::DroppedFrames),
                    decoder_dropped: renderer.text(c"decoder-frame-drop-count"),
                    buffer: metric(Metric::BufferDuration),
                }
            }),
        })
    }

    pub fn stop(&self) -> Result<(), BridgeError> {
        let reports = action(
            self.0.lock().unwrap().finish(),
            "Could not save offline progress.",
        )?;
        if reports.is_some_and(|reports| !reports.finish()) {
            return Err(failure("Jellyfin did not confirm every playback report."));
        }
        Ok(())
    }
}
