use crate::jellyfin::CredentialStore as _;
use crate::jellyfin::episodes::{
    SeriesEpisodePage, SeriesResume, episode_season, first_playable_episode, first_season,
};
use crate::jellyfin::{feedback::TitleFeedback, identity::ItemRef};
mod accessibility;
mod anime;
mod artwork;
mod captions;
mod catalog_wall;
mod customization;
mod downloads;
mod editor;
mod episodes;
mod explore;
mod formats;
mod gallery;
#[cfg(any(windows, target_os = "linux"))]
mod gamepad;
mod glass;
mod history;
mod home;
mod library_picks;
mod offline;
mod scrolling;
mod services;
pub(crate) mod theme;
mod theme_media;
pub(crate) mod titlebar;
mod trickplay;
use downloads::{DownloadCategory, Downloads};
use explore::Explore;
mod playback;
use crate::{
    jellyfin::MediaChoice,
    preferences::{self, DesktopSettings},
};
use playback::{Controls, PlayerMenu};
mod screens;
use crate::{
    credentials,
    jellyfin::{CatalogQuery, Item, PAGE_SIZE, Page, PlayRequest, Route, Server, Shelf, ShelfKind},
    player::{OutputLost, Player},
};
use anyhow::{Context as _, Result};
use artwork::Artwork;
use gpui::{prelude::*, *};
use gpui_component::{
    WindowExt,
    input::{Input, InputEvent, InputState, TextareaState},
    notification::Notification,
};
use std::time::{Duration, Instant};

actions!(rustyfin, [NextPlayerControl, PreviousPlayerControl]);
const PLAYER_KEYS: &str = "RustyFinPlayer";

pub(crate) fn bind_player_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", NextPlayerControl, Some(PLAYER_KEYS)),
        KeyBinding::new("shift-tab", PreviousPlayerControl, Some(PLAYER_KEYS)),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Recommended,
    Browse,
    Collections,
    Playlists,
}

#[derive(Clone)]
enum Screen {
    Discover,
    Library(Tab, CatalogQuery),
    Search(String),
    Detail(Box<Item>, Option<String>),
    Downloads,
    DownloadedTitle(Box<Item>),
    Explore,
    ExploreTitle(Box<crate::seerr::Entry>),
    Anime,
    AnimeTitle(u64),
    Copies { item: Box<Item>, action: CopyAction },
    Live(bool),
    Guide(Box<Item>),
    Timers(bool),
}

#[derive(Clone, Copy, PartialEq)]
enum CopyAction {
    Details,
    Play { position: Option<f64> },
}

impl Screen {
    fn poster_library(&self) -> bool {
        matches!(self, Self::Library(..) | Self::Downloads)
    }

    fn cinematic_detail(&self) -> bool {
        matches!(self, Self::Detail(item, _) if matches!(item.kind.as_str(), "Movie" | "Series"))
    }

    fn page_size(&self) -> usize {
        if matches!(self, Self::Library(..)) {
            crate::jellyfin::LIBRARY_PAGE_SIZE
        } else {
            PAGE_SIZE
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum DetailPanel {
    More,
    Editions,
}

#[derive(Clone, Copy, PartialEq)]
enum SeriesFocus {
    Hero,
    Seasons,
    Episodes,
}

#[derive(Clone, Copy)]
enum LibraryReturn {
    Leaving(Instant),
    Arriving(Instant),
}

struct ViewState {
    profile: Option<String>,
    screen: Screen,
    download_category: DownloadCategory,
    reload_on_return: bool,
    return_keyboard: bool,
    search: screens::SearchState,
    settings_nav: screens::SettingsNavigation,
    page: Option<Page>,
    seasons: Vec<Item>,
    series_target: Option<Item>,
    reload_series_target: bool,
    series_target_error: bool,
    optional_details: crate::jellyfin::detail::DetailExtras,
    timers: Vec<crate::jellyfin::live::Timer>,
    choice: MediaChoice,
    info_open: bool,
    detail_panel: Option<DetailPanel>,
    detail_actions_scroll: ScrollHandle,
    detail_extra_focus: Vec<(FocusHandle, Subscription)>,
    synopsis_expanded: bool,
    series_focus: SeriesFocus,
    detail_hero: ScrollHandle,
    chapter_start: Option<usize>,
    season_segments: Option<(String, std::sync::Arc<Vec<Item>>)>,
    segment_handles: std::cell::RefCell<Vec<FocusHandle>>,
    reveal_episode: Option<String>,
    season_scroll: ScrollHandle,
    series_rows: ScrollHandle,
    next_episode_page: Option<(String, Vec<Item>)>,
    hovered_episode: Option<(String, Instant)>,
    collection_credits: Option<String>,
    cast_start: usize,
    extra_start: usize,
    similar_start: usize,
    similar_focus: Vec<FocusHandle>,
    return_to_similar: Option<usize>,
    organizer: Option<screens::Organizer>,
    editor: Option<editor::Editor>,
    subtitle_search: Option<editor::SubtitleSearch>,
    ratings: Option<std::result::Result<Vec<crate::services::Rating>, String>>,
    ratings_pending: bool,
    offset: usize,
    selection: usize,
    shelf: Option<usize>,
    scroll: ScrollHandle,
    discover_layout_size: Option<Size<Pixels>>,
    discover_gesture: OngoingScroll,
    wheel_motion: Option<scrolling::WheelMotion>,
    shelf_motion: Option<scrolling::WheelMotion>,
    continue_reflow: Option<home::ContinueReflow>,
    wall: catalog_wall::CatalogWall,
    catalog_cover: Option<screens::CatalogCover>,
    cover_anchors: screens::CoverAnchors,
}

type RetryAction = Box<dyn FnOnce(&mut Library, &mut Window, &mut Context<Library>)>;

struct FailedAction {
    message: String,
    retry: RetryAction,
    offer_display_settings: bool,
}

impl FailedAction {
    fn applies_to(&self, message: &str) -> bool {
        self.message == message
    }
}

impl ViewState {
    fn new(screen: Screen) -> Self {
        Self {
            screen,
            download_category: Default::default(),
            profile: None,
            reload_on_return: false,
            return_keyboard: false,
            search: Default::default(),
            settings_nav: Default::default(),
            page: None,
            seasons: Vec::new(),
            series_target: None,
            reload_series_target: false,
            series_target_error: false,
            optional_details: Default::default(),
            timers: vec![],
            choice: Default::default(),
            info_open: false,
            detail_panel: None,
            detail_actions_scroll: ScrollHandle::new(),
            detail_extra_focus: Vec::new(),
            synopsis_expanded: false,
            series_focus: SeriesFocus::Hero,
            detail_hero: ScrollHandle::new(),
            chapter_start: None,
            season_segments: None,
            segment_handles: Default::default(),
            reveal_episode: None,
            season_scroll: ScrollHandle::new(),
            series_rows: ScrollHandle::new(),
            next_episode_page: None,
            hovered_episode: None,
            collection_credits: None,
            cast_start: 0,
            extra_start: 0,
            similar_start: 0,
            similar_focus: Vec::new(),
            return_to_similar: None,
            organizer: None,
            editor: None,
            subtitle_search: None,
            ratings: None,
            ratings_pending: false,
            offset: 0,
            selection: 0,
            shelf: None,
            scroll: ScrollHandle::new(),
            discover_layout_size: None,
            discover_gesture: OngoingScroll::default(),
            wheel_motion: None,
            shelf_motion: None,
            continue_reflow: None,
            wall: Default::default(),
            catalog_cover: None,
            cover_anchors: Default::default(),
        }
    }
}

pub struct Library {
    #[cfg(target_os = "linux")]
    closing: bool,
    #[cfg(all(windows, target_arch = "x86_64"))]
    update: screens::UpdateState,
    _accessibility: Option<accessibility::Accessibility>,
    address: Entity<InputState>,
    password_sign_in: Option<PasswordSignIn>,
    adding_connection: Option<AddConnection>,
    search: Entity<InputState>,
    focus: FocusHandle,
    more_focus: FocusHandle,
    synopsis_focus: FocusHandle,
    chapter_focus: [FocusHandle; 6],
    feedback_focus: [FocusHandle; 3],
    edition_focus: FocusHandle,
    detail_panel_focus: FocusHandle,
    detail_current_focus: FocusHandle,
    server: Option<Server>,
    code: Option<String>,
    nearby: Vec<crate::jellyfin::discovery::Nearby>,
    busy: bool,
    message: String,
    job: Option<Task<()>>,
    playback_poll: Option<Task<()>>,
    flag_job: Option<Task<()>>,
    failed_action: Option<FailedAction>,
    home: home::Home,
    home_dirty: bool,
    home_undo: Option<preferences::HomeEdit>,
    home_undo_focus: FocusHandle,
    search_target_job: Option<Task<()>>,
    series_target_job: Option<Task<()>>,
    recent_searches: Vec<String>,
    search_delay: Option<Task<()>>,
    next_search_request: u64,
    state: ViewState,
    #[cfg(any(windows, target_os = "linux"))]
    connected_pad: Option<gamepad::Family>,
    #[cfg(any(windows, target_os = "linux"))]
    guide_selection: Option<gamepad::Family>,
    settings_overlay: Option<screens::SettingsOverlay>,
    history: history::History,
    return_fade: Option<LibraryReturn>,
    cover_return: Option<screens::CoverReturn>,
    shelves: Vec<Shelf>,
    libraries: Vec<Item>,
    library_list_job: Option<Task<()>>,
    offline: offline::Offline,
    similar_job: Option<Task<()>>,
    theme_media: theme_media::ThemeMedia,
    extras_jobs: [Option<Task<()>>; 2],
    featured: Vec<Item>,
    hero: usize,
    hero_enters_from_right: bool,
    rotate: bool,
    hdr: Option<crate::player::HdrSettings>,
    dwell: home::DwellClock,
    hero_focus: FocusHandle,
    library_preview_focus: FocusHandle,
    preview_play_focus: FocusHandle,
    preview_details_focus: FocusHandle,
    artwork: Artwork,
    startup_timeout: Option<Task<()>>,
    gallery: gallery::Gallery,
    formats: formats::CardFormats,
    navigation_focus: FocusHandle,
    search_link_focus: FocusHandle,
    search_keyboard: Option<screens::SearchKeyboard>,
    menu_focus: playback::MenuFocus,
    filters_open: bool,
    popup_menu: Option<(ElementId, Entity<gpui_component::menu::PopupMenu>)>,
    controls: Controls,
    genres: Vec<String>,
    genre_job: Option<Task<()>>,
    genre_input: Entity<InputState>,
    view_name: Entity<InputState>,
    placement_save: Option<Task<()>>,
    audio_devices: Vec<(String, String)>,
    prefs: DesktopSettings,
    custom_mpv: crate::player::mpv_config::MpvConfig,
    custom_mpv_editor: Option<Entity<TextareaState>>,
    hardware_codec_scan: crate::hardware_codecs::Scan,
    show_decode_profiles: bool,
    accounts: Vec<crate::jellyfin::Account>,
    connected: Vec<Server>,
    explore: Explore,
    services: services::Services,
    anime: anime::Anime,
    downloads: Downloads,
    keyboard: bool,
    rebind: Option<&'static str>,
    shelf_scroll: Vec<ScrollHandle>,
    scrub: Option<f32>,
    volume: f64,
    unmuted_volume: f64,
    playing: Option<Item>,
    player: Option<Player>,
    #[cfg(target_os = "linux")]
    video_image: Option<std::sync::Arc<gpui::RenderImage>>,
    #[cfg(target_os = "linux")]
    playback_cursor_hidden: bool,
    fullscreen_before_video: Option<bool>,
    generation: u64,
}

struct AddConnection {
    scroll: ScrollHandle,
    launcher: FocusHandle,
    saving: bool,
}

struct PasswordSignIn {
    username: Entity<InputState>,
    password: Entity<InputState>,
}

impl Drop for Library {
    fn drop(&mut self) {
        self.discard_stream_replacement();
    }
}

impl Library {
    #[cfg(target_os = "linux")]
    fn close_desktop_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.job = None;
        crate::window_placement::linux::forget(window);
        self.stop_theme_media(window, cx);
        self.stop();
        window
            .spawn(cx, async move |cx| {
                crate::player::reporting::flush().await;
                crate::player::wait_for_retirement().await;
                let _ = cx.update(|window, _| window.remove_window());
            })
            .detach();
        cx.notify();
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(target_os = "linux")]
        {
            let view = cx.entity().downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                view.update(cx, |this, cx| this.close_desktop_window(window, cx))
                    .is_err()
            });
        }
        cx.observe_window_bounds(window, |s, w, cx| {
            #[cfg(target_os = "linux")]
            if crate::window_placement::linux::restore_windowed_size(w) {
                return;
            }
            if let Some(placement) = crate::window_placement::Placement::capture(w, cx) {
                let delay = cx.background_executor().timer(Duration::from_millis(250));
                s.placement_save = Some(cx.background_executor().spawn(async move {
                    delay.await;
                    let _ = placement.save();
                }));
            }
        })
        .detach();
        cx.observe_window_activation(window, |s, _, _| s.gallery.input())
            .detach();
        let address =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://jellyfin.example.com"));
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search titles and people"));
        cx.subscribe_in(&address, window, |this, _, event, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                if let Some(form) = &this.password_sign_in {
                    form.username.read(cx).focus_handle(cx).focus(w, cx);
                } else {
                    this.connect(w, cx);
                }
            }
        })
        .detach();
        cx.subscribe_in(&search, window, |this, input, event, w, cx| {
            if !matches!(this.state.screen, Screen::Search(_)) {
                return;
            }
            match event {
                InputEvent::Change => {
                    let term = input.read(cx).value().trim().to_string();
                    if matches!(&this.state.screen, Screen::Search(current) if current == &term) {
                        return;
                    }
                    this.history.clear_forward();
                    this.search_delay = None;
                    this.search_target_job = None;
                    this.job = None;
                    this.busy = false;
                    this.state = ViewState::new(Screen::Search(term));
                    this.message.clear();
                    this.search_delay = Some(cx.spawn_in(w, async move |view, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(250))
                            .await;
                        let _ = view.update_in(cx, |s, w, cx| {
                            s.search_delay = None;
                            s.load(w, cx);
                        });
                    }));
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.submit_search(w, cx);
                }
                _ => {}
            }
        })
        .detach();
        #[cfg(target_os = "windows")]
        let (server, message) = match credentials::DesktopCredentials
            .load()
            .and_then(|a| a.map(crate::jellyfin::restore).transpose())
        {
            Ok(server) => (server, String::new()),
            Err(error) => (None, format!("Could not restore your sign-in. {error}")),
        };
        #[cfg(target_os = "linux")]
        let (server, message) = (None, String::new());
        let mut view = Self {
            #[cfg(target_os = "linux")]
            closing: false,
            #[cfg(all(windows, target_arch = "x86_64"))]
            update: Default::default(),
            _accessibility: accessibility::Accessibility::attach(window, cx),
            focus: cx.focus_handle(),
            more_focus: cx.focus_handle(),
            synopsis_focus: cx.focus_handle(),
            chapter_focus: std::array::from_fn(|_| cx.focus_handle()),
            feedback_focus: std::array::from_fn(|_| cx.focus_handle()),
            edition_focus: cx.focus_handle(),
            detail_panel_focus: cx.focus_handle(),
            detail_current_focus: cx.focus_handle(),
            address,
            password_sign_in: None,
            adding_connection: None,
            search,
            server,
            message,
            code: None,
            nearby: vec![],
            busy: false,
            job: None,
            playback_poll: None,
            flag_job: None,
            failed_action: None,
            home: Default::default(),
            home_dirty: false,
            home_undo: None,
            home_undo_focus: cx.focus_handle(),
            search_target_job: None,
            series_target_job: None,
            recent_searches: vec![],
            search_delay: None,
            next_search_request: 0,
            state: ViewState::new(Screen::Discover),
            #[cfg(any(windows, target_os = "linux"))]
            connected_pad: None,
            #[cfg(any(windows, target_os = "linux"))]
            guide_selection: None,
            settings_overlay: None,
            history: Default::default(),
            return_fade: None,
            cover_return: None,
            shelves: vec![],
            libraries: vec![],
            library_list_job: None,
            offline: Default::default(),
            similar_job: None,
            theme_media: Default::default(),
            extras_jobs: Default::default(),
            featured: vec![],
            hero: 0,
            hero_enters_from_right: true,
            rotate: true,
            hdr: None,
            dwell: Default::default(),
            hero_focus: cx.focus_handle(),
            library_preview_focus: cx.focus_handle(),
            preview_play_focus: cx.focus_handle(),
            preview_details_focus: cx.focus_handle(),
            artwork: Artwork::default(),
            startup_timeout: None,
            gallery: Default::default(),
            formats: Default::default(),
            navigation_focus: cx.focus_handle(),
            search_link_focus: cx.focus_handle(),
            search_keyboard: None,
            menu_focus: playback::MenuFocus::new(cx),
            filters_open: false,
            popup_menu: None,
            controls: Default::default(),
            genres: vec![],
            genre_job: None,
            genre_input: cx.new(|cx| InputState::new(window, cx).placeholder("Genre name")),
            view_name: cx.new(|cx| InputState::new(window, cx).placeholder("Name this view")),
            placement_save: None,
            audio_devices: crate::player::audio_devices().unwrap_or_default(),
            prefs: Default::default(),
            custom_mpv: Default::default(),
            custom_mpv_editor: None,
            hardware_codec_scan: Default::default(),
            show_decode_profiles: true,
            accounts: vec![],
            connected: vec![],
            explore: Explore::new(window, cx),
            services: services::Services::new(window, cx),
            anime: anime::Anime::new(window, cx),
            downloads: Default::default(),
            shelf_scroll: vec![],
            keyboard: false,
            rebind: None,
            scrub: None,
            volume: 1.,
            unmuted_volume: 1.,
            playing: None,
            player: None,
            #[cfg(target_os = "linux")]
            video_image: None,
            #[cfg(target_os = "linux")]
            playback_cursor_hidden: false,
            fullscreen_before_video: None,
            generation: 0,
        };
        cx.on_focus(&view.more_focus, window, |s, _, cx| {
            s.state.detail_actions_scroll.scroll_to_item(1);
            cx.notify();
        })
        .detach();
        if cfg!(target_os = "linux") || view.server.is_some() {
            // A stalled account probe or image request must never lock out navigation.
            let deadline = cx.background_executor().timer(Duration::from_secs(2));
            view.startup_timeout = Some(cx.spawn(async move |view, cx| {
                deadline.await;
                let _ = view.update(cx, |s, cx| {
                    s.startup_timeout = None;
                    cx.notify();
                });
            }));
        }
        #[cfg(any(windows, target_os = "linux"))]
        gamepad::listen(window, cx);
        #[cfg(target_os = "windows")]
        view.load_preferences();
        #[cfg(target_os = "linux")]
        view.restore_desktop_sign_in(window, cx);
        if view.server.is_some() {
            view.focus.focus(window, cx);
            view.load(window, cx);
        } else {
            view.address.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.spawn_in(window, async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if view
                    .update_in(cx, |s, w, cx| {
                        s.tick_library_picks(w, cx);
                        s.download_tick(w, cx);
                        s.refresh_library_connection(w, cx);
                        s.refresh_live_shelf(w, cx);
                        s.refresh_featured_if_due(w, cx);
                        s.update_presence();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |view, cx| {
            let mut interval = Duration::from_millis(100);
            loop {
                cx.background_executor().timer(interval).await;
                let Ok(active) = view.update_in(cx, |s, w, cx| {
                    let active = s.carousel_running(w, cx);
                    s.dwell.advance(active, Instant::now());
                    if active {
                        if s.dwell.fraction() >= 1. {
                            s.set_hero((s.hero + 1) % s.featured.len(), cx);
                        } else {
                            cx.notify();
                        }
                    }
                    active
                }) else {
                    break;
                };
                interval = Duration::from_millis(if active { 100 } else { 350 });
            }
        })
        .detach();
        view
    }

    fn work<T: Send + 'static>(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) -> Result<()> + 'static,
    ) {
        self.start_work(window, cx, work, done, None);
    }

    // Opt in for operations that are safe to repeat with the same arguments.
    fn retryable_work<T: Send + 'static>(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T> + Clone + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) -> Result<()> + Clone + 'static,
    ) {
        let repeat_work = work.clone();
        let repeat_done = done.clone();
        let retry = Box::new(
            move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                s.retryable_work(w, cx, repeat_work, repeat_done);
            },
        );
        self.start_work(window, cx, work, done, Some(retry));
    }

    // Keep just the current foreground operation. Replacing its task cancels
    // delivery of stale results after navigation or an account change.
    fn start_work<T: Send + 'static>(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) -> Result<()> + 'static,
        retry: Option<RetryAction>,
    ) {
        self.message.clear();
        self.failed_action = None;
        self.busy = true;
        let worker = cx.background_executor().spawn(async move { work() });
        self.job = Some(cx.spawn_in(window, async move |view, cx| {
            let result = worker.await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.busy = false;
                let (result, retry) = match result {
                    Ok(value) => (done(this, value, window, cx), None),
                    Err(error) => (Err(error), retry),
                };
                if let Err(e) = result {
                    if let Some(p) = this.player.as_mut().filter(|_| !this.controls.mini) {
                        this.controls.warning = format!("{e:#}");
                        p.panel_open = true;
                        this.menu_focus.origin = PlayerMenu::Settings;
                        this.menu_focus.entering.set(true);
                        this.controls.menu = PlayerMenu::Settings;
                        p.wake_controls();
                    } else {
                        let message = format!("{e:#}");
                        if let Some(retry) = retry {
                            this.failed_notice(message, false, retry);
                        } else {
                            this.message = message;
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn failed_notice(&mut self, message: String, offer_display_settings: bool, retry: RetryAction) {
        self.failed_action = Some(FailedAction {
            message: message.clone(),
            retry,
            offer_display_settings,
        });
        self.message = message;
    }

    fn retry_notice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(action) = self.failed_action.take()
            && action.applies_to(&self.message)
        {
            self.message.clear();
            (action.retry)(self, w, cx);
            cx.notify();
        }
    }

    fn add_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.adding_connection.is_some() {
            return;
        }
        self.adding_connection = Some(AddConnection {
            scroll: ScrollHandle::new(),
            launcher: window.focused(cx).unwrap_or_else(|| self.focus.clone()),
            saving: false,
        });
        self.nearby.clear();
        self.message.clear();
        self.failed_action = None;
        self.address
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.address.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn end_add_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .adding_connection
            .as_ref()
            .is_some_and(|flow| flow.saving)
        {
            return;
        }
        if let Some(flow) = self.adding_connection.take() {
            self.cancel_pairing(window, cx);
            self.message.clear();
            self.failed_action = None;
            flow.launcher.focus(window, cx);
        }
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || (self.server.is_some() && self.adding_connection.is_none())
            || self.code.is_some()
        {
            return;
        }
        let address = self.address.read(cx).value().to_string();
        self.work(window, cx, move || {
            let server = crate::jellyfin::connect(&address)?;
            let pair = server.pair()?;
            Ok((server, pair))
        }, |this, (server, pair), window, cx| {
            let Some(pair) = pair else {
                this.show_password_sign_in(window, cx);
                this.message = "Quick Connect is unavailable on this server. Sign in with your Jellyfin username and password.".into();
                return Ok(());
            };
            this.code = Some(pair.code);
            this.focus.focus(window, cx);
            this.job = Some(cx.spawn_in(window, async move |view, cx| {
                let clock = crate::jellyfin::account::PairingClock::new(Instant::now());
                let signed_in = loop {
                    cx.background_executor().timer(crate::jellyfin::account::PairingClock::POLL_INTERVAL).await;
                    if let Err(error) = clock.check(Instant::now()) {
                        break Err(error);
                    }
                    let server = server.clone();
                    let secret = pair.secret.clone();
                    match cx.background_executor().spawn(async move { server.claim(&secret) }).await {
                        Ok(Some(account)) => break Ok(account),
                        Ok(None) => {}
                        Err(e) => break Err(e),
                    }
                };
                let _ = view.update_in(cx, |this, window, cx| {
                    this.code = None;
                    if let Err(e) = signed_in.and_then(|a| this.finish_sign_in(a, window, cx)) {
                        this.message = format!("{e:#}");
                    }
                    cx.notify();
                });
            }));
            Ok(())
        });
    }

    fn show_password_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_pairing(window, cx);
        self.message.clear();
        let username = cx.new(|cx| InputState::new(window, cx));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        cx.subscribe_in(&username, window, |s, _, event, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && let Some(form) = &s.password_sign_in
            {
                form.password.read(cx).focus_handle(cx).focus(w, cx);
            }
        })
        .detach();
        cx.subscribe_in(&password, window, |s, _, event, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.sign_in_with_password(w, cx);
            }
        })
        .detach();
        if !self.address.read(cx).value().trim().is_empty() {
            username.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.password_sign_in = Some(PasswordSignIn { username, password });
        cx.notify();
    }

    fn sign_in_with_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || (self.server.is_some() && self.adding_connection.is_none()) {
            return;
        }
        let Some(form) = &self.password_sign_in else {
            return;
        };
        let username = form.username.read(cx).value().trim().to_owned();
        if username.is_empty() {
            self.message = "Enter your Jellyfin username.".into();
            form.username.read(cx).focus_handle(cx).focus(window, cx);
            cx.notify();
            return;
        }
        let password = form.password.read(cx).value().to_string();
        let address = self.address.read(cx).value().to_string();
        self.work(
            window,
            cx,
            move || {
                let server = crate::jellyfin::connect(&address)?;
                server.authenticate_by_name(&username, &password)
            },
            |s, account, w, cx| s.finish_sign_in(account, w, cx),
        );
    }

    #[cfg(target_os = "linux")]
    fn restore_desktop_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.work(
            window,
            cx,
            || {
                let vault = credentials::DesktopCredentials;
                let profiles = vault.profiles()?;
                let server = vault.load()?.map(crate::jellyfin::restore).transpose()?;
                Ok((server, profiles))
            },
            |this, (server, profiles), window, cx| {
                this.accounts = profiles;
                this.server = server;
                this.load_preferences();
                if this.server.is_some() {
                    this.focus.focus(window, cx);
                    this.load(window, cx);
                }
                Ok(())
            },
        );
    }

    fn finish_sign_in(
        &mut self,
        account: crate::jellyfin::Account,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let known = self
            .accounts
            .iter()
            .any(|saved| saved.key() == account.key());
        if let Some(flow) = &mut self.adding_connection {
            anyhow::ensure!(
                self.server
                    .as_ref()
                    .and_then(Server::identity)
                    .is_none_or(|active| active.key != account.key()),
                "This Jellyfin account is already active."
            );
            flow.saving = true;
            self.work(
                window,
                cx,
                move || {
                    let result = (|| -> Result<()> {
                        let server = crate::jellyfin::restore(account.clone())?;
                        if server.needs_new_profile_defaults(known) {
                            let mut defaults = DesktopSettings::default();
                            defaults.home.featured.modes =
                                [preferences::FeaturedMode::ForYou].into();
                            preferences::save(
                                &server.profile_path()?.join("preferences.json"),
                                &defaults,
                            )?;
                        }
                        credentials::DesktopCredentials.save_profile(&account)
                    })();
                    Ok((account, result))
                },
                |s, (account, result), w, cx| {
                    if let Some(flow) = &mut s.adding_connection {
                        flow.saving = false;
                    }
                    result.context("Could not save the Jellyfin connection.")?;
                    s.remember_account(account);
                    if let Some(primary) = &s.server {
                        s.connected =
                            crate::jellyfin::federation::connections(primary, &s.accounts);
                    }
                    if s.prefs.network.all_servers {
                        s.reset_home_cache();
                    }
                    s.end_add_connection(w, cx);
                    w.push_notification(Notification::success("Jellyfin connection added."), cx);
                    Ok(())
                },
            );
            return Ok(());
        }
        self.work(
            window,
            cx,
            move || {
                let server = crate::jellyfin::restore(account.clone())?;
                let new_profile = server.needs_new_profile_defaults(known);
                let saved = credentials::DesktopCredentials.save(&account);
                Ok((server, account, new_profile, saved))
            },
            |this, (server, account, new_profile, saved), window, cx| {
                this.remember_account(account);
                this.password_sign_in = None;
                this.server = Some(server);
                this.focus.focus(window, cx);
                this.load_preferences();
                if new_profile {
                    this.prefs.home.featured.modes = [preferences::FeaturedMode::ForYou].into();
                    this.save_preferences(cx);
                }
                this.load(window, cx);
                if let Err(error) = saved {
                    this.message = format!(
                        "Signed in for this session. Could not save the credential. {error}"
                    );
                }
                Ok(())
            },
        );
        Ok(())
    }

    fn remember_account(&mut self, account: crate::jellyfin::Account) {
        let key = account.key();
        if let Some(old) = self.accounts.iter_mut().find(|old| old.key() == key) {
            *old = account;
        } else {
            self.accounts.push(account);
        }
    }

    fn cancel_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.job = None;
        self.code = None;
        self.password_sign_in = None;
        self.busy = false;
        self.address.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.work(
            window,
            cx,
            || {
                let vault = credentials::DesktopCredentials;
                vault.clear()?;
                vault.profiles()
            },
            |this, profiles, window, cx| {
                this.accounts = profiles;
                this.clear_session(window, cx);
                Ok(())
            },
        );
    }

    fn clear_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_theme_media(window, cx);
        self.series_target_job = None;
        self.similar_job = None;
        self.extras_jobs = Default::default();
        self.return_fade = None;
        self.cover_return = None;
        self.stop();
        self.failed_action = None;
        self.rebind = None;
        self.server = None;
        self.settings_overlay = None;
        self.adding_connection = None;
        self.explore = Explore::new(window, cx);
        self.services = services::Services::new(window, cx);
        self.anime = anime::Anime::new(window, cx);
        self.controls = Default::default();
        self.load_preferences();
        self.flag_job = None;
        self.reset_home_cache();
        self.history.clear();
        self.libraries.clear();
        self.library_list_job = None;
        self.artwork.clear(window, cx);
        self.playing = None;
        self.search_target_job = None;
        self.search_delay = None;
        self.state = ViewState::new(Screen::Discover);
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.message.clear();
        self.cancel_pairing(window, cx);
    }

    fn choose_account(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self
            .accounts
            .iter()
            .find(|account| account.key() == key)
            .cloned()
        else {
            return;
        };
        self.work(
            w,
            cx,
            move || {
                let server = crate::jellyfin::restore(account.clone())?;
                credentials::DesktopCredentials.save(&account)?;
                Ok(server)
            },
            |this, server, w, cx| {
                this.clear_session(w, cx);
                this.server = Some(server);
                this.load_preferences();
                this.navigate(Screen::Discover, w, cx);
                Ok(())
            },
        );
    }

    fn leave_view(&mut self, window: &mut Window, cx: &mut App) {
        self.stop_theme_media(window, cx);
        if self.series_target_job.take().is_some() {
            self.state.reload_series_target = true;
        }
        self.state.return_keyboard = self.keyboard;
        self.state.settings_nav.remember(window, cx);
        self.search_keyboard = None;
        self.state.wheel_motion = None;
        self.state.shelf_motion = None;
        self.state.continue_reflow = None;
        let has_search_results =
            matches!(self.state.screen, Screen::Search(_)) && !self.state.search.groups.is_empty();
        self.state.reload_on_return |= !has_search_results
            && (self.busy || self.search_delay.is_some() || !self.message.is_empty());
        self.similar_job = None;
        self.extras_jobs = Default::default();
        self.return_fade = None;
        self.cover_return = None;
        self.search_target_job = None;
        self.search_delay = None;
        self.job = None;
        self.busy = false;
        self.message.clear();
        self.failed_action = None;
        self.rebind = None;
        self.filters_open = false;
        self.popup_menu = None;
        self.downloads.set_activity_open(false);
        self.keyboard = false;
        self.state.wall.suspend();
        self.dwell.reset();
    }

    fn navigate(&mut self, screen: Screen, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_overlay = None;
        self.leave_view(window, cx);
        let profile = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        if self.state.profile.is_none() {
            self.state.profile.clone_from(&profile);
        }
        self.history.visit(&mut self.state, screen);
        self.state.profile = profile;
        if let Screen::Search(term) = &self.state.screen {
            if self.search.read(cx).value().as_ref() != term {
                self.search
                    .update(cx, |input, cx| input.set_value(term.clone(), window, cx));
            }
            self.search.read(cx).focus_handle(cx).focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
        self.load(window, cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding_connection.is_some() {
            self.end_add_connection(window, cx);
            return;
        }
        if self.settings_overlay.is_some() {
            self.back_settings(window, cx);
            return;
        }
        if self.state.organizer.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
            return;
        }
        if self.search_keyboard.take().is_some() {
            self.search.read(cx).focus_handle(cx).focus(window, cx);
            cx.notify();
            return;
        }
        if let Some(panel) = self.state.detail_panel.take() {
            self.state.detail_extra_focus.clear();
            if panel == DetailPanel::More {
                self.state.detail_actions_scroll.scroll_to_item(1);
            }
            self.detail_launcher(panel).focus(window, cx);
            cx.notify();
            return;
        }
        if self.cover_return.is_some() {
            return;
        }
        if scrolling::animations_enabled(cx)
            && let Some(cover) = self.prepare_cover_return(window)
        {
            self.cover_return = Some(cover);
            cx.notify();
            return;
        }
        if scrolling::animations_enabled(cx)
            && matches!(self.state.screen, Screen::Detail(..))
            && self
                .history
                .back
                .last()
                .is_some_and(|s| matches!(s.screen, Screen::Library(..)))
        {
            self.return_fade
                .get_or_insert_with(|| LibraryReturn::Leaving(Instant::now()));
            cx.notify();
            return;
        }
        self.return_fade = None;
        self.restore_view(NavigationDirection::Back, window, cx);
    }

    fn return_opacity(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let Some(transition) = self.return_fade else {
            return 1.;
        };
        let eased = |start: Instant, seconds: f32| {
            let t = (start.elapsed().as_secs_f32() / seconds).min(1.);
            t * t * (3. - 2. * t)
        };
        window.request_animation_frame();
        match transition {
            LibraryReturn::Leaving(start) => {
                let opacity = 1. - eased(start, 0.085);
                if opacity <= 0. {
                    self.restore_view(NavigationDirection::Back, window, cx);
                    self.return_fade = Some(LibraryReturn::Arriving(Instant::now()));
                }
                opacity
            }
            LibraryReturn::Arriving(start) => {
                let opacity = eased(start, 0.12);
                if opacity >= 1. {
                    self.return_fade = None;
                }
                opacity
            }
        }
    }

    fn restore_view(
        &mut self,
        direction: NavigationDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dest) = self.history.destination(direction) else {
            return;
        };
        if let Some(key) = dest.profile.clone()
            && !self.activate_profile(&key, window, cx)
        {
            return;
        }
        self.leave_view(window, cx);
        self.history.go(&mut self.state, direction);
        self.keyboard = self.state.return_keyboard || self.state.screen.poster_library();
        if matches!(self.state.screen, Screen::Downloads) {
            self.state.wall.invalidate();
        }
        self.state.ratings_pending = false;
        if matches!(self.state.screen, Screen::Discover)
            && let Some(row) = self.state.shelf
        {
            if let Some(shelf) = self.shelves.get(row) {
                self.state.selection = self
                    .state
                    .selection
                    .min(shelf.items.len().saturating_sub(1));
            } else {
                self.state.shelf = None;
                self.state.selection = 0;
            }
        }
        if let Screen::Search(term) = &self.state.screen
            && self.search.read(cx).value().trim() != term
        {
            self.search
                .update(cx, |input, cx| input.set_value(term.clone(), window, cx));
        }
        if std::mem::take(&mut self.state.reload_on_return)
            || matches!(
                self.state.screen,
                Screen::Explore | Screen::ExploreTitle(_) | Screen::Anime | Screen::AnimeTitle(_)
            )
        {
            self.load(window, cx);
        }
        if self.state.search.restore_focus(window, cx) {
            if let Some(row) = self
                .state
                .search
                .focused_group_row(self.search_pending(), window)
            {
                self.state.scroll.scroll_to_item(row);
            }
            cx.notify();
            return;
        }
        if self.state.settings_nav.restore(window, cx) {
            cx.notify();
            return;
        }
        if let Some(index) = self.state.return_to_similar.take() {
            self.focus_similar(index, window, cx);
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.server.clone() else {
            return;
        };
        self.refresh_library_connection(window, cx);
        if let Screen::Detail(item, _) = &self.state.screen
            && self.is_offline(Some(item))
        {
            self.load_offline_detail(window, cx);
            return;
        }
        let offset = self.state.offset;
        match self.state.screen.clone() {
            Screen::Discover if self.is_offline(None) => self.load_offline_home(window, cx, false),
            Screen::Discover if self.offline.checked && !self.is_offline(None) => {
                self.load_home(window, cx)
            }
            Screen::Explore => self.load_explore(window, cx),
            Screen::ExploreTitle(entry) => self.load_explore_title(*entry, window, cx),
            Screen::Anime => self.load_anime(window, cx),
            Screen::AnimeTitle(id) => self.load_anime_title(id, window, cx),
            Screen::Live(favorites) => {
                let servers = self.browse_servers();
                self.retryable_work(
                    window,
                    cx,
                    move || {
                        crate::jellyfin::federation::combined_page(&servers, offset, |s, start| {
                            s.channels(favorites, start)
                        })
                    },
                    Self::receive_combined,
                );
            }
            Screen::Guide(channel) => {
                if let Some(server) = self.source_server(channel.origin.as_deref()) {
                    self.retryable_work(
                        window,
                        cx,
                        move || server.schedule(&channel.id, offset),
                        Self::receive_page,
                    );
                }
            }
            Screen::Timers(series) => self.retryable_work(
                window,
                cx,
                move || server.timers(series),
                |s, list, _, _| {
                    s.state.timers = list;
                    Ok(())
                },
            ),
            Screen::Library(..) => cx.notify(),
            Screen::Search(query) if !query.is_empty() && !self.is_offline(None) => {
                self.load_search(query, window, cx)
            }
            Screen::Detail(item, _) if item.playable() => {
                let Some(server) = self.source_server(item.origin.as_deref()) else {
                    self.message = "This title’s Jellyfin account is unavailable.".into();
                    cx.notify();
                    return;
                };
                self.retryable_work(
                    window,
                    cx,
                    move || {
                        let mut full = server.item(&item.id)?;
                        if let Ok(path) = server.profile_path() {
                            rustyfin_core::jellyfin::catalog_cache::remember_title(&path, &full);
                        }
                        full.showcase_source = item.showcase_source;
                        let mut choice = preferences::load(&preferences::item_path(
                            &server.profile_path()?,
                            &item.id,
                        ))?;
                        full.apply_showcase_choice(&mut choice);
                        Ok((full, choice))
                    },
                    |s, (item, choice), _, _| {
                        s.state.screen = Screen::Detail(Box::new(item), None);
                        s.state.choice = choice;
                        Ok(())
                    },
                );
            }
            Screen::Detail(item, _) if item.kind == "BoxSet" => {
                self.load_collection(item, window, cx);
            }
            Screen::Detail(item, season) if !item.playable() => {
                let Some(server) = self.source_server(item.origin.as_deref()) else {
                    self.message = "This title’s Jellyfin account is unavailable.".into();
                    cx.notify();
                    return;
                };
                let previous_segments = self.state.season_segments.clone();
                let known = self.state.seasons.clone();
                let hydrate = self.state.page.is_none() && offset == 0 && known.is_empty();
                let origin = item
                    .origin
                    .clone()
                    .or_else(|| server.identity().map(|a| a.key()));
                let cached_target = self.state.series_target.clone().or_else(|| {
                    if self.home_dirty || !self.home.continue_ready(origin.as_deref()) {
                        return None;
                    }
                    self.shelves
                        .iter()
                        .find(|r| r.kind == ShelfKind::Continue)?
                        .items
                        .iter()
                        .find(|ep| ep.series_id.as_ref() == Some(&item.id) && ep.origin == origin)
                        .cloned()
                });
                self.retryable_work(
                    window,
                    cx,
                    move || {
                        let item = if hydrate {
                            Box::new(server.item(&item.id).unwrap_or(*item))
                        } else {
                            item
                        };
                        let seasons = if item.kind == "Series" && known.is_empty() {
                            server.seasons(&item.id)?
                        } else {
                            known
                        };
                        let target = cached_target;
                        let season = season
                            .or_else(|| {
                                target
                                    .as_ref()
                                    .and_then(|ep| episode_season(ep, &seasons))
                                    .map(str::to_owned)
                            })
                            .or_else(|| first_season(&seasons).map(|s| s.id.clone()));
                        let (page, start) = server.children_page(
                            &item,
                            season.as_deref(),
                            offset,
                            target.as_ref().filter(|_| hydrate),
                        )?;
                        if let Ok(path) = server.profile_path() {
                            rustyfin_core::jellyfin::catalog_cache::remember_title(&path, &item);
                            rustyfin_core::jellyfin::catalog_cache::remember_page(
                                &path,
                                rustyfin_core::jellyfin::catalog_cache::View::Children { item: &item.id, season: season.as_deref() },
                                start,
                                &page,
                            );
                            if !seasons.is_empty() {
                                rustyfin_core::jellyfin::catalog_cache::remember_page(
                                    &path,
                                    rustyfin_core::jellyfin::catalog_cache::View::Seasons(&item.id),
                                    0,
                                    &Page {
                                        items: seasons.clone(),
                                        total_record_count: seasons.len(),
                                    },
                                );
                            }
                        }
                        let segments = season
                            .as_ref()
                            .filter(|_| {
                                item.kind == "Series" && page.total_record_count > page.items.len()
                            })
                            .and_then(|id| {
                                previous_segments.filter(|(old, _)| old == id).or_else(|| {
                                    server
                                        .season_episode_index(&item.id, id)
                                        .ok()
                                        .map(|episodes| (id.clone(), std::sync::Arc::new(episodes)))
                                })
                            });
                        Ok((page, seasons, season, item, target, start, segments))
                    },
                    move |s, (page, seasons, season, item, target, start, segments), w, cx| {
                        s.state.season_segments = segments;
                        s.state.screen = Screen::Detail(item, season);
                        s.state.seasons = seasons;
                        if let Screen::Detail(_, Some(id)) = &s.state.screen
                            && let Some(index) =
                                s.state.seasons.iter().position(|part| &part.id == id)
                        {
                            s.state.season_scroll.scroll_to_item(index);
                        }
                        if hydrate {
                            s.state.selection = target
                                .as_ref()
                                .and_then(|ep| page.items.iter().position(|i| i.id == ep.id))
                                .unwrap_or(0);
                        }
                        s.state.offset = start;
                        if s.state.series_target.is_none() {
                            s.state.series_target = target;
                        }
                        Self::receive_page(s, page, w, cx)?;
                        if hydrate && s.state.series_target.is_none()
                            || s.state.reload_series_target
                        {
                            s.load_series_target(hydrate, w, cx);
                        }
                        Ok(())
                    },
                );
            }
            _ => {
                self.busy = false;
                cx.notify();
            }
        }
    }

    fn load_series_target(&mut self, follow: bool, w: &Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.state.reload_series_target) {
            self.series_target_job = None;
        }
        let Screen::Detail(item, season) = &self.state.screen else {
            return;
        };
        if self.is_offline(Some(item)) {
            return;
        }
        if item.kind != "Series" || self.series_target_job.is_some() {
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let item = item.clone();
        let seasons = self.state.seasons.clone();
        let initial_season = season.clone();
        let selected_season = season.clone();
        let offset = self.state.offset;
        let current_page = self.state.page.clone();
        self.state.series_target_error = false;
        let worker = cx.background_executor().spawn(async move {
            server.series_resume(
                &item,
                &seasons,
                selected_season.as_deref(),
                current_page.as_ref(),
                offset,
                follow,
            )
        });
        self.series_target_job = Some(cx.spawn_in(w, async move |view, cx| {
            let result = worker.await;
            let _ = view.update_in(cx, |s, w, cx| {
                s.series_target_job = None;
                let Screen::Detail(_, season) = &mut s.state.screen else {
                    return;
                };
                match result {
                    Ok(SeriesResume { target, location }) => {
                        if follow
                            && *season == initial_season
                            && s.state.offset == offset
                            && !s.busy
                            && s.state.series_focus == SeriesFocus::Hero
                            && s.state.detail_panel.is_none()
                            && s.state.scroll.offset().y == px(0.)
                            && s.focus.is_focused(w)
                        {
                            if let Some(SeriesEpisodePage {
                                season_id,
                                page,
                                offset,
                            }) = location
                            {
                                *season = season_id;
                                s.state.page = Some(page);
                                s.state.offset = offset;
                                if let Some(index) = s
                                    .state
                                    .seasons
                                    .iter()
                                    .position(|part| Some(&part.id) == season.as_ref())
                                {
                                    s.state.season_scroll.scroll_to_item(index);
                                }
                            }
                            if let Some(ep) = &target
                                && let Some(index) = s
                                    .state
                                    .page
                                    .as_ref()
                                    .and_then(|p| p.items.iter().position(|e| e.id == ep.id))
                            {
                                s.state.selection = index;
                            }
                        }
                        s.state.series_target = target;
                    }
                    Err(_) => s.state.series_target_error = true,
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn browse_servers(&self) -> Vec<Server> {
        let mut servers: Vec<_> = self.server.clone().into_iter().collect();
        if self.prefs.network.all_servers {
            servers.extend(self.connected.clone());
        }
        servers
    }
    fn source_server(&self, origin: Option<&str>) -> Option<Server> {
        match &self.server {
            Some(primary) => primary.source_server(&self.connected, &self.accounts, origin),
            None => {
                let key = origin?;
                self.connected
                    .iter()
                    .find(|s| s.identity().is_some_and(|a| a.key == key))
                    .cloned()
                    .or_else(|| {
                        crate::jellyfin::restore(
                            self.accounts.iter().find(|a| a.key() == key)?.clone(),
                        )
                        .ok()
                    })
            }
        }
    }
    fn receive_combined(
        &mut self,
        (page, missing): (Page, Vec<String>),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !missing.is_empty() {
            self.message = format!("Unavailable servers · {}", missing.join(", "));
        }
        Self::receive_page(self, page, w, cx)
    }
    fn receive_page(&mut self, page: Page, _: &mut Window, _: &mut Context<Self>) -> Result<()> {
        if let Some(id) = &self.state.reveal_episode {
            if let Some(index) = page.items.iter().position(|ep| &ep.id == id) {
                self.state.selection = index;
                self.state.series_focus = SeriesFocus::Episodes;
            } else {
                self.state.reveal_episode = None;
            }
        }
        self.state.next_episode_page = None;
        self.state.page = Some(page);
        Ok(())
    }

    fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state.screen, Screen::Discover) && self.home.loading() && !self.home_dirty
        {
            return;
        }
        self.similar_job = None;
        self.extras_jobs = Default::default();
        self.state.optional_details = Default::default();
        self.state.extra_start = 0;
        if matches!(self.state.screen, Screen::Library(..)) {
            self.state.wall.invalidate();
        }
        self.library_list_job = None;
        self.formats.clear();
        self.artwork.retry();
        self.search_target_job = None;
        if matches!(self.state.screen, Screen::Discover) {
            self.home_dirty = true;
        }
        if matches!(&self.state.screen, Screen::Detail(i, _) if i.kind == "Series") {
            self.series_target_job = None;
            self.state.season_segments = None;
            self.state.reload_series_target = true;
            self.state.series_target = None;
            self.home_dirty = true;
        }
        self.load(w, cx);
    }

    fn turn_page(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.state.screen, Screen::Detail(item, _) if item.kind == "BoxSet") {
            self.move_collection_selection(if forward { "pagedown" } else { "pageup" }, w);
            cx.notify();
            return;
        }
        let Some(page) = &self.state.page else { return };
        let offset = if forward {
            self.state.offset + self.state.screen.page_size()
        } else {
            self.state
                .offset
                .saturating_sub(self.state.screen.page_size())
        };
        if offset == self.state.offset || offset >= page.total_record_count {
            return;
        }
        self.state.offset = offset;
        self.state.selection = 0;
        self.state.page = None;
        self.state.scroll = ScrollHandle::new();
        self.state.wheel_motion = None;
        self.load(w, cx);
    }

    fn set_hero(&mut self, index: usize, cx: &mut Context<Self>) {
        let count = self.featured.len();
        if index == self.hero || index >= count {
            return;
        }
        let forward = (index + count - self.hero.min(count - 1)) % count;
        self.hero_enters_from_right = forward <= count - forward;
        self.hero = index;
        self.dwell.reset();
        cx.notify();
    }

    fn detail_server(&self) -> Option<Server> {
        let Screen::Detail(item, _) = &self.state.screen else {
            return None;
        };
        self.source_server(item.origin.as_deref())
    }

    fn owns_download_scope(&self, item: &Item) -> bool {
        item.may_download_for(self.server.as_ref())
    }
    fn activate_profile(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self
            .server
            .as_ref()
            .and_then(Server::identity)
            .is_some_and(|a| a.key() == key)
        {
            return true;
        }
        let Some(a) = self.accounts.iter().find(|a| a.key() == key).cloned() else {
            self.message = "Pair this Jellyfin server again to open this title.".into();
            cx.notify();
            return false;
        };
        match crate::jellyfin::restore(a.clone()).and_then(|server| {
            credentials::DesktopCredentials.save(&a)?;
            Ok(server)
        }) {
            Ok(server) => {
                self.stop();
                self.flag_job = None;
                self.reset_home_cache();
                self.services = services::Services::new(w, cx);
                self.anime = anime::Anime::new(w, cx);
                self.server = Some(server);
                self.libraries.clear();
                self.library_list_job = None;
                self.artwork.clear(w, cx);
                self.explore = Explore::new(w, cx);
                self.load_preferences();
                true
            }
            Err(e) => {
                self.message = e.to_string();
                cx.notify();
                false
            }
        }
    }
    fn open_item(&mut self, item: Item, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state.screen, Screen::Downloads) {
            if let Some(index) = self.state.wall.index_of(&item.id) {
                self.state.selection = index;
            }
            self.navigate(Screen::DownloadedTitle(Box::new(item)), w, cx);
            return;
        }
        self.state.return_to_similar = self
            .state
            .optional_details
            .related_items()
            .iter()
            .position(|i| i.id == item.id && i.origin == item.origin);
        let cover = self.catalog_cover_for(&item, w, cx);
        if matches!(self.state.screen, Screen::Library(..))
            && let Some(index) = self.state.wall.index_of(&item.id)
        {
            self.state.selection = index;
        }
        if !item.copies.is_empty() {
            self.navigate(
                Screen::Copies {
                    item: Box::new(item),
                    action: CopyAction::Details,
                },
                w,
                cx,
            );
        } else {
            self.navigate(Screen::Detail(Box::new(item), None), w, cx);
            self.state.catalog_cover = cover;
        }
    }
    fn play_item(&mut self, item: Item, w: &mut Window, cx: &mut Context<Self>) {
        self.play_item_at(item, None, w, cx);
    }
    fn start_player(
        &mut self,
        request: PlayRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.start_player_with_presenter(
            request,
            window,
            cx,
            #[cfg(target_os = "linux")]
            true,
        )
    }

    #[cfg(target_os = "linux")]
    fn reopen_on_presenter(
        &mut self,
        request: PlayRequest,
        panel_open: bool,
        allow_direct: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if self.controls.stream_replacement.is_some() {
            drop(self.player.take());
        } else {
            self.release_player();
        }
        self.start_player_with_presenter(request, window, cx, allow_direct)?;
        if let Some(player) = &mut self.player {
            player.panel_open = panel_open;
            let _ = player.speed(self.controls.speed);
            let _ = player.zoom(self.controls.zoom);
            let _ = player.audio_delay(self.controls.delay);
            let _ = player.subtitle_delay(self.controls.subtitle_delay);
            let style = self.controls.subtitle_style;
            let _ = player.subtitle_style(style.size, style.opacity);
            self.menu_focus.entering.set(panel_open);
        }
        Ok(())
    }

    fn start_player_with_presenter(
        &mut self,
        request: PlayRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
        #[cfg(target_os = "linux")] allow_direct: bool,
    ) -> Result<()> {
        if self
            .controls
            .profile_notice
            .is_some_and(|(text, _)| Some(text) != request.startup_notice())
        {
            self.controls.profile_notice = None;
        }
        self.stop_theme_media(window, cx);
        self.artwork.trickplay.clear(window, cx);
        self.message.clear();
        self.failed_action = None;
        let item = self.playing.as_ref().context("Missing title")?;
        let server = self
            .source_server(item.origin.as_deref())
            .context("This title’s Jellyfin account is unavailable.")?;
        #[cfg(target_os = "linux")]
        {
            drop(self.player.take());
            if let Some(image) = self.video_image.take() {
                cx.drop_image(image, Some(window));
            }
        }
        #[cfg(target_os = "linux")]
        let (render_wake, render_updates) = async_channel::bounded(1);
        match Player::open(
            window,
            &request,
            item,
            &self.prefs,
            &self.custom_mpv,
            #[cfg(target_os = "linux")]
            render_wake,
            #[cfg(target_os = "linux")]
            allow_direct,
        ) {
            Ok(player) => {
                if !player.audio_only {
                    self.fullscreen_before_video
                        .get_or_insert_with(|| window.is_fullscreen());
                }
                self.controls.animate_chrome = scrolling::animations_enabled(cx);
                self.controls.volume_hovered = false;
                self.player = Some(player);
                self.apply_pending_stream_adjustments();
                self.update_caption_height();
            }
            #[cfg(target_os = "linux")]
            Err(error) if allow_direct && error.is::<crate::player::DirectWaylandFailure>() => {
                eprintln!("{error:#}");
                return self.start_player_with_presenter(request, window, cx, false);
            }
            Err(error) => {
                self.playback_error(&request, error, window, cx);
                return Ok(());
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(player) = self.player.as_mut() {
            // Service libmpv even when a paused or hidden window isn't painting frames.
            player.render_wake_task = Some(cx.spawn_in(window, async move |view, cx| {
                while render_updates.recv().await.is_ok() {
                    if view
                        .update(cx, |this, cx| {
                            if this.player.as_mut().is_some_and(Player::render_update) {
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        self.focus.focus(window, cx);
        self.load_next_episode(window, cx);
        let mut playback_display = window.display(cx).map(|d| d.id());
        self.playback_poll = Some(cx.spawn_in(window, async move |view, cx| {
            let mut request = request;
            #[cfg(target_os = "linux")]
            let mut poll_redraw = screens::PollRedraw::default();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let running = view.update_in(cx, |this, window, cx| {
                    let has_next = this.next_title().is_some();
                    let lookup_pending = this.downloads.playing.is_none()
                        && this.controls.queue.is_none()
                        && !this.controls.next_lookup_finished;
                    let Some(player) = this.player.as_mut() else {
                        return false;
                    };
                    let replacing_stream = this.controls.stream_replacement.is_some();
                    let current_display = window.display(cx).map(|d| d.id());
                    if !replacing_stream
                        && !player.audio_only
                        && player.status.ready
                        && !player.status.ended
                        && current_display != playback_display
                        && current_display.is_some()
                    {
                        playback_display = current_display;
                        let mut next = request.clone();
                        crate::player::playback_output(window).apply(&mut next);
                        if next.route != request.route {
                            next.resume = player.status.position;
                            next.resume_checkpoint = player.opening_request.resume_checkpoint;
                            next.start_paused = player.status.paused;
                            let panel = player.panel_open;
                            if !player.mpv() {
                                this.sync_native_subtitle_request(&mut next);
                            }
                            this.release_player();
                            this.controls.native_subtitle_index = None;
                            this.controls.captions = Default::default();
                            if let Err(e) = this.start_player(next, window, cx) {
                                this.message = e.to_string();
                            }
                            if let Some(p) = &mut this.player {
                                p.panel_open = panel;
                                let _ = p.speed(this.controls.speed);
                                let _ = p.zoom(this.controls.zoom);
                            }
                            cx.notify();
                            return false;
                        }
                    }
                    let previous = player.status.clone();
                    match player.poll(window, replacing_stream) {
                        Ok(()) if replacing_stream => {
                            use rustyfin_core::session::StreamReadiness;
                            let pending = this
                                .controls
                                .stream_replacement
                                .as_ref()
                                .expect("replacement is in progress");
                            let state = pending.previous.readiness(
                                Instant::now(),
                                player.status.ready
                                    && (player.audio_only || player.status.video_presented),
                                player.status.ended,
                            );
                            match state {
                                StreamReadiness::Failed => {
                                    this.restore_stream_replacement(window, cx);
                                }
                                StreamReadiness::Presented => {
                                    let captions = if player.mpv() {
                                        None
                                    } else {
                                        request.subtitle_track.clone()
                                    };
                                    this.confirm_stream_replacement();
                                    if let Some(track) = captions {
                                        this.load_native_subtitles(
                                            server.clone(),
                                            request.source.id.clone(),
                                            track,
                                            None,
                                            window,
                                            cx,
                                        );
                                    }
                                    cx.notify();
                                    return true;
                                }
                                StreamReadiness::Opening => {
                                    cx.notify();
                                    return true;
                                }
                            }
                        }
                        #[cfg(target_os = "linux")]
                        Err(error) if error.is::<crate::player::DirectWaylandFailure>() => {
                            eprintln!("{error:#}");
                            let mut fallback = player.opening_request.clone();
                            if player.status.ready && player.status.position.is_finite() {
                                fallback.restore_position(player.resume_state());
                            }
                            let panel = player.panel_open;
                            this.sync_native_subtitle_request(&mut fallback);
                            if let Err(error) =
                                this.reopen_on_presenter(fallback, panel, false, window, cx)
                            {
                                this.message = error.to_string();
                            }
                            cx.notify();
                            return false;
                        }
                        Err(error) if replacing_stream => {
                            let candidate = player.opening_request.clone();
                            drop(this.player.take());
                            this.playback_error(&candidate, error, window, cx);
                        }
                        Err(error) => {
                            request = player.opening_request.clone();
                            if player.status.ready && player.status.position.is_finite() {
                                request.restore_position(player.resume_state());
                            }
                            this.sync_native_subtitle_request(&mut request);
                            this.release_player();
                            this.playback_error(&request, error, window, cx);
                        }
                        Ok(()) if player.status.ended => {
                            let queued =
                                this.controls.queue.is_some() || !this.downloads.queue.is_empty();
                            let sleeping = rustyfin_core::session::sleep_due(
                                this.controls.sleep_at_end,
                                this.controls.sleep,
                                Instant::now(),
                            );
                            if let Some(action) = this.controls.session.on_end(
                                this.prefs.playback.autoplay,
                                queued,
                                sleeping,
                            ) {
                                this.anime_finished(window, cx);
                                match action {
                                    rustyfin_core::session::EndAction::Advance => {
                                        this.advance(window, cx)
                                    }
                                    rustyfin_core::session::EndAction::Stop => this.stop(),
                                }
                            }
                        }
                        Ok(()) => {
                            let step_down = this
                                .controls
                                .remote_step_down(player, this.busy || this.scrub.is_some());
                            // The native demuxer knows its actual stream table once metadata is ready.
                            let start_captions = !player.mpv()
                                && !previous.ready
                                && player.status.ready
                                && this.controls.native_subtitle_index.is_none();
                            let seek_caption = if this.downloads.playing.is_none()
                                && this.controls.subtitle_job.is_none()
                                && let Some(source) = player.caption_source()
                            {
                                let at = player.status.position - this.controls.subtitle_delay;
                                this.controls
                                    .captions
                                    .recover_seek(|i| source.seek_missed_text(i, at))
                                    .and_then(|i| request.source.subtitle_track(i).cloned())
                            } else {
                                None
                            };
                            if let Some(warning) = player.take_playback_warning() {
                                this.controls.warning = warning;
                            }
                            if this.controls.profile_notice.is_none()
                                && let Some(message) = player.route_notice
                                && player.status.ready
                                && (request.server_tone_mapped()
                                    || matches!(request.route, crate::jellyfin::Route::Sdr { .. })
                                    || (previous.ready
                                        && !player.status.paused
                                        && player.status.position > previous.position))
                            {
                                this.controls.profile_notice = Some((message, Instant::now()));
                            }
                            if this.prefs.playback.auto_skip
                                && player.status.ready
                                && !player.status.paused
                            {
                                let offer_choice =
                                    this.playing.as_ref().is_some_and(|i| i.kind == "Episode")
                                        && (has_next || lookup_pending)
                                        && !this.controls.sleep_at_end;
                                if let Some(end) = this.controls.session.auto_skip_target(
                                    &this.controls.segments,
                                    player.status.position,
                                    offer_choice,
                                ) {
                                    match player.seek_to(end) {
                                        Ok(()) => {
                                            this.controls.remote_quality.after_seek(Instant::now())
                                        }
                                        Err(e) => this.controls.warning = e.to_string(),
                                    }
                                }
                            }
                            if this.controls.sleep.is_some_and(|t| Instant::now() >= t) {
                                this.controls.sleep = None;
                                if !player.status.paused
                                    && let Err(e) = player.toggle()
                                {
                                    this.controls.warning = e.to_string();
                                }
                            }
                            if player.pcm_volume.is_some_and(|v| v != this.volume)
                                && let Err(e) = player.set_volume(this.volume)
                            {
                                this.volume = player.pcm_volume.unwrap_or(1.);
                                this.message = format!("Could not change the playback volume. {e}");
                            }
                            if player.audio_only {
                                let now = (player.status.position * 10_000_000.) as u64;
                                let line = this
                                    .controls
                                    .lyrics
                                    .iter()
                                    .rposition(|l| l.start.is_some_and(|start| start <= now));
                                if line != this.controls.lyric_line {
                                    this.controls.lyric_line = line;
                                    if let Some(i) = line {
                                        this.controls.lyric_scroll.scroll_to_item(i);
                                    }
                                }
                            }
                            use crate::player::transport::MediaCommand;
                            let next = has_next;
                            let command = player
                                .transport
                                .as_mut()
                                .and_then(|t| t.poll(player.status.paused, next));
                            match command {
                                Some(MediaCommand::Next) if next => {
                                    this.advance(window, cx);
                                    cx.notify();
                                    return false;
                                }
                                Some(MediaCommand::Stop) => {
                                    this.stop();
                                    cx.notify();
                                    return false;
                                }
                                Some(MediaCommand::Restart) => {
                                    if player.seek(-player.status.position).is_ok() {
                                        player.clear_resume_checkpoint();
                                        this.controls.remote_quality.after_seek(Instant::now());
                                    }
                                }
                                Some(MediaCommand::Play) if player.status.paused => {
                                    let _ = player.toggle();
                                }
                                Some(MediaCommand::Pause) if !player.status.paused => {
                                    let _ = player.toggle();
                                }
                                _ => {}
                            }
                            let ticks = rustyfin_core::timeline::ticks_from_seconds(
                                player.checkpoint_position(),
                            );
                            if player.status.ready && !player.status.paused {
                                this.checkpoint_download(ticks, false, false);
                            }
                            if start_captions && let Some(track) = request.subtitle_track.clone() {
                                this.load_native_subtitles(
                                    server.clone(),
                                    request.source.id.clone(),
                                    track,
                                    None,
                                    window,
                                    cx,
                                );
                            } else if let Some(track) = seek_caption {
                                this.load_caption_file(
                                    server.clone(),
                                    request.source.id.clone(),
                                    track,
                                    None,
                                    window,
                                    cx,
                                );
                            }
                            #[cfg(target_os = "windows")]
                            cx.notify();
                            #[cfg(target_os = "linux")]
                            if this
                                .player
                                .as_ref()
                                .is_some_and(|p| poll_redraw.update(this, p, window))
                            {
                                cx.notify();
                            }
                            if let Some(limit) = step_down {
                                this.adapt_remote_quality(limit, window, cx);
                            }
                            return true;
                        }
                    }
                    cx.notify();
                    false
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        }));
        Ok(())
    }

    fn playback_error(
        &mut self,
        request: &PlayRequest,
        error: anyhow::Error,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(windows)]
        if (error.is::<crate::player::NativeDolbyUnavailable>()
            || error.is::<crate::player::Hdr10Output>())
            && request.route.native_profile().is_some()
        {
            let mut retry = request.clone();
            if error.is::<crate::player::Hdr10Output>() {
                crate::player::PlaybackOutput::Hdr10.apply(&mut retry);
            } else {
                retry.route = if retry.route == crate::jellyfin::Route::Mel81 {
                    crate::jellyfin::Route::MpvProfile7 { fel: false }
                } else {
                    crate::jellyfin::Route::MpvDolby
                };
                crate::player::playback_output(window).apply(&mut retry);
            }
            self.controls.captions = Default::default();
            self.controls.native_subtitle_index = None;
            if let Err(error) = self.start_player(retry, window, cx) {
                self.message = error.to_string();
            }
            return;
        }
        let needs_transcode = error.is::<rustyfin_mpv::VideoDecoderUnavailable>()
            || error.is::<rustyfin_mpv::HardwareVideoDecoderUnavailable>();
        #[cfg(target_os = "linux")]
        let needs_transcode = needs_transcode || error.is::<crate::player::NeedsSdrStream>();
        if needs_transcode
            && request.route.profile7_fallback().is_none()
            && request.can_request_server_sdr()
        {
            let mut retry = request.clone();
            let codec = self.prefs.video.transcoding.codec;
            self.work(
                window,
                cx,
                move || {
                    let result = retry.use_server_sdr(codec);
                    Ok((retry, result))
                },
                move |this, (retry, result), window, cx| match result {
                    Ok(()) => {
                        this.controls.captions = Default::default();
                        this.controls.native_subtitle_index = None;
                        this.start_player(retry, window, cx)?;
                        if let Some(p) = &this.player {
                            let _ = p.speed(this.controls.speed);
                            let _ = p.zoom(this.controls.zoom);
                            let _ = p.audio_delay(this.controls.delay);
                            let _ = p.subtitle_delay(this.controls.subtitle_delay);
                            let style = this.controls.subtitle_style;
                            let _ = p.subtitle_style(style.size, style.opacity);
                        }
                        Ok(())
                    }
                    Err(server_error) => {
                        this.playback_error(
                            &retry,
                            server_error
                                .context(format!("{error} Could not start a Jellyfin transcode")),
                            window,
                            cx,
                        );
                        Ok(())
                    }
                },
            );
            return;
        }
        if let Some(route) = request.route.profile7_fallback() {
            let mut retry = request.clone();
            retry.route = route;
            if let Some(output) = crate::player::sdr_output(window) {
                retry.tone_map_to_sdr(output.hdr_available);
            }
            self.controls.warning.clear();
            if let Err(e) = self.start_player(retry, window, cx) {
                self.message = format!("{e:#}");
            } else if let Some(p) = &self.player {
                let _ = p.speed(self.controls.speed);
                let _ = p.zoom(self.controls.zoom);
                let _ = p.audio_delay(self.controls.delay);
                let _ = p.subtitle_delay(self.controls.subtitle_delay);
                let style = self.controls.subtitle_style;
                let _ = p.subtitle_style(style.size, style.opacity);
            }
        } else if request.route.native_profile().is_some()
            && let Some(output) = error.downcast_ref::<crate::player::SdrOutput>()
        {
            let mut retry = request.clone();
            retry.tone_map_to_sdr(output.hdr_available);
            self.controls.captions = Default::default();
            self.controls.native_subtitle_index = None;
            self.controls.subtitle_notice.clear();
            self.controls.warning.clear();
            if let Err(e) = self.start_player(retry, window, cx) {
                self.message = format!("{e:#}");
            }
        } else if request.route == Route::Mel81
            && error
                .downcast_ref::<crate::player::LayerError>()
                .is_some_and(|e| e.is_fel())
        {
            let mut retry = request.clone();
            retry.route = Route::MpvProfile7 { fel: true };
            if let Some(output) = crate::player::sdr_output(window) {
                retry.tone_map_to_sdr(output.hdr_available);
            }
            self.controls.captions = Default::default();
            self.controls.warning.clear();
            if let Err(e) = self.start_player(retry, window, cx) {
                self.message = format!("{e:#}");
            }
        } else if request.route.native_profile().is_some()
            && let Some(reason) = error.downcast_ref::<OutputLost>()
        {
            let mut retry = request.clone();
            retry.allow_passthrough =
                self.prefs.playback.passthrough && matches!(reason, OutputLost::DeviceChanged);
            if let Err(e) = self.start_player(retry, window, cx) {
                self.message = format!("{e:#}");
            }
        } else {
            if self.restore_stream_replacement(window, cx) {
                cx.notify();
                return;
            }
            let retry = self.playing.as_ref().map(|item| playback::Retry {
                item: item.clone(),
                choice: MediaChoice {
                    source: (item.kind != "TvChannel").then(|| request.source.id.clone()),
                    audio: request.audio_index,
                    subtitle: Some(request.subtitle_index.unwrap_or(-1)),
                },
                resume: rustyfin_core::session::ResumeState::capture(
                    request.seekable,
                    request.resume,
                    request.start_paused,
                ),
                resume_checkpoint: request.resume_checkpoint,
                offline: self.downloads.playing.clone(),
                bitrate_limit: request.manual_bitrate_limit,
            });
            let message = format!("{} · {error:#}", request.format);
            if let Some(retry) = retry {
                self.failed_notice(
                    message,
                    request.route.native_profile().is_some(),
                    Box::new(move |s, w, cx| s.retry_playback(retry, w, cx)),
                );
            } else {
                self.message = message;
            }
        }
        cx.notify();
    }

    fn stop(&mut self) {
        self.release_player();
        self.downloads.queue.clear();
        self.downloads.playing = None;
        self.controls = Default::default();
    }

    fn release_player(&mut self) {
        let switching = self.discard_stream_replacement();
        self.generation = self.generation.wrapping_add(1);
        self.controls.subtitle_job = None;
        self.controls.episodes = Default::default();
        self.end_preview();
        let Some(player) = self.player.take() else {
            return;
        };
        let Some(id) = self.playing.as_ref().map(|i| i.id.clone()) else {
            return;
        };
        if switching || !player.status.ready {
            return;
        }
        let ticks = if player.status.ended {
            0
        } else {
            rustyfin_core::timeline::ticks_from_seconds(player.checkpoint_position())
        };
        self.checkpoint_download(ticks, player.status.ended, true);
        if player.status.ended
            && let Some(item) = self.playing.clone()
        {
            self.refresh_download_rules_for(&item);
        }
        self.home_dirty = true;
        let active = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        let origin = self
            .playing
            .as_ref()
            .and_then(|i| i.origin.clone())
            .or_else(|| active.clone());
        if let Some(episode) = self.playing.as_ref().filter(|i| i.kind == "Episode") {
            if matches!(&self.state.screen, Screen::Detail(show, _) if episode.series_id.as_ref() == Some(&show.id)
                && show.origin.as_ref().or(self.state.profile.as_ref()).or(active.as_ref()) == origin.as_ref())
            {
                self.series_target_job = None;
            }
            for state in self
                .history
                .iter_mut()
                .chain(std::iter::once(&mut self.state))
            {
                let profile = state.profile.as_ref().or(active.as_ref());
                if state.search.best.as_ref().is_some_and(|s| {
                    episode.series_id.as_ref() == Some(&s.id)
                        && s.origin.as_ref().or(profile) == origin.as_ref()
                }) {
                    if player.status.ended {
                        state.search.target = None;
                        state.search.needs_target = true;
                    } else {
                        let mut target = episode.clone();
                        target.origin = state.search.best.as_ref().and_then(|i| i.origin.clone());
                        state.search.target = Some(target);
                    }
                }
                if matches!(&state.screen, Screen::Detail(show, _) if episode.series_id.as_ref() == Some(&show.id) && show.origin.as_ref().or(profile) == origin.as_ref())
                {
                    state.reload_series_target =
                        player.status.ended && self.controls.next_episode.is_none();
                    state.series_target_error = false;
                    state.series_target = if player.status.ended {
                        self.controls.next_episode.clone()
                    } else {
                        Some(episode.clone())
                    };
                }
            }
        }
        self.update_items(&id, origin.as_deref(), |item| {
            let data = item.user_data.get_or_insert_with(Default::default);
            data.playback_position_ticks = Some(ticks);
            if player.status.ended {
                data.played = Some(true);
            }
        });
    }

    fn toggle_flag(&mut self, favorite: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Screen::Detail(item, _) = &self.state.screen else {
            return;
        };
        let change = TitleFeedback::toggle_flag(item, favorite);
        self.update_title_feedback(*item.clone(), change, window, cx);
    }

    fn toggle_thumb(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Screen::Detail(item, _) = &self.state.screen else {
            return;
        };
        if let Some(change) = TitleFeedback::toggle_thumb(item, up) {
            self.update_title_feedback(*item.clone(), change, window, cx);
        }
    }

    fn update_title_feedback(
        &mut self,
        mut item: Item,
        change: TitleFeedback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.flag_job.is_some() {
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let id = item.id.clone();
        let origin = server.identity().map(|a| a.key());
        item.origin.clone_from(&origin);
        let from_home = matches!(self.state.screen, Screen::Discover);
        let profile = self.state.profile.clone();
        if self
            .failed_action
            .take()
            .is_some_and(|failed| failed.applies_to(&self.message))
        {
            self.message.clear();
        }
        let target_id = id.clone();
        let account = origin.clone();
        let worker = cx.background_executor().spawn(async move {
            let account = account.as_deref().context("Jellyfin is signed out.")?;
            server.apply_title_feedback(
                ItemRef {
                    account,
                    id: &target_id,
                },
                change,
            )
        });
        self.flag_job = Some(cx.spawn_in(window, async move |view, cx| {
            let result = worker.await;
            let _ = view.update_in(cx, |s, w, cx| {
                s.flag_job = None;
                match result {
                    Ok(data) => {
                        let active = s.server.as_ref().and_then(Server::identity).map(|a| a.key());
                        s.update_items(&id, origin.as_deref(), |entry| {
                            change.merge(entry, &data);
                        });
                        if matches!(change, TitleFeedback::Watched(_)) && let Some(series_id) = &item.series_id {
                            for view in s.history.iter_mut().chain(std::iter::once(&mut s.state)) {
                                if view.search.best.as_ref().is_some_and(|i| &i.id == series_id && i.origin == origin) {
                                    view.search.target = None;
                                    view.search.needs_target = true;
                                    s.search_target_job = None;
                                }
                                if matches!(&view.screen, Screen::Detail(series, _) if &series.id == series_id && series.origin.as_ref().or(view.profile.as_ref()).or(active.as_ref()) == origin.as_ref()) {
                                    view.series_target = None;
                                    view.reload_series_target = true;
                                }
                            }
                        }
                        if matches!(change, TitleFeedback::Thumb(_)) {
                            s.refresh_rated_title(&item, w, cx);
                        } else {
                            s.home_dirty = true;
                        }
                    }
                    Err(e) => {
                        let same_view = if from_home {
                            matches!(s.state.screen, Screen::Discover)
                        } else {
                            matches!(&s.state.screen, Screen::Detail(i, _) if i.id == id && i.origin.as_ref().or(s.state.profile.as_ref()) == origin.as_ref())
                        };
                        if same_view && s.state.profile == profile {
                            let message = if matches!(change, TitleFeedback::Thumb(_)) {
                                format!("Could not save your rating. {e:#}")
                            } else {
                                format!("Could not update this title. {e:#}")
                            };
                            s.failed_notice(
                                message,
                                false,
                                Box::new(move |s, w, cx| s.update_title_feedback(item, change, w, cx)),
                            );
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    fn update_items(&mut self, id: &str, origin: Option<&str>, update: impl Fn(&mut Item)) {
        let active = self
            .server
            .as_ref()
            .and_then(Server::identity)
            .map(|a| a.key());
        let apply = |item: &mut Item, profile: Option<&str>| {
            let matches = |i: &Item| i.id == id && i.origin.as_deref().or(profile) == origin;
            if matches(item) {
                update(item);
            }
            for copy in &mut item.copies {
                if matches(copy) {
                    update(copy);
                }
            }
        };
        for state in self
            .history
            .iter_mut()
            .chain(std::iter::once(&mut self.state))
        {
            let profile = state.profile.as_deref().or(active.as_deref());
            let update = |item: &mut Item| apply(item, profile);
            if let Screen::Detail(item, _) = &mut state.screen {
                update(item);
            }
            if let Some(target) = &mut state.series_target {
                update(target);
            }
            for item in state
                .search
                .best
                .iter_mut()
                .chain(&mut state.search.target)
                .chain(
                    state
                        .search
                        .groups
                        .iter_mut()
                        .flat_map(|g| &mut g.page.items),
                )
            {
                update(item);
            }
            if let Some(page) = &mut state.page {
                page.items.iter_mut().for_each(&update);
            }
            if let Screen::Library(_, q) = &state.screen {
                state.wall.update_items(q, &update);
            }
        }
        let update = |item: &mut Item| apply(item, active.as_deref());
        self.home.update_items(&update);
        self.featured.iter_mut().for_each(&update);
        for shelf in &mut self.shelves {
            shelf.items.iter_mut().for_each(&update);
        }
    }

    fn volume(&mut self, value: Option<f64>, cx: &mut Context<Self>) {
        if self.player.as_ref().and_then(|p| p.pcm_volume).is_none() {
            return;
        }
        self.volume = match value {
            Some(n) => n.clamp(0., 1.),
            None if self.volume == 0. => self.unmuted_volume,
            None => {
                self.unmuted_volume = self.volume;
                0.
            }
        };
        cx.notify();
    }

    fn control(&mut self, seek: Option<f64>, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.player {
            let result = match seek {
                Some(n) => p.seek(n),
                None => p.toggle(),
            };
            if seek.is_some() && result.is_ok() {
                p.clear_resume_checkpoint();
                self.controls.remote_quality.after_seek(Instant::now());
            }
            self.control_result(result, seek.is_some(), cx);
        }
    }

    fn seek_to(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.player {
            let result = p.seek_to(seconds);
            if result.is_ok() {
                p.clear_resume_checkpoint();
                self.controls.remote_quality.after_seek(Instant::now());
            }
            self.control_result(result, true, cx);
        }
    }

    fn control_result(&mut self, result: Result<()>, seeking: bool, cx: &mut Context<Self>) {
        if let Err(e) = result {
            if seeking {
                self.controls.warning = format!("{e:#}");
                self.controls.profile_notice = Some(("Seek failed", Instant::now()));
            } else {
                self.stop();
                self.message = format!("{e:#}");
            }
        }
        cx.notify();
    }

    fn change_shelf(&mut self, next: usize, w: &Window, cx: &mut Context<Self>) {
        self.state.shelf = Some(next);
        self.state.selection = 0;
        self.state.reveal_row(next + 1, w);
        self.shelf_scroll[next].set_offset(Point::default());
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.state.wheel_motion = None;
        self.state.shelf_motion = None;
        if self.capture_shortcut(&event.keystroke, cx) {
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.adding_connection.is_some() {
            if key == "escape" {
                self.end_add_connection(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.settings_overlay.is_some() {
            self.settings_overlay_key(key, window, cx);
            return;
        }
        if self.state.organizer.is_some() {
            if key == "escape" {
                self.state.organizer = None;
                self.focus.focus(window, cx);
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if self
            .genre_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
            || self.view_name.read(cx).focus_handle(cx).is_focused(window)
        {
            return;
        }
        if let Some(player) = self.player.as_mut().filter(|_| !self.controls.mini) {
            player.use_keyboard_controls();
            cx.notify();
        }
        if self.player.as_ref().is_some_and(|p| p.panel_open) {
            match key {
                "space"
                    if self.menu_focus.scope.is_focused(window)
                        || self.focus.is_focused(window) =>
                {
                    self.control(None, cx)
                }
                "up" | "down" | "pageup" | "pagedown" | "home" | "end"
                    if self.controls.menu == PlayerMenu::Info =>
                {
                    self.scroll_file_info(key, cx)
                }
                "up" | "left" | "down" | "right" | "tab" => {
                    let forward = matches!(key, "down" | "right")
                        || (key == "tab" && !event.keystroke.modifiers.shift);
                    self.move_menu_focus(forward, window, cx);
                }
                "escape" | "backspace" => self.back_player_menu(window, cx),
                "enter" | "space" => return, // The focused GPUI button handles key-up.
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if !self.controls.remote_scrub
            && self.menu_focus.timeline.is_focused(window)
            && matches!(key, "left" | "right")
        {
            self.start_preview(window, cx);
        }
        if self.controls.remote_scrub {
            match key {
                "left" | "right" => {
                    if let Some(duration) = self.player.as_ref().and_then(Player::seek_duration)
                        && let Some(f) = &mut self.scrub
                    {
                        let direction = if key == "left" { -1. } else { 1. };
                        *f = (*f + direction * (10. / duration) as f32).clamp(0., 1.);
                    }
                }
                "enter" | "space" => {
                    if let Some(f) = self.scrub
                        && let Some(duration) = self.player.as_ref().and_then(Player::seek_duration)
                    {
                        self.seek_to(f64::from(f) * duration, cx);
                    }
                    self.end_preview();
                }
                "escape" | "backspace" => self.end_preview(),
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.menu_focus.volume.is_focused(window)
            && self
                .player
                .as_ref()
                .is_some_and(|p| p.pcm_volume.is_some() && !self.controls.mini)
            && matches!(key, "up" | "right" | "down" | "left")
        {
            let step = if matches!(key, "up" | "right") {
                0.05
            } else {
                -0.05
            };
            self.volume(Some(self.volume + step), cx);
            cx.stop_propagation();
            return;
        }
        if self.credits_prompt().is_some() {
            match key {
                "right" | "down" => self.menu_focus.credits.focus(window, cx),
                "left" | "up" => self.menu_focus.next.focus(window, cx),
                "escape" | "backspace" => self.watch_credits(window, cx),
                "enter" if self.focus.is_focused(window) => self.play_from_credits(window, cx),
                _ => return self.regular_key(event, window, cx),
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        self.regular_key(event, window, cx);
    }

    fn regular_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if self
            .popup_menu
            .as_ref()
            .is_some_and(|(_, menu)| menu.read(cx).focus_handle(cx).contains_focused(window, cx))
        {
            return;
        }
        if key == "tab" {
            if self.player.is_some() && !self.controls.mini {
                self.step_player_focus(!event.keystroke.modifiers.shift, window, cx);
            } else if event.keystroke.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.navigation_focus.contains_focused(window, cx) {
            match key {
                "/" => self.navigate(Screen::Search(String::new()), window, cx),
                "left" => window.focus_prev(cx),
                "right" => window.focus_next(cx),
                "down" => {
                    self.focus.focus(window, cx);
                    if matches!(self.state.screen, Screen::Search(_)) {
                        self.search.read(cx).focus_handle(cx).focus(window, cx);
                    } else {
                        self.settings_key("down", window, cx);
                    }
                }
                "escape" => self.focus.focus(window, cx),
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // Focused GPUI buttons dispatch their own keyboard click on key-up.
        if matches!(key, "enter" | "space") && !self.focus.is_focused(window) {
            return;
        }
        if self.player.is_some() && !self.controls.mini {
            let shortcut = event.keystroke.unparse(crate::DESKTOP_OS);
            let action = customization::SHORTCUTS
                .iter()
                .find(|(id, _, key)| self.prefs.binding(id, key) == shortcut)
                .map(|(id, _, _)| *id)
                .unwrap_or(match key {
                    "enter" => "pause",
                    "f11" => "fullscreen",
                    "backspace" | "escape" => "exit",
                    _ => "",
                });
            match action {
                "exit" if self.player.as_ref().is_some_and(|p| p.panel_open) => {
                    self.back_player_menu(window, cx);
                }
                "exit" if key == "escape" && window.is_fullscreen() => {
                    crate::window_placement::fullscreen(window, cx, None)
                }
                "exit" => self.stop(),
                "pause" => self.control(None, cx),
                "mute" => self.volume(None, cx),
                "louder" => self.volume(Some(self.volume + 0.05), cx),
                "quieter" => self.volume(Some(self.volume - 0.05), cx),
                "back" => self.control(Some(-10.), cx),
                "forward" => self.control(Some(10.), cx),
                "fullscreen" => crate::window_placement::fullscreen(
                    window,
                    cx,
                    self.prefs.video.fullscreen_display.as_deref(),
                ),
                "preview" => self.start_preview(window, cx),
                "options" => self.toggle_player_menu(PlayerMenu::Settings, window, cx),
                "episodes" if self.has_episode_drawer() => {
                    self.toggle_player_menu(PlayerMenu::Episodes, window, cx);
                }
                "zoom-in" | "zoom-out" => {
                    if let Some(p) = &self.player
                        && p.mpv()
                        && !p.audio_only
                    {
                        let value = (self.controls.zoom
                            + if action == "zoom-in" { 0.25 } else { -0.25 })
                        .clamp(0.5, 2.);
                        match p.zoom(value) {
                            Ok(()) => self.controls.zoom = value,
                            Err(e) => self.controls.warning = e.to_string(),
                        }
                    }
                }
                _ => return,
            }
        } else if (self.code.is_some() || self.password_sign_in.is_some()) && key == "escape" {
            self.cancel_pairing(window, cx);
            self.message.clear();
        } else if self.server.is_some() {
            let typing = [
                &self.search,
                &self.explore.address,
                &self.explore.key,
                &self.explore.search,
                &self.services.mdb_input,
                &self.services.discord_input,
                &self.anime.search,
                &self.anime.pin,
                &self.anime.app_id,
            ]
            .into_iter()
            .any(|i| i.read(cx).focus_handle(cx).is_focused(window))
                || self
                    .custom_mpv_editor
                    .as_ref()
                    .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window));
            let editing = self.state.editor.as_ref().is_some_and(|e| {
                e.title.read(cx).focus_handle(cx).is_focused(window)
                    || e.overview.read(cx).focus_handle(cx).is_focused(window)
            }) || self
                .state
                .subtitle_search
                .as_ref()
                .is_some_and(|s| s.language.read(cx).focus_handle(cx).is_focused(window));
            if matches!(self.state.screen, Screen::Search(_)) && self.search_key(key, window, cx) {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if (typing || editing) && key != "escape" {
                return;
            }
            let count = self.state.page.as_ref().map_or(0, |p| p.items.len());
            let selected = self.state.selection;
            if (key == "menu" || key == "apps" || (key == "f10" && event.keystroke.modifiers.shift))
                && self.focused_home_actions(window, cx)
            {
                cx.stop_propagation();
                return;
            }
            if self.preview_action_key(key, window, cx) || self.detail_action_key(key, window, cx) {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if (matches!(self.state.screen, Screen::Detail(..))
                || self.state.screen.catalog_preview())
                && matches!(key, "enter" | "space")
                && !self.focus.is_focused(window)
            {
                // Let the tab-focused control perform its own activation.
                return;
            }
            if self.settings_key(key, window, cx) {
                cx.stop_propagation();
                return;
            }
            if matches!(key, "up" | "down" | "left" | "right") {
                self.focus.focus(window, cx);
            }
            self.keyboard = true;
            if self.series_key(key, window, cx) {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if self.state.screen.poster_library() && self.catalog_key(key, window, cx) {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            match key {
                "escape" | "backspace" => self.back(window, cx),
                "f11" => crate::window_placement::fullscreen(window, cx, None),
                "/" => self.navigate(Screen::Search(String::new()), window, cx),
                _ if matches!(self.state.screen, Screen::Discover) => {
                    match (key, self.state.shelf) {
                        ("up", None) => {
                            self.navigation_focus.focus(window, cx);
                            window.focus_next(cx);
                        }
                        ("down" | "pagedown", None) if !self.shelves.is_empty() => {
                            self.change_shelf(0, window, cx)
                        }
                        ("down" | "pagedown", Some(r)) if r + 1 < self.shelves.len() => {
                            self.change_shelf(r + 1, window, cx)
                        }
                        ("up" | "pageup", Some(0)) => {
                            self.state.shelf = None;
                            self.state.scroll.scroll_to_item(0);
                        }
                        ("up" | "pageup", Some(r)) => self.change_shelf(r - 1, window, cx),
                        ("right" | "left", Some(r)) => {
                            let max = self.shelves[r].items.len() - 1;
                            self.state.selection = if key == "left" {
                                selected.saturating_sub(1)
                            } else {
                                (selected + 1).min(max)
                            };
                            let shelf = &self.shelf_scroll[r];
                            let layout = home::ShelfLayout::new(
                                self.shelves[r].kind,
                                f32::from(window.viewport_size().width)
                                    - 2. * crate::ui::theme::CONTENT_GUTTER,
                            );
                            shelf.set_offset(point(
                                layout.reveal(self.state.selection, shelf.offset().x),
                                px(0.),
                            ));
                        }
                        ("right" | "left", None) if !self.featured.is_empty() => {
                            let n = self.featured.len();
                            self.set_hero(
                                (self.hero + if key == "right" { 1 } else { n - 1 }) % n,
                                cx,
                            );
                        }
                        ("enter", row) => {
                            if let Some(shelf) = row.and_then(|r| self.shelves.get(r))
                                && let Some(item) = shelf.items.get(selected).cloned()
                            {
                                self.activate_home_item(shelf.kind, item, window, cx);
                            } else if let Some(item) = self.featured.get(self.hero).cloned() {
                                if item.playable() {
                                    self.play_item(item, window, cx);
                                } else {
                                    self.open_item(item, window, cx);
                                }
                            }
                        }
                        _ => return,
                    }
                }
                "pagedown" => self.turn_page(true, window, cx),
                "pageup" => self.turn_page(false, window, cx),
                "enter" => {
                    if let Screen::Detail(item, _) = &self.state.screen
                        && item.playable()
                    {
                        self.play_item(*item.clone(), window, cx);
                    } else if let Some(item) = self
                        .state
                        .page
                        .as_ref()
                        .and_then(|p| p.items.get(selected))
                        .cloned()
                    {
                        if matches!(&self.state.screen, Screen::Detail(show, _) if show.kind == "Series")
                            && item.playable()
                        {
                            self.play_item(item, window, cx);
                        } else {
                            self.open_item(item, window, cx);
                        }
                    }
                }
                "up" | "down" | "left" | "right" if count > 0 => {
                    if matches!(&self.state.screen, Screen::Detail(item, _) if item.kind == "BoxSet")
                    {
                        self.move_collection_selection(key, window);
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    let columns = if matches!(self.state.screen, Screen::Detail(..)) {
                        1
                    } else {
                        screens::CatalogGrid::for_window(window).columns
                    };
                    self.state.selection = match key {
                        "left" => selected.saturating_sub(1),
                        "right" => (selected + 1).min(count - 1),
                        "up" => selected.saturating_sub(columns),
                        _ => (selected + columns).min(count - 1),
                    };
                    let shift = usize::from(matches!(self.state.screen, Screen::Detail(..)));
                    self.state
                        .reveal_row(self.state.selection / columns + shift, window);
                }
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }
}
