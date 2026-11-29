use super::{
    BridgeError, Prepared, Title, Track, action, failure,
    offline::{self, LocalMedia},
};
use anyhow::{Result, ensure};
use jni::{
    JNIEnv,
    objects::{GlobalRef, JObject},
    sys::jlong,
};
use libloading::{Library, Symbol};
use rustyfin_core::{
    downloads::Coordinator,
    jellyfin::{MediaChoice, OriginalPlayback, Segment},
    preferences::{self, MpvSettings},
    session::{
        EndAction, PendingReport, ReportQueue, ResumeState, SessionReports, SessionRules,
        seek_position,
    },
};
use rustyfin_mpv::{Mpv, NumericProperty, OutputOptions};
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::PathBuf,
    ptr,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

type Handle = *mut c_void;

const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_DOUBLE: c_int = 5;

static SURFACES: OnceLock<Mutex<HashMap<u64, GlobalRef>>> = OnceLock::new();
static NEXT_SURFACE: AtomicU64 = AtomicU64::new(1);
static ANDROID_CONTEXT: OnceLock<GlobalRef> = OnceLock::new();

fn surfaces() -> &'static Mutex<HashMap<u64, GlobalRef>> {
    SURFACES.get_or_init(Mutex::default)
}

// FFmpeg's Android bridge retains access to the VM for platform codecs and audio.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_rustyfin_app_NativeSurface_configure(
    env: JNIEnv,
    _receiver: JObject,
    context: JObject,
) -> jni::sys::jboolean {
    let configure = || -> Result<()> {
        if ANDROID_CONTEXT.get().is_some() {
            return Ok(());
        }
        let vm = env.get_java_vm()?;
        let context = env.new_global_ref(context)?;
        unsafe {
            let ffmpeg = Library::new("libffmpeg.so").or_else(|_| Library::new("libavcodec.so"))?;
            type SetJni = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
            let set_vm: Symbol<SetJni> = ffmpeg.get(b"av_jni_set_java_vm")?;
            let set_context: Symbol<SetJni> = ffmpeg.get(b"av_jni_set_android_app_ctx")?;
            ensure!(set_vm(vm.get_java_vm_pointer().cast(), ptr::null_mut()) >= 0);
            ensure!(set_context(context.as_obj().as_raw().cast(), ptr::null_mut()) >= 0);
            // Keep the configured library loaded for the process.
            std::mem::forget(ffmpeg);
        }
        let _ = ANDROID_CONTEXT.set(context);
        Ok(())
    };
    u8::from(configure().is_ok())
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

// Android serializes all renderer entry points and explicit teardown on one executor.
// The client API is thread-safe, and this host does not use the libmpv render API.
unsafe impl Send for Renderer {}

impl Renderer {
    fn open(
        request: &OriginalPlayback,
        native: bool,
        surface: &GlobalRef,
        overlay: Option<&GlobalRef>,
    ) -> Result<Self> {
        let wid = |surface: &GlobalRef| (surface.as_obj().as_raw() as usize).to_string();
        let mut options = [
            ("msg-level", "all=no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("gpu-context", "android"),
            ("gpu-api", "opengl"),
            ("hwdec", if native { "mediacodec" } else { "no" }),
            ("vo", if native { "mediacodec_embed" } else { "gpu" }),
            ("idle", "yes"),
        ]
        .map(|(key, value)| (key.into(), value.into()))
        .to_vec();
        options.push(("wid".into(), wid(surface)));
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
            options.push(("android-osd-wid".into(), wid(overlay)));
            options.push(("vd-lavc-software-fallback".into(), "no".into()));
        }
        // The JNI refs outlive the renderer. Both packaged libraries use libmpv's v2 ABI.
        unsafe {
            Ok(Self(Mpv::initialize(
                Library::new("libmpv.so")?,
                request,
                &MpvSettings::default(),
                OutputOptions {
                    renderer_options: options,
                    shader_directory: Default::default(),
                    audio_device: "auto".into(),
                    buffer_seconds: Some(12),
                    allow_passthrough: false,
                    start_paused: true,
                    subtitle_size: 55,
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

#[derive(uniffi::Record)]
pub struct PlayerStatus {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub playing: bool,
    pub ended: bool,
    pub next: Option<Title>,
    pub offer_next: bool,
    pub sleep_at_end: bool,
    pub video_output: Option<String>,
    pub hardware_decoder: Option<String>,
    pub source_transfer: Option<String>,
    pub video_aspect: Option<f64>,
    pub audio_label: Option<String>,
    pub subtitle_label: String,
    pub track_warning: Option<String>,
}

#[derive(uniffi::Record)]
pub struct PlaybackTracks {
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
}

struct Session {
    renderer: Option<Renderer>,
    request: OriginalPlayback,
    rules: SessionRules,
    reports: SessionReports,
    worker: Option<ReportQueue>,
    preference: Option<(PathBuf, MediaChoice)>,
    track_warning: Option<String>,
    segments: Vec<Segment>,
    next: Option<Title>,
    offline: Option<LocalMedia>,
    downloads: Coordinator,
    surfaces: Option<(u64, Option<u64>)>,
    surface_refs: Option<(GlobalRef, Option<GlobalRef>)>,
    native: bool,
    renderer_ready: bool,
    rendered: bool,
    played: bool,
    ended: bool,
    natural_end: bool,
    advance: bool,
    sleep_at_end: bool,
    foreground: bool,
    user_paused: bool,
    controls_visible: bool,
    position: f64,
    duration: f64,
}

impl Session {
    fn paused(&self) -> bool {
        self.user_paused || !self.foreground
    }

    fn apply_pause(&self) -> Result<()> {
        if let Some(renderer) = &self.renderer {
            renderer
                .0
                .set_paused(self.paused() || !self.renderer_ready)?;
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
        let report = self
            .reports
            .observe(self.rendered, self.position, self.paused(), now);
        self.send(report);
        if self.played
            && !self.ended
            && let Some(local) = &self.offline
        {
            offline::checkpoint(&mut self.downloads, local, self.position, false, false)?;
        }
        Ok(())
    }

    fn detach_video(&mut self) {
        if self.rendered && !self.ended {
            let position = self
                .renderer
                .as_ref()
                .and_then(|mpv| mpv.read::<f64>(c"time-pos", MPV_FORMAT_DOUBLE))
                .filter(|position| position.is_finite())
                .unwrap_or(self.position);
            self.position =
                ResumeState::capture(self.request.seekable, position, self.paused()).position;
        }
        // MediaCodec and the OSD release their Surface references during mpv destruction.
        self.renderer.take();
        self.surface_refs.take();
        self.surfaces = None;
        self.renderer_ready = false;
        self.rendered = false;
    }

    fn finish(&mut self) -> Result<Option<ReportQueue>> {
        self.detach_video();
        self.ended = true;
        let report = self.reports.finish(self.position, self.paused());
        self.send(report);
        if std::mem::take(&mut self.played)
            && let Some(local) = &self.offline
        {
            offline::checkpoint(
                &mut self.downloads,
                local,
                self.position,
                self.natural_end,
                true,
            )?;
        }
        Ok(self.worker.take())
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
            renderer.0.set_numeric(
                NumericProperty::SubtitlePosition,
                if self.controls_visible { 80.0 } else { 100.0 },
            )?;
        }
        Ok(())
    }

    fn offer_next(&self) -> bool {
        self.rules.offer_next_during_credits(
            self.next.is_some(),
            self.sleep_at_end,
            self.position,
            self.duration,
            &self.segments,
        )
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
    pub fn player(&self, native: bool) -> Arc<Player> {
        let request = self.request.clone();
        Arc::new(Player(Mutex::new(Session {
            renderer: None,
            rules: SessionRules::default(),
            reports: SessionReports::new(request.reporter.clone()),
            worker: None,
            preference: self.preference.clone(),
            track_warning: self.warning.clone(),
            segments: self.segments.clone(),
            next: self.next.clone(),
            offline: self.offline.clone(),
            downloads: Coordinator::default(),
            position: request.resume,
            request,
            surfaces: None,
            surface_refs: None,
            native,
            renderer_ready: false,
            rendered: false,
            played: false,
            ended: false,
            natural_end: false,
            advance: false,
            sleep_at_end: false,
            foreground: false,
            user_paused: false,
            controls_visible: true,
            duration: 0.0,
        })))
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
        if session.ended {
            return Ok(());
        }
        if session.native != overlay.is_some() {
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
        if session.surfaces == Some((token, overlay))
            && let Some(renderer) = &session.renderer
        {
            return action(resize(renderer), "Could not resize the video surface.");
        }
        session.detach_video();
        let (surface, overlay_surface) = {
            let refs = surfaces().lock().unwrap();
            let get = |key| {
                refs.get(&key)
                    .cloned()
                    .ok_or_else(|| failure("A playback surface was released."))
            };
            (get(token)?, overlay.map(get).transpose()?)
        };
        let mut request = session.request.clone();
        request.resume = session.position;
        let mut renderer = action(
            Renderer::open(&request, session.native, &surface, overlay_surface.as_ref()),
            "Android could not initialize the selected libmpv output.",
        )?;
        action(resize(&renderer), "Could not size the playback surfaces.")?;
        action(renderer.0.load(), "Could not open the original file.")?;
        session.renderer = Some(renderer);
        session.surfaces = Some((token, overlay));
        session.surface_refs = Some((surface, overlay_surface));
        action(
            session.place_subtitles(),
            "Could not update subtitle placement.",
        )
    }

    pub fn detach_surface(&self, token: u64) {
        let mut session = self.0.lock().unwrap();
        if session
            .surfaces
            .is_some_and(|(video, overlay)| video == token || overlay == Some(token))
        {
            session.detach_video();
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

    pub fn show_controls(&self, visible: bool) -> Result<(), BridgeError> {
        let mut session = self.0.lock().unwrap();
        session.controls_visible = visible;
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
        action(
            session.active_player()?.select_audio(index),
            "The selected audio track is unavailable.",
        )?;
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
        action(
            session.active_player()?.select_subtitle(index),
            "The selected subtitles are unavailable.",
        )?;
        session.request.subtitle_index = index;
        session.request.external_subtitle = None;
        session.request.subtitle_track = track;
        session.save_tracks(|choice| choice.subtitle = index.or(Some(-1)))?;
        action(
            session.place_subtitles(),
            "Could not update subtitle placement.",
        )
    }

    pub fn seek(&self, seconds: f64) -> Result<(), BridgeError> {
        let session = self.0.lock().unwrap();
        if session.request.seekable
            && session.renderer_ready
            && let Some(renderer) = &session.renderer
        {
            action(
                seek_position(seconds).and_then(|at| renderer.0.seek_to(at)),
                "Seek failed.",
            )?;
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
        if session.offer_next() && session.rules.claim_end() {
            session.detach_video();
            session.ended = true;
            session.advance = true;
        }
    }

    pub fn poll(&self) -> Result<PlayerStatus, BridgeError> {
        let mut session = self.0.lock().unwrap();
        if !session.ended
            && let Some(renderer) = &mut session.renderer
        {
            let frame = action(
                renderer.0.poll(false),
                "libmpv could not play this original file or its selected tracks.",
            )?;
            if let Some(warning) = renderer.0.track_warning.take() {
                session.track_warning = Some(warning);
            }
            if frame.ready && !session.renderer_ready {
                session.renderer_ready = true;
                action(session.apply_pause(), "Could not start playback.")?;
            }
            session.rendered = frame.ready && frame.video_presented;
            if frame.duration.is_finite() && frame.duration > 0.0 {
                session.duration = frame.duration;
            }
            if frame.ended {
                let advance = session.next.is_some();
                let sleep = session.sleep_at_end;
                if let Some(end) = session.rules.on_end(advance, false, sleep) {
                    session.ended = true;
                    session.natural_end = true;
                    session.advance = end == EndAction::Advance;
                    session.position = session.position.max(session.duration);
                }
            } else if session.rendered && frame.position.is_finite() && frame.position >= 0.0 {
                session.position = frame.position;
            }
            if !session.ended {
                action(session.observe(), "Could not save offline progress.")?;
            }
        }
        let renderer = session.renderer.as_ref();
        Ok(PlayerStatus {
            position: session.position,
            duration: session.duration,
            paused: session.paused(),
            playing: session.rendered,
            ended: session.ended,
            next: if session.advance {
                session.next.clone()
            } else {
                None
            },
            offer_next: session.offer_next(),
            sleep_at_end: session.sleep_at_end,
            video_output: renderer.and_then(|mpv| mpv.text(c"current-vo")),
            hardware_decoder: renderer.and_then(|mpv| mpv.text(c"hwdec-current")),
            source_transfer: renderer.and_then(|mpv| mpv.text(c"video-params/gamma")),
            video_aspect: renderer
                .and_then(|mpv| mpv.read(c"video-params/aspect", MPV_FORMAT_DOUBLE)),
            audio_label: session.request.audio_index.and_then(|index| {
                session
                    .request
                    .source
                    .media_streams
                    .iter()
                    .flatten()
                    .find(|stream| stream.kind == "Audio" && stream.index == Some(index))
                    .and_then(Track::from_stream)
                    .map(|track| track.name)
            }),
            subtitle_label: session
                .request
                .subtitle_index
                .and_then(|_| session.request.subtitle_track.as_ref())
                .and_then(Track::from_stream)
                .map_or_else(|| "Off".into(), |track| track.name),
            track_warning: session.track_warning.take(),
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
