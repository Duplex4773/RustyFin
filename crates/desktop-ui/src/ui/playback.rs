pub(super) use rustyfin_core::buffering::BITRATE_LIMITS;
use rustyfin_core::buffering::RemoteQualitySample;
use super::captions::Captions;
use super::*;
use crate::{
    jellyfin::{
        MediaChoice, PlaybackLimits, PlaybackPolicy, PlaybackRequest, Segment, VideoResolution,
    },
    preferences::{self, Shader},
};
use rustyfin_core::session::{SessionRules, StreamReplacement};
use std::{collections::VecDeque, num::NonZeroU32};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayerMenu {
    #[default]
    Settings,
    Speed,
    Zoom,
    Shaders,
    Quality,
    Timer,
    AudioOutput,
    AudioSync,
    SubtitleSync,
    PlaybackDetails,
    Audio,
    Subtitles,
    Chapters,
    Episodes,
    EpisodeSeasons,
    Queue,
    Info,
}

impl PlayerMenu {
    pub(super) fn episode_drawer(self) -> bool {
        matches!(self, Self::Episodes | Self::EpisodeSeasons)
    }
}

pub(super) struct MenuFocus {
    pub scope: FocusHandle,
    pub current: FocusHandle,
    pub close: FocusHandle,
    launchers: [FocusHandle; 5],
    pub volume: FocusHandle,
    pub timeline: FocusHandle,
    pub play_pause: FocusHandle,
    pub episode_transport: [FocusHandle; 2],
    pub fullscreen: FocusHandle,
    pub next: FocusHandle,
    pub credits: FocusHandle,
    pub rows: std::cell::RefCell<Vec<FocusHandle>>,
    pub scroll: ScrollHandle,
    pub entering: std::cell::Cell<bool>,
    pub selected: std::cell::Cell<bool>,
    pub origin: PlayerMenu,
    pub settings_row: PlayerMenu,
}

impl MenuFocus {
    pub fn new(cx: &mut Context<Library>) -> Self {
        Self {
            scope: cx.focus_handle(),
            // GPUI uses the tab-stop setting from the tracked handle.
            current: cx.focus_handle().tab_stop(true),
            close: cx.focus_handle().tab_stop(true),
            launchers: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            volume: cx.focus_handle().tab_stop(true),
            timeline: cx.focus_handle().tab_stop(true),
            play_pause: cx.focus_handle().tab_stop(true),
            episode_transport: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            fullscreen: cx.focus_handle().tab_stop(true),
            next: cx.focus_handle().tab_stop(true),
            credits: cx.focus_handle().tab_stop(true),
            rows: Default::default(),
            scroll: ScrollHandle::new(),
            entering: Default::default(),
            selected: Default::default(),
            origin: PlayerMenu::Settings,
            settings_row: PlayerMenu::Speed,
        }
    }

    pub fn launcher(&self, page: PlayerMenu) -> &FocusHandle {
        &self.launchers[match page {
            PlayerMenu::Subtitles => 1,
            PlayerMenu::Audio => 2,
            PlayerMenu::Episodes => 3,
            PlayerMenu::PlaybackDetails => 4,
            _ => 0,
        }]
    }

    pub fn reveal(&self, w: &Window, cx: &App, warning: bool, at_top: bool) {
        if let Some(index) = self
            .rows
            .borrow()
            .iter()
            .position(|row| row.contains_focused(w, cx))
        {
            let index = index + usize::from(warning);
            if at_top {
                self.scroll.scroll_to_top_of_item(index);
            } else {
                self.scroll.scroll_to_item(index);
            }
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct SeekRail(std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>);
impl SeekRail {
    pub fn measure(&self, hit: Bounds<Pixels>) -> Bounds<Pixels> {
        let inset = px(super::theme::SEEK_THUMB / 2.).min(hit.size.width / 2.);
        let rail = Bounds::new(
            hit.origin + point(inset, px(0.)),
            size(hit.size.width - inset * 2., hit.size.height),
        );
        self.0.set(Some(rail));
        rail
    }
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }
    pub fn fraction_at(&self, x: Pixels) -> Option<f32> {
        let rail = self.bounds()?;
        (rail.size.width > px(0.)).then(|| ((x - rail.left()) / rail.size.width).clamp(0., 1.))
    }
}

#[derive(Clone, Copy)]
pub(super) struct SubtitleStyleAdjustment {
    pub size: u16,
    pub opacity: Option<u8>,
}

impl Default for SubtitleStyleAdjustment {
    fn default() -> Self {
        Self {
            size: 100,
            opacity: None,
        }
    }
}

#[derive(Default)]
pub(super) struct Controls {
    pub segments: Vec<Segment>,
    pub lyrics: Vec<crate::jellyfin::Lyric>,
    pub mini: bool,
    pub source: String,
    pub choice: MediaChoice,
    pub hover: Option<f32>,
    pub seek_rail: SeekRail,
    pub volume_hovered: bool,
    pub animate_chrome: bool,
    pub remote_scrub: bool,
    pub lyric_scroll: ScrollHandle,
    pub lyric_line: Option<usize>,
    pub captions: Captions,
    pub subtitle_job: Option<(i32, Task<()>)>,
    pub subtitle_notice: String,
    pub native_subtitle_index: Option<i32>,
    pub queue: Option<VecDeque<Item>>,
    pub speed: f64,
    pub zoom: f64,
    pub delay: f64,
    pub subtitle_delay: f64,
    pub subtitle_style: SubtitleStyleAdjustment,
    pub menu: PlayerMenu,
    pub menu_page_motion: Option<(Instant, f32)>,
    pub menu_revealed_at: Option<Instant>,
    pub menu_closing: Option<(Instant, f32)>,
    pub episodes: super::episodes::EpisodeDrawer,
    pub next_episode: Option<Item>,
    pub previous_episode: Option<Item>,
    pub episode_hover: Option<(EpisodeDirection, Instant)>,
    pub episode_focus: Option<(EpisodeDirection, Instant)>,
    pub next_lookup_finished: bool,
    pub session: SessionRules,
    pub sleep: Option<Instant>,
    pub sleep_at_end: bool,
    pub warning: String,
    pub profile_notice: Option<(&'static str, Instant)>,
    pub remote_quality: rustyfin_core::buffering::RemoteQuality,
    pub stream_replacement: Option<PendingStreamReplacement>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EpisodeDirection {
    Previous,
    Next,
}
#[derive(Clone)]
pub(super) struct Retry {
    pub item: Item,
    pub choice: MediaChoice,
    pub resume: rustyfin_core::session::ResumeState,
    pub resume_checkpoint: rustyfin_core::session::ResumeCheckpoint,
    pub offline: Option<crate::jellyfin::offline::Download>,
    pub bitrate_limit: Option<NonZeroU32>,
}
pub(super) struct Prepared {
    item: Item,
    request: PlayRequest,
    choice: MediaChoice,
    segments: Vec<Segment>,
    lyrics: Vec<crate::jellyfin::Lyric>,
    warning: String,
    preference_warning: Option<crate::jellyfin::PlaybackWarning>,
}

#[derive(Clone, Copy)]
struct PlaybackAdjustmentState {
    panel_open: bool,
    menu: PlayerMenu,
    speed: f64,
    zoom: f64,
    delay: f64,
    subtitle_delay: f64,
    subtitle_style: SubtitleStyleAdjustment,
}

pub(super) struct PendingStreamReplacement {
    pub previous: StreamReplacement<Prepared>,
    adjustments: PlaybackAdjustmentState,
    track_choice: Option<MediaChoice>,
}

const PLAYBACK_POLICY: PlaybackPolicy = PlaybackPolicy::PreferOriginal;
pub(super) fn bitrate_limit_label(limit: NonZeroU32) -> String {
    let mbps = f64::from(limit.get()) / 1_000_000.;
    format!("Up to {mbps} Mbps")
}

#[derive(Clone, Copy)]
enum StreamChange {
    Tracks,
    Quality(Option<NonZeroU32>),
    Adaptive(NonZeroU32),
}

fn prefers_transcoding(
    source: &crate::jellyfin::Source,
    prefs: &preferences::DesktopSettings,
) -> bool {
    let mut video = source
        .media_streams
        .iter()
        .flatten()
        .filter(|stream| stream.kind == "Video" && !stream.is_attached_pic);
    let selected = video
        .clone()
        .find(|stream| stream.is_default)
        .or_else(|| video.next());
    match selected.and_then(|stream| stream.codec.as_deref()) {
        Some(codec) if codec.eq_ignore_ascii_case("av1") => prefs.video.transcoding.force_av1,
        Some(codec) if codec.eq_ignore_ascii_case("hevc") || codec.eq_ignore_ascii_case("h265") => {
            prefs.video.transcoding.force_hevc
        }
        _ => false,
    }
}

fn prepare(
    server: &Server,
    item: Item,
    position: Option<f64>,
    prefs: preferences::DesktopSettings,
    selected: crate::jellyfin::PlaybackSelection,
    output: crate::player::PlaybackOutput,
    policy: PlaybackPolicy,
    display_limit: Option<VideoResolution>,
) -> Result<Prepared> {
    let crate::jellyfin::PreparedMedia {
        mut choice,
        item,
        request,
        segments,
        lyrics,
        warning: preference_warning,
    } = server.prepare_playback_with_stream_limits(
        item,
        position,
        selected,
        crate::jellyfin::PlaybackOptions {
            policy,
            transcode_codec: prefs.video.transcoding.codec,
        },
        PlaybackLimits {
            display: display_limit,
            remote_bitrate: prefs.network.remote_streaming_bitrate,
            detect_remote: !matches!(policy, PlaybackPolicy::RequireCappedServerSdr(_)),
        },
        |source| {
            prefers_transcoding(source, &prefs)
                || crate::hardware_codecs::preflight(source)
                    == crate::hardware_codecs::Support::Unsupported
        },
    )?;
    let mut request = match request {
        PlaybackRequest::Original(original) => PlayRequest::try_from(original)?,
        PlaybackRequest::ServerSdr(sdr) => PlayRequest::from_server_sdr(sdr),
    };
    request.manual_bitrate_limit = match policy {
        PlaybackPolicy::RequireCappedServerSdr(limit) => Some(limit),
        _ => None,
    };
    let mut prefs = prefs;
    if (choice.subtitle.is_some_and(|index| index >= 0) || request.source.series_subtitle)
        && request
            .subtitle_track
            .as_ref()
            .is_some_and(|t| t.bitmap_subtitle() && !t.is_external)
    {
        prefs.video.windows_dolby = false;
    }
    crate::player::prepare_route(&mut request, output, &prefs);
    request.allow_passthrough = prefs.playback.passthrough;
    request.subtitle_size = prefs.playback.subtitle_size;
    let mut warning = String::new();
    let native = request.route.native_profile().is_some();
    if let Some(reason) = request
        .subtitle_track
        .as_ref()
        .and_then(|t| crate::jellyfin::subtitle_limitation(t, native))
    {
        warning = reason.to_owned();
        choice.subtitle = Some(-1);
        request.subtitle_index = None;
        request.external_subtitle = None;
        request.subtitle_track = None;
    }
    Ok(Prepared {
        choice,
        lyrics,
        item,
        request,
        segments,
        warning,
        preference_warning,
    })
}

impl Controls {
    pub(super) fn remote_step_down(
        &mut self,
        player: &crate::player::Player,
        blocked: bool,
    ) -> Option<NonZeroU32> {
        let request = &player.opening_request;
        let status = &player.status;
        self.remote_quality.step_down(
            RemoteQualitySample {
                now: Instant::now(),
                opened_at: player.opened_at(),
                position: status.position,
                duration: status.duration,
                eligible: !blocked
                    && request.remote_connection
                    && request.manual_bitrate_limit.is_none()
                    && request.can_change_bitrate()
                    && status.ready
                    && status.video_presented,
                paused: status.paused,
                seeking: status.seeking,
                buffering: status.buffering,
            },
            request.source.estimated_bitrate(),
            request.bitrate_limit,
            request.remote_bitrate_limit,
        )
    }
}

impl Library {
    pub(super) fn change_audio_output(
        &mut self,
        id: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(player) = self.player.as_ref().filter(|p| p.status.ready) else {
            return;
        };
        match player.switch_mpv_device(id.as_deref()) {
            Err(error) => {
                self.controls.warning = error.to_string();
                cx.notify();
                return;
            }
            Ok(true) => {
                self.prefs.playback.audio_endpoint = id;
                self.save_preferences(cx);
                return;
            }
            Ok(false) => {}
        }
        let mut request = player.opening_request.clone();
        request.restore_position(player.resume_state());
        self.sync_native_subtitle_request(&mut request);
        self.release_player();
        self.prefs.playback.audio_endpoint = id;
        self.save_preferences(cx);
        if let Err(e) = self.start_player(request, w, cx) {
            self.message = e.to_string();
        }
        if let Some(p) = &mut self.player {
            p.panel_open = true;
            let _ = p.speed(self.controls.speed);
            let _ = p.zoom(self.controls.zoom);
        }
        self.controls.menu = PlayerMenu::AudioOutput;
        self.menu_focus.entering.set(true);
        cx.notify();
    }

    pub(super) fn select_shader(
        &mut self,
        shader: Shader,
        #[cfg_attr(windows, allow(unused_variables))] window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        #[cfg(target_os = "linux")]
        let result = if player
            .shader()
            .is_some_and(|current| (*current == Shader::Off) != (shader == Shader::Off))
            && (player.uses_direct_wayland()
                || player.can_reopen_on_wayland(
                    window,
                    &self.prefs.video.mpv,
                    &self.custom_mpv,
                    &shader,
                )) {
            self.reopen_with_wayland_shader(&shader, window, cx)
        } else if player.uses_direct_wayland() && shader == Shader::Off {
            Ok(())
        } else {
            player.set_shader(shader.clone())
        };
        #[cfg(windows)]
        let result = player.set_shader(shader.clone());
        match result {
            Ok(()) => {
                if let Shader::Custom(path) = &shader
                    && !self.prefs.video.mpv.custom_shaders.contains(path)
                {
                    self.prefs.video.mpv.custom_shaders.push(path.clone());
                }
                self.prefs.video.mpv.shader = shader;
                self.controls.warning.clear();
                self.save_preferences(cx);
            }
            Err(e) => self.controls.warning = format!("{e:#}"),
        }
        cx.notify();
    }

    #[cfg(target_os = "linux")]
    fn reopen_with_wayland_shader(
        &mut self,
        shader: &Shader,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Some(reason) = shader.disabled_reason() {
            anyhow::bail!(reason);
        }
        if let Shader::Custom(path) = shader {
            std::fs::File::open(path).context("Could not open the shader file")?;
        }
        let player = self.player.as_ref().context("No video is playing")?;
        let mut request = player.opening_request.clone();
        if player.status.ready && player.status.position.is_finite() {
            request.restore_position(player.resume_state());
        }
        let panel_open = player.panel_open;
        let previous = std::mem::replace(&mut self.prefs.video.mpv.shader, shader.clone());
        let result = self.reopen_on_presenter(request.clone(), panel_open, true, window, cx);
        self.prefs.video.mpv.shader = previous;
        if result.is_err()
            && let Err(error) = self.reopen_on_presenter(request, panel_open, true, window, cx)
        {
            self.message = error.to_string();
        }
        result
    }

    pub(super) fn import_shader(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.player.as_ref().filter(|p| p.shader().is_some()) else {
            return;
        };
        let opened = player.opened_at();
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Add an mpv shader".into()),
        });
        cx.spawn_in(w, async move |view, cx| {
            let result: Result<Option<Shader>> = async {
                let Some(path) = selected.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                cx.background_executor()
                    .spawn(async move {
                        rustyfin_core::shader_file::validate_import(&path)?;
                        Ok(Some(Shader::Custom(path)))
                    })
                    .await
            }
            .await;
            let _ = view.update_in(cx, |s, w, cx| {
                if !s.player.as_ref().is_some_and(|p| p.opened_at() == opened) {
                    return;
                }
                match result {
                    Ok(Some(shader)) => s.select_shader(shader, w, cx),
                    Ok(None) => {}
                    Err(e) => {
                        s.controls.warning = format!("Could not add the shader. {e:#}");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn load_preferences(&mut self) {
        self.genres.clear();
        self.genre_job = None;
        self.home_undo = None;
        self.formats.clear();
        let result = self
            .server
            .as_ref()
            .and_then(|s| s.profile_path().ok())
            .map(|p| preferences::load(&p.join("preferences.json")));
        match result.transpose() {
            Ok(Some(p)) => self.prefs = p,
            Ok(None) => self.prefs = Default::default(),
            Err(e) => {
                self.prefs = Default::default();
                self.message = format!("Could not read playback preferences. {e}");
            }
        }
        self.custom_mpv_editor = None;
        self.custom_mpv = match self
            .server
            .as_ref()
            .map(|server| preferences::load(&server.profile_path()?.join("mpv-overrides.json")))
            .transpose()
        {
            Ok(settings) => settings.unwrap_or_default(),
            Err(error) => {
                self.message = format!("Could not read custom mpv settings. {error}");
                Default::default()
            }
        };
        self.recent_searches = self
            .server
            .as_ref()
            .and_then(|s| s.profile_path().ok())
            .and_then(|p| preferences::load(&p.join("recent-searches.json")).ok())
            .unwrap_or_default();
        self.rotate = self.prefs.rotate;
        self.open_downloads();
        self.restore_cached_libraries();
        self.restore_seerr();
        self.restore_services();
        self.restore_anime();
        #[cfg(target_os = "windows")]
        {
            self.accounts = credentials::DesktopCredentials
                .profiles()
                .unwrap_or_default();
            if let Ok(Some(a)) = credentials::DesktopCredentials.load()
                && !self.accounts.iter().any(|saved| saved.key() == a.key())
            {
                self.accounts.push(a);
            }
        }
        self.connected = self
            .server
            .as_ref()
            .map(|s| crate::jellyfin::federation::connections(s, &self.accounts))
            .unwrap_or_default();
    }
    fn persist_preferences(&self, settings: &preferences::DesktopSettings) -> Result<()> {
        if let Some(server) = &self.server {
            preferences::save(&server.profile_path()?.join("preferences.json"), settings)?;
        }
        Ok(())
    }

    pub(super) fn commit_settings(&mut self, settings: preferences::DesktopSettings) -> Result<()> {
        self.persist_preferences(&settings)?;
        self.rotate = settings.rotate;
        self.prefs = settings;
        Ok(())
    }

    pub(super) fn update_settings(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut preferences::DesktopSettings),
    ) -> bool {
        let mut next = self.prefs.clone();
        next.rotate = self.rotate;
        edit(&mut next);
        let saved = match self.commit_settings(next) {
            Ok(()) => {
                self.message.clear();
                true
            }
            Err(error) => {
                self.message = format!("Could not save preferences. {error}");
                false
            }
        };
        cx.notify();
        saved
    }

    pub(super) fn save_preferences(&mut self, cx: &mut Context<Self>) {
        self.prefs.rotate = self.rotate;
        if let Err(error) = self.persist_preferences(&self.prefs) {
            self.message = format!("Could not save preferences. {error}");
        }
        cx.notify();
    }
    pub(super) fn choose(&mut self, choice: MediaChoice, cx: &mut Context<Self>) {
        let (Some(server), Screen::Detail(item, _)) = (self.detail_server(), &self.state.screen)
        else {
            return;
        };
        match server
            .profile_path()
            .and_then(|p| preferences::save(&preferences::item_path(&p, &item.id), &choice))
        {
            Ok(()) => {
                if self.state.choice.source != choice.source {
                    self.formats.clear();
                }
                self.state.choice = choice;
            }
            Err(e) => self.message = format!("Could not save the track selection. {e}"),
        }
        cx.notify();
    }
    pub(super) fn begin(
        &mut self,
        item: Item,
        position: Option<f64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_download = self.downloads_for(&item) > 0;
        if matches!(self.state.screen, Screen::Downloads)
            || self.is_offline(Some(&item))
            || (!self.offline.checked && has_download)
        {
            self.begin_offline(&item, position, w, cx);
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            self.message = "This title’s Jellyfin account is unavailable.".into();
            cx.notify();
            return;
        };
        self.stop_theme_media(w, cx);
        self.downloads.playing = None;
        self.reset_episode_transition();
        let prefs = self.prefs.clone();
        let output = crate::player::playback_output(w);
        let display_limit = crate::player::playback_display_limit(&prefs, w, cx);
        let choice = (item.showcase_source.is_some() && self.state.choice.source.is_some()
            && matches!(&self.state.screen, Screen::Detail(i, _) if i.id == item.id && i.origin == item.origin))
            .then(|| self.state.choice.clone());
        let fallback = item.clone();
        let owner = server.identity().map(|account| account.key());
        self.retryable_work(
            w,
            cx,
            move || {
                let rewind = prefs.playback.resume_rewind;
                let mut prepared = match prepare(
                    &server,
                    item,
                    position,
                    prefs,
                    choice
                        .map(crate::jellyfin::PlaybackSelection::Saved)
                        .unwrap_or_default(),
                    output,
                    PLAYBACK_POLICY,
                    display_limit,
                ) {
                    Ok(prepared) => prepared,
                    Err(error) if has_download && offline::unavailable(&error) => return Ok(None),
                    Err(error) => return Err(error),
                };
                if position.is_none() {
                    prepared.request.rewind_resume(rewind);
                }
                Ok(Some(prepared))
            },
            move |s, prepared, w, cx| {
                if let Some(prepared) = prepared {
                    return s.play_prepared(prepared, w, cx);
                }
                if let Some(owner) = owner {
                    s.mark_offline(owner);
                }
                s.begin_offline(&fallback, position, w, cx);
                Ok(())
            },
        );
    }

    pub(super) fn stream_download(
        &mut self,
        download: crate::jellyfin::offline::Download,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(profile) = self.downloads.profile.clone() else {
            return;
        };
        let Some(server) = self.source_server(download.item.origin.as_deref()) else {
            self.message = "This download’s Jellyfin account is unavailable.".into();
            cx.notify();
            return;
        };
        let prefs = self.prefs.clone();
        let output = crate::player::playback_output(w);
        let display_limit = crate::player::playback_display_limit(&prefs, w, cx);
        let choice = MediaChoice {
            source: Some(download.source.id.clone()),
            audio: download.audio,
            subtitle: Some(download.subtitle.unwrap_or(-1)),
        };
        self.retryable_work(
            w,
            cx,
            move || {
                let item = download.item_with_progress(&profile)?;
                let rewind = prefs.playback.resume_rewind;
                let mut prepared = prepare(
                    &server,
                    item,
                    None,
                    prefs,
                    crate::jellyfin::PlaybackSelection::Saved(choice),
                    output,
                    PLAYBACK_POLICY,
                    display_limit,
                )?;
                prepared.request.rewind_resume(rewind);
                Ok(prepared)
            },
            |this, prepared, w, cx| {
                this.stop();
                this.play_prepared(prepared, w, cx)
            },
        );
    }

    fn reset_episode_transition(&mut self) {
        self.controls.next_episode = None;
        self.controls.previous_episode = None;
        self.controls.episode_hover = None;
        self.controls.next_lookup_finished = false;
        self.controls.session = SessionRules::default();
        self.controls.remote_quality = Default::default();
        self.controls.profile_notice = None;
    }

    pub(super) fn play_drawer_episode(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.controls.episodes.items().get(index).cloned() else {
            return;
        };
        let account = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        if let Some(target) = item.reference(account.as_deref())
            && self
                .playing
                .as_ref()
                .and_then(|i| i.reference(account.as_deref()))
                == Some(target)
        {
            self.back_player_menu(w, cx);
            return;
        }
        self.play_episode(item, w, cx);
    }

    fn play_episode(&mut self, item: Item, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.downloads.playing.is_some() {
            let account = self
                .server
                .as_ref()
                .and_then(Server::identity)
                .map(|a| a.key());
            let ready = self
                .downloads
                .profile
                .as_ref()
                .zip(account.as_deref())
                .and_then(|(profile, account)| {
                    let target = item.reference(Some(account))?;
                    self.downloads.records.iter().find(|d| {
                        d.reference(account)
                            .is_some_and(|edition| edition.item == target)
                            && d.ready(profile)
                    })
                });
            if let Some(download) = ready.cloned() {
                self.play_download(download, w, cx);
            } else {
                self.controls.warning = "This episode is no longer available offline.".into();
                cx.notify();
            }
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let prefs = self.prefs.clone();
        let output = crate::player::playback_output(w);
        let display_limit = crate::player::playback_display_limit(&prefs, w, cx);
        let generation = self.generation;
        self.controls.warning.clear();
        self.work(
            w,
            cx,
            move || {
                let rewind = prefs.playback.resume_rewind;
                Ok(prepare(
                    &server,
                    item,
                    None,
                    prefs,
                    crate::jellyfin::PlaybackSelection::Profile,
                    output,
                    PLAYBACK_POLICY,
                    display_limit,
                )
                .map(|mut prepared| {
                    prepared.request.rewind_resume(rewind);
                    prepared
                }))
            },
            move |s, prepared, w, cx| {
                if s.generation != generation {
                    return Ok(());
                }
                match prepared {
                    Ok(prepared) => {
                        s.release_player();
                        s.reset_episode_transition();
                        s.controls.queue = None;
                        s.play_prepared(prepared, w, cx)
                    }
                    Err(error) => {
                        s.controls.warning = format!("Could not open the episode. {error:#}");
                        Ok(())
                    }
                }
            },
        );
    }
    fn play_prepared(
        &mut self,
        prepared: Prepared,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if self.controls.source != prepared.request.source.id {
            self.controls.profile_notice = None;
        }
        self.controls.source = prepared.request.source.id.clone();
        self.controls.choice = prepared.choice;
        if !prepared.request.audio_only {
            self.controls.mini = false;
        }
        self.controls.hover = None;
        self.playing = Some(prepared.item);
        self.controls.segments = prepared.segments;
        self.controls.lyrics = prepared.lyrics;
        self.controls.lyric_line = None;
        self.controls.captions = Captions::default();
        self.controls.subtitle_job = None;
        self.controls.subtitle_notice.clear();
        self.controls.native_subtitle_index = None;
        self.controls.warning = prepared.warning;
        if let Some(warning) = prepared.preference_warning {
            self.controls.profile_notice = Some((warning.message(), Instant::now()));
            if self.controls.warning.is_empty() {
                self.controls.warning = warning.message().into();
            }
        }
        self.controls.speed = 1.;
        self.controls.zoom = 1.;
        self.controls.delay = 0.;
        self.controls.subtitle_delay = 0.;
        self.controls.subtitle_style = Default::default();
        self.controls.menu = PlayerMenu::Settings;
        self.start_player(prepared.request, w, cx)
    }

    pub(super) fn apply_playing_series_tracks(&mut self, cx: &mut Context<Self>) {
        let (Some(item), Some(player)) = (&self.playing, &self.player) else {
            return;
        };
        if self.busy || !player.status.ready || self.controls.subtitle_job.is_some() {
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let source = &player.opening_request.source;
        let subtitle = if player.mpv() {
            self.controls
                .choice
                .subtitle
                .or(source.default_subtitle_stream_index)
        } else {
            self.controls.native_subtitle_index
        };
        match server.save_series_tracks(item, source, self.controls.choice.audio, subtitle) {
            Ok(()) => {
                self.controls.profile_notice =
                    Some(("Audio and subtitles saved for this series", Instant::now()));
            }
            Err(error) => self.controls.warning = error.to_string(),
        }
        cx.notify();
    }

    pub(super) fn select_subtitle(
        &mut self,
        choice: MediaChoice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(player) = self.player.as_ref().filter(|p| p.status.ready) else {
            return;
        };
        if player.mpv() {
            if player.opening_request.server_tone_mapped() {
                return self.switch_tracks(choice, w, cx);
            }
            let Some(index) = choice.subtitle else { return };
            let requested = (index >= 0).then_some(index);
            if let Some(index) = requested {
                let Some(track) = player.opening_request.source.subtitle_track(index) else {
                    self.controls.warning = "The selected subtitle track is unavailable.".into();
                    cx.notify();
                    return;
                };
                if track.is_external {
                    self.switch_tracks(choice, w, cx);
                    return;
                }
            }
            let player = self.player.as_mut().unwrap();
            match player.select_mpv_subtitle(requested) {
                Ok(()) => {
                    self.controls.warning.clear();
                    self.controls.choice = choice.clone();
                    if self.downloads.playing.is_none()
                        && let Some(item) = self.playing.clone()
                        && let Some(server) = self.source_server(item.origin.as_deref())
                    {
                        self.save_track_choice(choice, &server, &item);
                    }
                }
                Err(error) => self.controls.warning = format!("Subtitle track unchanged. {error}"),
            }
            cx.notify();
            return;
        }
        if self.downloads.playing.is_some() {
            self.switch_tracks(choice, w, cx);
            return;
        }
        let (Some(item), Some(index)) = (self.playing.clone(), choice.subtitle) else {
            return;
        };
        if self
            .controls
            .subtitle_job
            .as_ref()
            .is_some_and(|(pending, _)| *pending == index)
        {
            return;
        }
        if self.controls.native_subtitle_index == Some(index) {
            self.controls.subtitle_job = None;
            self.controls.subtitle_notice.clear();
            cx.notify();
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        if index < 0 {
            self.controls.subtitle_job = None;
            self.set_native_captions(index, Captions::default());
            self.save_track_choice(choice, &server, &item);
            cx.notify();
        } else if let Some(track) = player
            .opening_request
            .source
            .subtitle_track(index)
            .filter(|stream| crate::jellyfin::subtitle_limitation(stream, true).is_none())
        {
            self.load_native_subtitles(
                server,
                player.opening_request.source.id.clone(),
                track.clone(),
                Some(choice),
                w,
                cx,
            );
        }
    }

    pub(super) fn load_native_subtitles(
        &mut self,
        server: Server,
        source: String,
        track: crate::jellyfin::Stream,
        choice: Option<MediaChoice>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(item), Some(index)) = (self.playing.clone(), track.index) else {
            return;
        };
        self.controls.subtitle_job = None;
        // Downloaded editions may already have a complete, seekable sidecar.
        if self.downloads.playing.is_some() && !self.controls.captions.is_empty() {
            return;
        }
        if !track.is_external
            && self
                .player
                .as_ref()
                .and_then(Player::caption_source)
                .is_some_and(|s| s.has_text(index))
        {
            self.set_native_captions(index, Captions::embedded(index));
            if let Some(choice) = choice {
                self.save_track_choice(choice, &server, &item);
            }
            cx.notify();
            return;
        }
        if self.downloads.playing.is_some() {
            return;
        }
        self.load_caption_file(server, source, track, choice, w, cx);
    }

    pub(super) fn load_caption_file(
        &mut self,
        server: Server,
        source: String,
        track: crate::jellyfin::Stream,
        choice: Option<MediaChoice>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(item), Some(index)) = (self.playing.clone(), track.index) else {
            return;
        };
        let seek_recovery =
            matches!(self.controls.captions, Captions::Embedded { index: i, .. } if i == index);
        let (request_server, id) = (server.clone(), item.id.clone());
        if !seek_recovery {
            self.controls.subtitle_notice = format!("Loading {} from Jellyfin…", track.label());
        }
        let work = cx.background_executor().spawn(async move {
            let text = request_server.playback_captions(&id, &source, &track)?;
            let captions = Captions::parse(&text);
            anyhow::ensure!(!captions.is_empty(), "Jellyfin returned no subtitle cues.");
            Ok::<_, anyhow::Error>(captions)
        });
        let job = cx.spawn_in(w, async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |s, cx| {
                s.controls.subtitle_job = None;
                match result {
                    Ok(captions) => {
                        s.set_native_captions(index, captions);
                        if let Some(choice) = choice {
                            s.save_track_choice(choice, &server, &item);
                        }
                    }
                    Err(_) if seek_recovery => {
                        // Subsequent packets still supply captions if the seek index is unavailable.
                    }
                    Err(error) => {
                        let detail = if error
                            .downcast_ref::<reqwest::Error>()
                            .is_some_and(|e| e.is_timeout())
                        {
                            "Jellyfin took too long to deliver the track.".to_owned()
                        } else {
                            error.to_string()
                        };
                        s.controls.subtitle_notice = format!("Could not load subtitles. {detail}");
                    }
                }
                cx.notify();
            });
        });
        self.controls.subtitle_job = Some((index, job));
        cx.notify();
    }

    fn set_native_captions(&mut self, index: i32, captions: Captions) {
        self.controls.native_subtitle_index = Some(index);
        self.controls.captions = captions;
        self.controls.subtitle_notice.clear();
        self.update_caption_height();
    }

    pub(super) fn sync_native_subtitle_request(&self, request: &mut PlayRequest) {
        let Some(index) = self.controls.native_subtitle_index else {
            return;
        };
        let request = &mut request.original;
        let track = request.source.subtitle_track(index);
        request.subtitle_index = track.and_then(|s| s.index);
        request.subtitle_track = track.cloned();
        request.external_subtitle = track.filter(|s| s.is_external).and_then(|track| {
            let item = self.playing.as_ref()?;
            let server = self.source_server(item.origin.as_deref())?;
            server
                .subtitle_url(&request.item, &request.source.id, track)
                .ok()
        });
    }

    fn save_track_choice(&mut self, choice: MediaChoice, server: &Server, item: &Item) {
        self.controls.choice = choice.clone();
        match server
            .profile_path()
            .and_then(|path| preferences::save(&preferences::item_path(&path, &item.id), &choice))
        {
            Ok(()) => self.formats.clear(),
            Err(error) => {
                self.controls.warning = format!("Could not save track preference. {error}")
            }
        }
        if matches!(&self.state.screen, Screen::Detail(i, _) if i.id == item.id && i.origin == item.origin)
        {
            self.state.choice = choice;
        }
    }

    pub(super) fn update_caption_height(&mut self) {
        if let Some(player) = self.player.as_mut() {
            player.caption_height = if player.mpv() || self.controls.captions.is_empty() {
                0.
            } else {
                (self.prefs.playback.subtitle_size as f32
                    * f32::from(self.controls.subtitle_style.size)
                    / 100.
                    * 1.7
                    + 12.)
                    .max(52.)
            };
        }
    }

    pub(super) fn player_menu_notice(&self, page: PlayerMenu) -> &str {
        if page == PlayerMenu::Subtitles && !self.controls.subtitle_notice.is_empty() {
            &self.controls.subtitle_notice
        } else {
            &self.controls.warning
        }
    }
    pub(super) fn retry_playback(&mut self, retry: Retry, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(download) = retry.offline {
            self.open_download_playback(
                download,
                Some((retry.resume, retry.resume_checkpoint)),
                w,
                cx,
            );
            return;
        }
        let Some(server) = self.source_server(retry.item.origin.as_deref()) else {
            return;
        };
        let prefs = self.prefs.clone();
        let output = crate::player::playback_output(w);
        let display_limit = crate::player::playback_display_limit(&prefs, w, cx);
        self.retryable_work(
            w,
            cx,
            move || {
                let mut prepared = prepare(
                    &server,
                    retry.item,
                    Some(retry.resume.position),
                    prefs,
                    crate::jellyfin::PlaybackSelection::Saved(retry.choice),
                    output,
                    retry
                        .bitrate_limit
                        .map_or(PLAYBACK_POLICY, PlaybackPolicy::RequireCappedServerSdr),
                    display_limit,
                )?;
                prepared.request.restore_position(retry.resume);
                prepared.request.resume_checkpoint = retry.resume_checkpoint;
                Ok(prepared)
            },
            Self::play_prepared,
        );
    }
    pub(super) fn select_audio_track(
        &mut self,
        choice: MediaChoice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(player) = self.player.as_mut().filter(|p| p.status.ready) else {
            return;
        };
        if !player.mpv() || player.opening_request.server_tone_mapped() {
            return self.switch_tracks(choice, w, cx);
        }
        let Some(index) = choice.audio else { return };
        if let Err(error) = player.select_mpv_audio(index) {
            self.controls.warning = format!("Audio track unchanged. {error}");
        } else {
            self.controls.warning.clear();
            self.controls.choice = choice.clone();
            if self.downloads.playing.is_none()
                && let Some(item) = self.playing.clone()
                && let Some(server) = self.source_server(item.origin.as_deref())
            {
                self.save_track_choice(choice, &server, &item);
            }
        }
        cx.notify();
    }

    pub(super) fn switch_tracks(
        &mut self,
        choice: MediaChoice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if let Some(download) = &self.downloads.playing {
            let Some(profile) = &self.downloads.profile else {
                return;
            };
            let Some(player) = self.player.as_ref().filter(|p| p.status.ready) else {
                return;
            };
            let original = download.subtitle;
            let mut edition = download.clone();
            edition.subtitle = choice.subtitle.or(edition.subtitle).filter(|v| *v >= 0);
            edition.audio = choice.audio.or(edition.audio);
            let Ok((_, mut request, vtt)) =
                edition.local(profile).and_then(|(item, original, vtt)| {
                    Ok((item, PlayRequest::try_from(original)?, vtt))
                })
            else {
                self.controls.warning = "Could not reopen the downloaded file.".into();
                cx.notify();
                return;
            };
            let mut prefs = self.prefs.clone();
            if let Some(track) = &request.subtitle_track {
                if track.is_external
                    && (edition.subtitle != original || request.external_subtitle.is_none())
                {
                    self.controls.warning =
                        "This subtitle was not included in the download.".into();
                    cx.notify();
                    return;
                }
                if !track.is_external && track.bitmap_subtitle() {
                    prefs.video.windows_dolby = false;
                }
            }
            crate::player::prepare_route(&mut request, crate::player::playback_output(w), &prefs);
            request.restore_position(player.resume_state());
            request.allow_passthrough = prefs.playback.passthrough;
            request.subtitle_size = prefs.playback.subtitle_size;
            let panel = player.panel_open;
            let menu = self.controls.menu;
            self.release_player();
            self.controls.choice = choice;
            self.controls.captions = if request.route.native_profile().is_some()
                && edition.subtitle.is_some()
                && edition.subtitle == original
            {
                Captions::parse(&vtt)
            } else {
                Default::default()
            };
            self.controls.native_subtitle_index = None;
            self.controls.warning.clear();
            if let Err(e) = self.start_player(request, w, cx) {
                self.message = e.to_string();
            }
            if let Some(p) = &mut self.player {
                p.panel_open = panel;
                let _ = p.speed(self.controls.speed);
                let _ = p.zoom(self.controls.zoom);
            }
            self.controls.menu = menu;
            cx.notify();
            return;
        }
        self.reopen_online_stream(choice, StreamChange::Tracks, w, cx);
    }

    pub(super) fn change_playback_bitrate(
        &mut self,
        limit: Option<NonZeroU32>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(player) = self.player.as_ref().filter(|p| p.status.ready) else {
            return;
        };
        let request = &player.opening_request;
        if self.busy || !request.can_change_bitrate() || request.manual_bitrate_limit == limit {
            return;
        }
        let choice = self.active_stream_choice(player);
        self.reopen_online_stream(choice, StreamChange::Quality(limit), w, cx);
    }

    pub(super) fn adapt_remote_quality(
        &mut self,
        limit: NonZeroU32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(player) = &self.player {
            let choice = self.active_stream_choice(player);
            self.reopen_online_stream(choice, StreamChange::Adaptive(limit), w, cx);
        }
    }

    fn active_stream_choice(&self, player: &crate::player::Player) -> MediaChoice {
        let request = &player.opening_request;
        let mut choice = request.media_choice();
        if let Some(subtitle) = self.controls.native_subtitle_index {
            choice.subtitle = Some(subtitle);
        }
        choice
    }

    fn reopen_online_stream(
        &mut self,
        choice: MediaChoice,
        change: StreamChange,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(server), Some(item), Some(player)) = (
            self.playing
                .as_ref()
                .and_then(|item| self.source_server(item.origin.as_deref())),
            self.playing.clone(),
            &self.player,
        ) else {
            return;
        };
        if !player.status.ready || self.controls.stream_replacement.is_some() {
            return;
        }
        let prefs = self.prefs.clone();
        let output = crate::player::playback_output(w);
        let display_limit = crate::player::playback_display_limit(&prefs, w, cx);
        let key = choice.clone();
        let generation = self.generation;
        let active = &player.opening_request;
        let policy = match change {
            StreamChange::Quality(limit) => {
                limit.map_or(PLAYBACK_POLICY, PlaybackPolicy::RequireCappedServerSdr)
            }
            StreamChange::Adaptive(limit) => PlaybackPolicy::AdaptRemote(limit),
            StreamChange::Tracks => PlaybackPolicy::for_track_change(
                choice.source.as_deref() == Some(active.source.id.as_str()),
                active.manual_bitrate_limit,
                active.transcode_reason,
                active.bitrate_limit,
            ),
        };
        self.controls.warning.clear();
        self.work(
            w,
            cx,
            move || {
                Ok(prepare(
                    &server,
                    item,
                    None,
                    prefs,
                    crate::jellyfin::PlaybackSelection::Explicit(key),
                    output,
                    policy,
                    display_limit,
                ))
            },
            move |s, prepared, w, cx| {
                if s.generation != generation {
                    return Ok(());
                }
                let prepared = match prepared {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        s.controls.warning = match change {
                            StreamChange::Tracks => format!("Could not switch streams. {error:#}"),
                            StreamChange::Quality(_) => format!("Quality unchanged. {error:#}"),
                            StreamChange::Adaptive(_) => format!("Could not lower remote quality. {error:#}"),
                        };
                        return Ok(());
                    }
                };
                let track_choice = matches!(change, StreamChange::Tracks).then_some(choice);
                s.begin_stream_replacement(prepared, track_choice, w, cx)
            },
        )
    }

    fn begin_stream_replacement(
        &mut self,
        mut prepared: Prepared,
        track_choice: Option<MediaChoice>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let (Some(player), Some(item)) = (&mut self.player, self.playing.clone()) else {
            return Ok(());
        };
        let resume = player.resume_state();
        let checkpoint = player.opening_request.resume_checkpoint;
        prepared.request.restore_position(resume);
        prepared.request.resume_checkpoint = checkpoint;
        let adjustments = PlaybackAdjustmentState {
            panel_open: player.panel_open,
            menu: self.controls.menu,
            speed: self.controls.speed,
            zoom: self.controls.zoom,
            delay: self.controls.delay,
            subtitle_delay: self.controls.subtitle_delay,
            subtitle_style: self.controls.subtitle_style,
        };
        let mut request = player.opening_request.clone();
        request.restore_position(resume);
        let reports = player.take_reports();
        self.sync_native_subtitle_request(&mut request);
        let previous = Prepared {
            item,
            request,
            choice: self.controls.choice.clone(),
            segments: self.controls.segments.clone(),
            lyrics: self.controls.lyrics.clone(),
            warning: String::new(),
            preference_warning: None,
        };
        self.release_player();
        self.controls.stream_replacement = Some(PendingStreamReplacement {
            previous: StreamReplacement::new(previous, reports, resume, checkpoint, Instant::now()),
            adjustments,
            track_choice,
        });
        match self.play_prepared(prepared, w, cx) {
            Ok(()) => Ok(()),
            Err(_) if self.restore_stream_replacement(w, cx) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub(super) fn apply_pending_stream_adjustments(&mut self) {
        if let Some(pending) = &self.controls.stream_replacement {
            self.apply_stream_adjustments(pending.adjustments);
        }
    }

    fn apply_stream_adjustments(&mut self, adjustments: PlaybackAdjustmentState) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        player.panel_open = adjustments.panel_open;
        self.controls.menu = adjustments.menu;
        self.menu_focus.entering.set(adjustments.panel_open);
        if player.speed(adjustments.speed).is_ok() {
            self.controls.speed = adjustments.speed;
        }
        if player.zoom(adjustments.zoom).is_ok() {
            self.controls.zoom = adjustments.zoom;
        }
        if player.audio_delay(adjustments.delay).is_ok() {
            self.controls.delay = adjustments.delay;
        }
        if player.subtitle_delay(adjustments.subtitle_delay).is_ok() {
            self.controls.subtitle_delay = adjustments.subtitle_delay;
        }
        let style = adjustments.subtitle_style;
        if player.subtitle_style(style.size, style.opacity).is_ok() {
            self.controls.subtitle_style = style;
        }
        self.update_caption_height();
    }

    pub(super) fn confirm_stream_replacement(&mut self) {
        let Some(pending) = self.controls.stream_replacement.take() else {
            return;
        };
        if let Some(stop) = pending.previous.finish_previous() {
            crate::player::submit_report(stop);
        }
        if let Some(player) = self.player.as_mut() {
            player.report_status();
        }
        if let Some(choice) = pending.track_choice
            && let Some(item) = self.playing.clone()
            && let Some(server) = self.source_server(item.origin.as_deref())
        {
            self.save_track_choice(choice, &server, &item);
        }
    }

    pub(super) fn restore_stream_replacement(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pending) = self.controls.stream_replacement.take() else {
            return false;
        };
        drop(self.player.take());
        self.release_player();
        let (mut previous, mut reports) = pending.previous.rollback();
        let session = previous.request.session.clone();
        let paused = previous.request.start_paused;
        let position = previous
            .request
            .resume_checkpoint
            .position(previous.request.resume);
        previous.warning = "Could not switch streams. Restored the previous selection.".into();
        if let Err(error) = self.play_prepared(previous, w, cx) {
            self.message = format!("Could not reopen the previous stream. {error:#}");
        }
        if let Some(player) = self.player.as_mut()
            && player.opening_request.session == session
        {
            player.restore_reports(reports);
            self.apply_stream_adjustments(pending.adjustments);
        } else if let Some(stop) = reports.finish(position, paused) {
            crate::player::submit_report(stop);
        }
        true
    }

    pub(super) fn discard_stream_replacement(&mut self) -> bool {
        let Some(pending) = self.controls.stream_replacement.take() else {
            return false;
        };
        if let Some(stop) = pending.previous.finish_previous() {
            crate::player::submit_report(stop);
        }
        true
    }

    pub(super) fn play_queue(
        &mut self,
        library: Option<CatalogQuery>,
        parent: Option<Item>,
        shuffle: bool,
        mix: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(server) =
            self.source_server(parent.as_ref().and_then(|item| item.origin.as_deref()))
        else {
            return;
        };
        let shortlist_servers = library
            .as_ref()
            .filter(|q| q.filters.watch_later && q.library.is_none())
            .map(|_| self.browse_servers());
        self.work(
            w,
            cx,
            move || {
                server.prepare_queue(
                    library.as_ref(),
                    parent.as_ref(),
                    shuffle,
                    mix,
                    shortlist_servers.as_deref(),
                )
            },
            |s, (first, items), w, cx| {
                s.start_loaded_queue(first, items, w, cx);
                Ok(())
            },
        );
    }

    pub(super) fn start_loaded_queue(
        &mut self,
        first: Item,
        items: VecDeque<Item>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop();
        self.controls.queue = Some(items);
        self.begin(first, None, w, cx);
    }
    pub(super) fn next_title(&self) -> Option<&Item> {
        if self.downloads.playing.is_some() {
            return self.downloads.queue.front().map(|d| &d.item);
        }
        crate::jellyfin::next_title(
            self.controls.queue.as_ref(),
            self.controls.next_episode.as_ref(),
        )
    }

    pub(super) fn episode_target(&self, direction: EpisodeDirection) -> Option<&Item> {
        match direction {
            EpisodeDirection::Previous => self.controls.previous_episode.as_ref(),
            EpisodeDirection::Next => self
                .next_title()
                .filter(|item| item.kind == "Episode")
                .or(self.controls.next_episode.as_ref()),
        }
    }

    pub(super) fn navigate_episode(
        &mut self,
        direction: EpisodeDirection,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.player.is_none() {
            return;
        }
        let Some(item) = self.episode_target(direction).cloned() else {
            return;
        };
        self.controls.episode_hover = None;
        let queued = self.controls.queue.is_some()
            || self.downloads.playing.is_some() && !self.downloads.queue.is_empty();
        let account = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        if direction == EpisodeDirection::Next
            && queued
            && let Some(target) = item.reference(account.as_deref())
            && self
                .next_title()
                .and_then(|next| next.reference(account.as_deref()))
                == Some(target)
        {
            self.advance(w, cx);
        } else {
            self.play_episode(item, w, cx);
        }
    }

    pub(super) fn load_next_episode(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.controls.next_lookup_finished {
            return;
        }
        let Some(item) = self.playing.clone().filter(|i| i.kind == "Episode") else {
            return;
        };
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let generation = self.generation;
        let offline = self
            .downloads
            .playing
            .as_ref()
            .and(self.downloads.profile.as_ref())
            .map(|profile| {
                let candidates = self
                    .downloads
                    .records
                    .iter()
                    .filter(|d| d.item.series_id == item.series_id)
                    .cloned()
                    .collect::<Vec<_>>();
                (profile.clone(), candidates)
            });
        let worker = cx.background_executor().spawn(async move {
            if let Some((profile, candidates)) = offline {
                let (previous, next) = rustyfin_core::downloads::offline_episode_neighbors(
                    &candidates,
                    &item,
                    &profile,
                );
                Ok((
                    previous.map(|d| d.item.clone()),
                    next.map(|d| d.item.clone()),
                ))
            } else {
                server.episode_neighbors(&item)
            }
        });
        cx.spawn_in(w, async move |view, cx| {
            let result = worker.await;
            let _ = view.update(cx, |s, cx| {
                if s.generation == generation {
                    s.controls.next_lookup_finished = result.is_ok();
                    (s.controls.previous_episode, s.controls.next_episode) =
                        result.unwrap_or_default();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn credits_prompt(&self) -> Option<&Item> {
        let p = self.player.as_ref()?;
        if !p.status.ready
            || p.panel_open
            || self.scrub.is_some()
            || !self.controls.session.offer_next_during_credits(
                self.playing.as_ref().is_some_and(|i| i.kind == "Episode"),
                self.controls.sleep_at_end,
                p.status.position,
                p.status.duration,
                &self.controls.segments,
            )
        {
            return None;
        }
        self.next_title()
    }

    pub(super) fn watch_credits(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.controls.session.watch_credits();
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn play_from_credits(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.credits_prompt().is_none() || !self.controls.session.claim_end() {
            return;
        }
        if let Some(player) = &mut self.player {
            player.status.ended = true;
            player.status.position = player.status.duration;
        }
        self.anime_finished(w, cx);
        self.advance(w, cx);
        cx.notify();
    }

    pub(super) fn advance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.release_player();
        let offline = self.downloads.playing.take().is_some();
        use rustyfin_core::session::{QueueAdvance, advance_queue, sleep_due};
        let sleeping = sleep_due(
            self.controls.sleep_at_end,
            self.controls.sleep,
            Instant::now(),
        );
        let search = self.prefs.playback.autoplay && !self.controls.next_lookup_finished;
        match advance_queue(
            sleeping,
            offline,
            &mut self.downloads.queue,
            &mut self.controls.queue,
            &mut self.controls.next_episode,
            search,
        ) {
            QueueAdvance::Stop => {
                if sleeping || offline || self.controls.queue.is_some() {
                    self.controls = Controls::default();
                }
                return;
            }
            QueueAdvance::Offline(next) => {
                let queue = std::mem::take(&mut self.downloads.queue);
                let mini = self.controls.mini;
                let deadline = self.controls.sleep;
                self.play_download(next, w, cx);
                self.downloads.queue = queue;
                self.controls.mini = mini && self.player.as_ref().is_some_and(|p| p.audio_only);
                self.controls.sleep = deadline;
                return;
            }
            QueueAdvance::Online(next) => {
                self.begin(next, None, w, cx);
                return;
            }
            QueueAdvance::LookUpEpisode => {}
        }
        if let Some(item) = self.playing.clone()
            && item.kind == "Episode"
            && let Some(server) = self.source_server(item.origin.as_deref())
        {
            self.work(
                w,
                cx,
                move || server.next_episode(&item),
                |s, next, w, cx| {
                    if let Some(next) = next {
                        s.begin(next, None, w, cx);
                    }
                    Ok(())
                },
            );
        }
    }
    pub(super) fn play_item_at(
        &mut self,
        item: Item,
        position: Option<f64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !item.copies.is_empty() {
            self.navigate(
                Screen::Copies {
                    item: Box::new(item),
                    action: CopyAction::Play { position },
                },
                w,
                cx,
            );
            return;
        }
        if self.player.as_ref().is_some_and(|p| p.audio_only) {
            self.stop();
        }
        if self.busy || self.player.is_some() {
            return;
        }
        if self.is_offline(Some(&item)) || (!self.offline.checked && self.downloads_for(&item) > 0)
        {
            self.begin_offline(&item, position, w, cx);
            return;
        }
        if item.kind == "Series" {
            let Some(server) = self.source_server(item.origin.as_deref()) else {
                return;
            };
            self.work(
                w,
                cx,
                move || {
                    let mut episode = match server.series_target(&item.id)? {
                        Some(episode) => episode,
                        None => {
                            let seasons = server.seasons(&item.id)?;
                            let first = first_season(&seasons).map(|season| season.id.as_str());
                            first_playable_episode(&server.children(&item, first, 0)?.items)
                                .context("This series has no playable episodes.")?
                        }
                    };
                    episode.origin = item.origin;
                    Ok(episode)
                },
                move |s, episode, w, cx| {
                    s.play_item_at(episode, position, w, cx);
                    Ok(())
                },
            );
            return;
        }
        self.controls = Controls::default();
        self.begin(item, position, w, cx);
    }
}

#[cfg(test)]
mod seek_rail_tests {
    use super::SeekRail;
    use gpui::{Bounds, point, px, size};
    #[test]
    fn seek_uses_measured_endpoints_after_resizing_and_clamps_release_outside() {
        let rail = SeekRail::default();
        assert!(rail.fraction_at(px(0.)).is_none());
        for (x, width) in [(49., 650.), (112., 2000.)] {
            let b = rail.measure(Bounds::new(
                point(px(x), px(400.)),
                size(px(width), px(32.)),
            ));
            assert_eq!(rail.fraction_at(b.left() - px(90.)), Some(0.));
            assert_eq!(rail.fraction_at(b.right() + px(90.)), Some(1.));
            assert_eq!(rail.fraction_at(b.center().x), Some(0.5));
        }
        rail.measure(Bounds::default());
        assert!(rail.fraction_at(px(20.)).is_none());
    }
}

#[cfg(test)]
mod transcode_tests {
    use super::{preferences::DesktopSettings, prefers_transcoding};
    use serde_json::json;

    #[test]
    fn only_the_preferred_video_codec_can_trigger_a_user_override() {
        let source = serde_json::from_value(json!({"MediaStreams": [
            {"Type": "Video", "IsAttachedPic": true, "Codec": "h264"},
            {"Type": "Video", "Codec": "AV1", "IsDefault": true},
            {"Type": "Video", "Codec": "hevc"}
        ]}))
        .unwrap();
        let mut prefs = DesktopSettings::default();
        assert!(!prefers_transcoding(&source, &prefs));
        prefs.video.transcoding.force_hevc = true;
        assert!(!prefers_transcoding(&source, &prefs));
        prefs.video.transcoding.force_av1 = true;
        assert!(prefers_transcoding(&source, &prefs));
        assert!(!prefers_transcoding(&Default::default(), &prefs));
    }
}

#[cfg(test)]
mod adaptive_bitrate_tests {
    use rustyfin_core::buffering::remote_step_limit;
    use std::num::NonZeroU32;

    #[test]
    fn step_down_targets_a_meaningful_reduction_under_the_remote_cap() {
        assert_eq!(
            remote_step_limit(5_400_000, None),
            NonZeroU32::new(3_000_000)
        );
        assert_eq!(
            remote_step_limit(8_000_000, NonZeroU32::new(2_500_000)),
            NonZeroU32::new(2_000_000)
        );
        assert_eq!(remote_step_limit(500_000, None), None);
    }
}
