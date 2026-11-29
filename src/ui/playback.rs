use super::captions::Captions;
use super::*;
use crate::{
    jellyfin::{MediaChoice, Segment},
    preferences::{self, Shader},
};
use std::collections::VecDeque;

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
    launchers: [FocusHandle; 4],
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
    pub menu: PlayerMenu,
    pub menu_page_motion: Option<(Instant, f32)>,
    pub episodes: super::episodes::EpisodeDrawer,
    pub next_episode: Option<Item>,
    pub previous_episode: Option<Item>,
    pub episode_hover: Option<(EpisodeDirection, Instant)>,
    pub episode_focus: Option<(EpisodeDirection, Instant)>,
    pub next_lookup_finished: bool,
    pub watching_credits: bool,
    pub sleep: Option<Instant>,
    pub sleep_at_end: bool,
    pub skipped: Option<u64>,
    pub outro_deadline: Option<(u64, f64)>,
    pub warning: String,
    pub profile_notice: Option<(&'static str, Instant)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EpisodeDirection {
    Previous,
    Next,
}
impl Controls {
    pub(super) fn auto_skip_target(&mut self, position: f64, offer_choice: bool) -> Option<f64> {
        let Some(segment) = self
            .segments
            .iter()
            .find(|s| matches!(s.kind.as_str(), "Intro" | "Outro") && s.active(position))
        else {
            self.skipped = None;
            self.outro_deadline = None;
            return None;
        };
        if self.skipped == Some(segment.start_ticks) {
            return None;
        }
        if segment.kind == "Outro" {
            if self.watching_credits {
                return None;
            }
            if offer_choice {
                // Count playback time, so pausing also pauses the credits decision.
                let (marker, until) = self
                    .outro_deadline
                    .get_or_insert((segment.start_ticks, position + 10.));
                if *marker != segment.start_ticks || position + 10. < *until {
                    *marker = segment.start_ticks;
                    *until = position + 10.;
                }
                if position < *until {
                    return None;
                }
            }
        }
        self.skipped = Some(segment.start_ticks);
        self.outro_deadline = None;
        Some(segment.end_ticks as f64 / 10_000_000.)
    }
}

pub(super) struct Retry {
    pub item: Item,
    pub choice: MediaChoice,
    pub position: f64,
    pub paused: bool,
    pub offline: Option<crate::jellyfin::offline::Download>,
    pub dolby: bool,
}
pub(super) struct Prepared {
    item: Item,
    request: PlayRequest,
    choice: MediaChoice,
    segments: Vec<Segment>,
    lyrics: Vec<crate::jellyfin::Lyric>,
    warning: String,
}

impl Server {
    fn prepare(
        &self,
        item: Item,
        position: Option<f64>,
        prefs: preferences::Preferences,
        selected: Option<MediaChoice>,
        sdr: Option<crate::player::SdrOutput>,
    ) -> Result<Prepared> {
        let mut choice = match selected {
            Some(c) => c,
            None => {
                let mut saved =
                    preferences::load(&preferences::item_path(&self.profile_path()?, &item.id))?;
                item.apply_showcase_choice(&mut saved);
                saved
            }
        };
        let mut request = self.playback(&item, &choice)?;
        let mut prefs = prefs;
        if (choice.subtitle.is_some_and(|index| index >= 0) || request.source.series_subtitle)
            && request
                .subtitle_track
                .as_ref()
                .is_some_and(|t| t.bitmap_subtitle() && !t.is_external)
        {
            prefs.windows_dolby = false;
        }
        crate::player::prepare_route(&mut request, sdr, &prefs);
        request.allow_passthrough = prefs.passthrough;
        request.subtitle_size = prefs.subtitle_size;
        if let Some(seconds) = position {
            request.resume = seconds;
        }
        let item = if item.media_sources.is_some()
            && item.chapters.is_some()
            && (request.audio_only || !request.seekable || item.trickplay.is_some())
        {
            item
        } else {
            self.item(&item.id).unwrap_or(item)
        };
        let mut warning = String::new();
        let native = request.route.native_profile().is_some();
        if let Some(reason) = request
            .subtitle_track
            .as_ref()
            .and_then(|t| t.subtitle_limitation(native))
        {
            warning = reason.to_owned();
            choice.subtitle = Some(-1);
            request.subtitle_index = None;
            request.external_subtitle = None;
            request.subtitle_track = None;
        }
        let segments = if item.kind == "Audio" {
            vec![]
        } else {
            self.segments(&item.id).unwrap_or_default()
        };
        let lyrics = if item.kind == "Audio" {
            self.lyrics(&item.id).unwrap_or_default()
        } else {
            vec![]
        };
        Ok(Prepared {
            choice,
            lyrics,
            item,
            request,
            segments,
            warning,
        })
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
                self.prefs.audio_endpoint = id;
                self.save_preferences(cx);
                return;
            }
            Ok(false) => {}
        }
        let mut request = player.opening_request.clone();
        request.resume = if player.seekable {
            player.status.position
        } else {
            0.
        };
        request.start_paused = player.status.paused;
        self.sync_native_subtitle_request(&mut request);
        self.release_player();
        self.prefs.audio_endpoint = id;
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

    pub(super) fn select_shader(&mut self, shader: Shader, cx: &mut Context<Self>) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        match player.set_shader(shader.clone()) {
            Ok(()) => {
                if let Shader::Custom(path) = &shader
                    && !self.prefs.mpv.custom_shaders.contains(path)
                {
                    self.prefs.mpv.custom_shaders.push(path.clone());
                }
                self.prefs.mpv.shader = shader;
                self.controls.warning.clear();
                self.save_preferences(cx);
            }
            Err(e) => self.controls.warning = format!("{e:#}"),
        }
        cx.notify();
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
                        validate_shader_file(&path)?;
                        Ok(Some(Shader::Custom(path)))
                    })
                    .await
            }
            .await;
            let _ = view.update_in(cx, |s, _, cx| {
                if !s.player.as_ref().is_some_and(|p| p.opened_at() == opened) {
                    return;
                }
                match result {
                    Ok(Some(shader)) => s.select_shader(shader, cx),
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
        self.recent_searches = self
            .server
            .as_ref()
            .and_then(|s| s.profile_path().ok())
            .and_then(|p| preferences::load(&p.join("recent-searches.json")).ok())
            .unwrap_or_default();
        self.rotate = self.prefs.rotate;
        self.open_downloads();
        self.restore_seerr();
        self.restore_services();
        self.restore_anime();
        self.accounts = credentials::profiles().unwrap_or_default();
        if let Ok(Some(a)) = credentials::load()
            && !self.accounts.iter().any(|saved| saved.key() == a.key())
        {
            self.accounts.push(a);
        }
        self.connected = self
            .server
            .as_ref()
            .map(|s| crate::jellyfin::federation::connections(s, &self.accounts))
            .unwrap_or_default();
    }
    pub(super) fn save_preferences(&mut self, cx: &mut Context<Self>) {
        self.prefs.rotate = self.rotate;
        if let Some(server) = &self.server
            && let Err(e) = server
                .profile_path()
                .and_then(|p| preferences::save(&p.join("preferences.json"), &self.prefs))
        {
            self.message = format!("Could not save preferences. {e}");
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
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            self.message = "This title’s Jellyfin account is unavailable.".into();
            cx.notify();
            return;
        };
        self.downloads.playing = None;
        self.reset_episode_transition();
        let prefs = self.prefs.clone();
        let sdr = crate::player::sdr_output(w);
        let choice = (item.showcase_source.is_some() && self.state.choice.source.is_some()
            && matches!(&self.state.screen, Screen::Detail(i, _) if i.id == item.id && i.origin == item.origin))
            .then(|| self.state.choice.clone());
        self.work(
            w,
            cx,
            move || server.prepare(item, position, prefs, choice, sdr),
            Self::play_prepared,
        );
    }

    fn reset_episode_transition(&mut self) {
        self.controls.next_episode = None;
        self.controls.previous_episode = None;
        self.controls.episode_hover = None;
        self.controls.next_lookup_finished = false;
        self.controls.watching_credits = false;
        self.controls.outro_deadline = None;
        self.controls.skipped = None;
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
        if self.playing.as_ref().is_some_and(|i| i.id == item.id) {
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
            let ready = self.downloads.profile.as_ref().and_then(|profile| {
                self.downloads
                    .records
                    .iter()
                    .find(|d| d.item.id == item.id && d.ready(profile))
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
        let sdr = crate::player::sdr_output(w);
        let generation = self.generation;
        self.controls.warning.clear();
        self.work(
            w,
            cx,
            move || Ok(server.prepare(item, None, prefs, None, sdr)),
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
        self.controls.speed = 1.;
        self.controls.zoom = 1.;
        self.controls.delay = 0.;
        self.controls.subtitle_delay = 0.;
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
        let Some(player) = self.player.as_ref() else {
            return;
        };
        if player.mpv() || self.downloads.playing.is_some() {
            self.switch_tracks(choice, w, cx);
            return;
        }
        if self.busy || self.downloads.playing.is_some() || !player.status.ready {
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
            self.save_subtitle_choice(choice, &server, &item);
            cx.notify();
        } else if let Some(track) = player
            .opening_request
            .source
            .subtitle_track(index)
            .filter(|stream| stream.subtitle_limitation(true).is_none())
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
                self.save_subtitle_choice(choice, &server, &item);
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
                            s.save_subtitle_choice(choice, &server, &item);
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

    fn save_subtitle_choice(&mut self, choice: MediaChoice, server: &Server, item: &Item) {
        self.controls.choice = choice.clone();
        match server
            .profile_path()
            .and_then(|path| preferences::save(&preferences::item_path(&path, &item.id), &choice))
        {
            Ok(()) => self.formats.clear(),
            Err(error) => {
                self.controls.subtitle_notice =
                    format!("Could not save subtitle preference. {error}")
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
                (self.prefs.subtitle_size as f32 * 1.7 + 12.).max(52.)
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
    pub(super) fn retry_playback(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(retry) = self.failure.take() else {
            self.refresh(w, cx);
            return;
        };
        if let Some(download) = retry.offline {
            self.play_download(download, w, cx);
            return;
        }
        let Some(server) = self.source_server(retry.item.origin.as_deref()) else {
            return;
        };
        let prefs = self.prefs.clone();
        let sdr = crate::player::sdr_output(w);
        self.work(
            w,
            cx,
            move || {
                let mut prepared = server.prepare(
                    retry.item,
                    Some(retry.position),
                    prefs,
                    Some(retry.choice),
                    sdr,
                )?;
                prepared.request.start_paused = retry.paused;
                Ok(prepared)
            },
            Self::play_prepared,
        );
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
            let Ok((_, mut request, vtt)) = edition.local(profile) else {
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
                    prefs.windows_dolby = false;
                }
            }
            crate::player::prepare_route(&mut request, crate::player::sdr_output(w), &prefs);
            request.resume = player.status.position;
            request.start_paused = player.status.paused;
            request.allow_passthrough = prefs.passthrough;
            request.subtitle_size = prefs.subtitle_size;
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
        let (Some(server), Some(item), Some(player)) = (
            self.playing
                .as_ref()
                .and_then(|item| self.source_server(item.origin.as_deref())),
            self.playing.clone(),
            &self.player,
        ) else {
            return;
        };
        if !player.status.ready {
            return;
        }
        let destination = server.clone();
        let id = item.id.clone();
        let origin = item.origin.clone();
        let prefs = self.prefs.clone();
        let sdr = crate::player::sdr_output(w);
        let key = choice.clone();
        let generation = self.generation;
        self.work(
            w,
            cx,
            move || server.prepare(item, None, prefs, Some(key), sdr),
            move |s, mut prepared, w, cx| {
                let Some(p) = &s.player else { return Ok(()) };
                if s.generation != generation {
                    return Ok(());
                }
                prepared.request.resume = p.status.position;
                prepared.request.start_paused = p.status.paused;
                let open = p.panel_open;
                let menu = s.controls.menu;
                s.release_player();
                s.play_prepared(prepared, w, cx)?;
                if let Some(p) = s.player.as_mut() {
                    p.panel_open = open;
                    s.controls.menu = menu;
                    s.menu_focus.entering.set(open);
                    preferences::save(
                        &preferences::item_path(&destination.profile_path()?, &id),
                        &choice,
                    )?;
                    s.formats.clear();
                    if matches!(&s.state.screen, Screen::Detail(i, _) if i.id == id && i.origin == origin) {
                        s.state.choice = choice;
                    }
                }
                Ok(())
            },
        )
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
                let mut items =
                    if let (Some(servers), Some(q)) = (shortlist_servers, library.as_ref()) {
                        let (page, failures) = Server::combined_shortlist(q, &servers)?;
                        anyhow::ensure!(failures.is_empty(), "{}", failures.join("; "));
                        let mut playable = Vec::new();
                        for item in page.items {
                            if item.playable() {
                                playable.push(item);
                            } else if let Some(owner) = servers
                                .iter()
                                .find(|s| s.identity().map(|a| a.key()) == item.origin)
                            {
                                playable.extend(owner.queue(None, Some(&item), false)?);
                            }
                        }
                        if shuffle {
                            use rand::seq::SliceRandom;
                            playable.shuffle(&mut rand::rng());
                        }
                        playable
                    } else if mix {
                        server.instant_mix(
                            &parent
                                .as_ref()
                                .context("Choose music for an Instant Mix.")?
                                .id,
                        )?
                    } else if parent.as_ref().is_some_and(|p| p.kind == "MusicAlbum") && !shuffle {
                        let mut q = Vec::new();
                        let item = parent.as_ref().unwrap();
                        loop {
                            let page = server.children(item, None, q.len())?;
                            let n = page.items.len();
                            q.extend(page.items);
                            if n == 0 || q.len() >= page.total_record_count {
                                break;
                            }
                        }
                        q
                    } else {
                        server.queue(library.as_ref(), parent.as_ref(), shuffle)?
                    };
                let mut items = VecDeque::from(std::mem::take(&mut items));
                let first = items
                    .pop_front()
                    .context("There are no playable items in this selection.")?;
                Ok((first, items))
            },
            |s, (first, items), w, cx| {
                s.stop();
                s.controls = Controls::default();
                s.controls.queue = Some(items);
                s.begin(first, None, w, cx);
                Ok(())
            },
        );
    }
    pub(super) fn next_title(&self) -> Option<&Item> {
        if self.downloads.playing.is_some() {
            return self.downloads.queue.front().map(|d| &d.item);
        }
        match &self.controls.queue {
            Some(queue) => queue.front(),
            None => self.controls.next_episode.as_ref(),
        }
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
        if direction == EpisodeDirection::Next
            && queued
            && self.next_title().is_some_and(|next| next.id == item.id)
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
                    .filter(|d| {
                        d.item.kind == "Episode"
                            && d.item.series_id.is_some()
                            && d.item.series_id == item.series_id
                            && d.item.id != item.id
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                (profile.clone(), candidates)
            });
        let worker = cx.background_executor().spawn(async move {
            if let Some((profile, candidates)) = offline {
                let sort = |episode: &Item| episode.parent_index_number.zip(episode.index_number);
                let Some(at) = sort(&item) else {
                    return Ok((None, None));
                };
                let mut previous = None;
                let mut next = None;
                for download in candidates.into_iter().filter(|d| d.ready(&profile)) {
                    if let Some(key) = sort(&download.item) {
                        if key < at && previous.as_ref().is_none_or(|(then, _)| key > *then) {
                            previous = Some((key, download.item));
                        } else if key > at && next.as_ref().is_none_or(|(then, _)| key < *then) {
                            next = Some((key, download.item));
                        }
                    }
                }
                Ok((previous.map(|(_, i)| i), next.map(|(_, i)| i)))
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
            || self.controls.watching_credits
            || self.controls.sleep_at_end
            || !self.playing.as_ref().is_some_and(|i| i.kind == "Episode")
            || !in_credits(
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
        self.controls.watching_credits = true;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn play_from_credits(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.credits_prompt().is_none() {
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
        if self.controls.sleep_at_end
            || self
                .controls
                .sleep
                .is_some_and(|time| Instant::now() >= time)
        {
            self.controls = Controls::default();
            self.downloads.queue.clear();
            return;
        }
        if offline {
            let mut queue = std::mem::take(&mut self.downloads.queue);
            if let Some(next) = queue.pop_front() {
                let mini = self.controls.mini;
                let deadline = self.controls.sleep;
                self.play_download(next, w, cx);
                self.downloads.queue = queue;
                self.controls.mini = mini && self.player.as_ref().is_some_and(|p| p.audio_only);
                self.controls.sleep = deadline;
            } else {
                self.controls = Default::default();
            }
            return;
        }
        if let Some(queue) = &mut self.controls.queue {
            if let Some(next) = queue.pop_front() {
                self.begin(next, None, w, cx);
            } else {
                self.controls = Controls::default();
            }
            return;
        }
        if let Some(next) = self.controls.next_episode.take() {
            self.begin(next, None, w, cx);
            return;
        }
        if self.prefs.autoplay
            && !self.controls.next_lookup_finished
            && let Some(item) = self.playing.clone()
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

fn validate_shader_file(path: &std::path::Path) -> Result<()> {
    use std::io::Read;
    const MAX_SIZE: u64 = 32 * 1024 * 1024;
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    anyhow::ensure!(
        path.is_absolute()
            && (extension.eq_ignore_ascii_case("glsl") || extension.eq_ignore_ascii_case("hook")),
        "Choose an mpv .glsl or .hook file."
    );
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(MAX_SIZE + 1)
        .read_to_string(&mut text)?;
    anyhow::ensure!(
        text.len() as u64 <= MAX_SIZE,
        "The shader file exceeds 32 MB."
    );
    anyhow::ensure!(
        text.trim_start_matches('\u{feff}')
            .lines()
            .any(|line| line.starts_with("//!HOOK ")),
        "The file does not contain an mpv shader hook."
    );
    Ok(())
}

fn in_credits(position: f64, duration: f64, segments: &[Segment]) -> bool {
    duration > 0.
        && position > 0.
        && (segments
            .iter()
            .any(|s| s.kind == "Outro" && s.active(position))
            || duration - position <= 15_f64.min(duration * 0.1))
}

#[cfg(test)]
mod tests {
    use super::{Controls, Segment, in_credits};

    fn marker(kind: &str, start: u64, end: u64) -> Segment {
        Segment {
            kind: kind.into(),
            start_ticks: start * 10_000_000,
            end_ticks: end * 10_000_000,
        }
    }

    #[test]
    fn credits_use_markers_and_a_short_tail_for_unmarked_episodes() {
        let markers = [marker("Outro", 100, 110)];
        assert!(in_credits(102., 300., &markers));
        assert!(!in_credits(111., 300., &markers)); // Post-credits scene.
        assert!(in_credits(289., 300., &[]));
        assert!(!in_credits(5., 10., &[]));
        assert!(!in_credits(0., 0., &[]));
    }

    #[test]
    fn credit_choice_preserves_auto_skip_and_watch_credits_overrides_it() {
        let mut controls = Controls {
            segments: vec![marker("Intro", 5, 15), marker("Outro", 100, 140)],
            ..Default::default()
        };
        assert_eq!(controls.auto_skip_target(6., true), Some(15.));
        assert_eq!(controls.auto_skip_target(7., true), None);
        assert_eq!(controls.auto_skip_target(101., true), None);
        assert_eq!(controls.auto_skip_target(101., true), None);
        assert_eq!(controls.auto_skip_target(110., true), None);
        assert_eq!(controls.auto_skip_target(111., true), Some(140.));
        controls.auto_skip_target(50., true);
        controls.watching_credits = true;
        assert_eq!(controls.auto_skip_target(120., false), None);
        controls.watching_credits = false;
        assert_eq!(controls.auto_skip_target(120., false), Some(140.));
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
