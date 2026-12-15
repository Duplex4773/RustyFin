use super::{BridgeError, Client, Profile, Title, TitleKey, action, failure};
use anyhow::{Context, Result};
use super::presentation::{BackgroundStyle, LightLevel};
use rustyfin_core::{
    jellyfin::{
        CredentialStore, Item, Server, ShelfKind,
        federation::{HomeFeed, SearchGroup},
        feedback::TitleFeedback,
        identity::ItemRef,
        home_state::{Home, home_feed_enabled},
        search::remember_search,
    },
    preferences::{self, HomePreferences, PosterSize, Preferences},
    services::{anilist::AniList, mdblist::Ratings, seerr},
    session::ResumeRewind,
    timeline::seconds_from_ticks,
};
use std::{
    num::NonZeroU32,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy, PartialEq, uniffi::Enum)]
pub enum LibraryFilter {
    All,
    Favourites,
    Unwatched,
}

#[derive(Clone, Copy, PartialEq, uniffi::Enum)]
pub enum LibrarySort {
    Title,
    RecentlyAdded,
    ReleaseYear,
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum SearchCategory {
    Movies,
    Shows,
    Episodes,
    People,
    Videos,
}

impl From<SearchCategory> for SearchGroup {
    fn from(category: SearchCategory) -> Self {
        match category {
            SearchCategory::Movies => Self::Movies,
            SearchCategory::Shows => Self::Shows,
            SearchCategory::Episodes => Self::Episodes,
            SearchCategory::People => Self::People,
            SearchCategory::Videos => Self::Videos,
        }
    }
}

#[derive(uniffi::Record)]
pub struct SearchPage {
    pub titles: Vec<Title>,
    pub total: u32,
    pub next_offset: u32,
}

#[derive(uniffi::Record)]
pub struct HomeCard {
    pub title: Title,
    pub series_name: Option<String>,
    pub overview: Option<String>,
    pub reason: Option<String>,
    pub progress: f32,
    pub resume_seconds: f64,
    pub remaining_seconds: Option<f64>,
}

#[derive(uniffi::Record)]
pub struct HomeRow {
    pub id: u32,
    pub name: String,
    pub landscape: bool,
    pub cards: Vec<HomeCard>,
}

#[derive(uniffi::Record)]
pub struct DiscoverSnapshot {
    pub revision: u64,
    pub featured: Vec<HomeCard>,
    pub rows: Vec<HomeRow>,
    pub loading: bool,
    pub partial: bool,
}

struct FeedRequest {
    server: Server,
    origin: String,
    feed: HomeFeed,
    token: u64,
}

#[derive(Default)]
struct DiscoverState {
    home: Home,
    revision: u64,
}

#[derive(uniffi::Object)]
pub struct DiscoverLoad {
    state: Mutex<DiscoverState>,
    prefs: HomePreferences,
    requests: Vec<FeedRequest>,
}

#[uniffi::export]
impl DiscoverLoad {
    pub fn count(&self) -> u32 {
        self.requests.len() as u32
    }

    pub fn load_feed(&self, index: u32) {
        let Some(request) = self.requests.get(index as usize) else {
            return;
        };
        let cancel = self
            .state
            .lock()
            .unwrap()
            .home
            .cancellation(&request.origin, request.feed);
        let Some(cancel) = cancel else { return };
        let result = request.server.home_items(
            request.feed,
            &cancel,
            self.prefs.layout.live_sport_only,
            &self.prefs,
        );
        let mut state = self.state.lock().unwrap();
        if state
            .home
            .finish_payload(&request.origin, request.feed, request.token, result)
        {
            state.revision += 1;
        }
    }

    pub fn cancel(&self) {
        self.state.lock().unwrap().home.clear();
    }
}

fn supported_shelf(kind: ShelfKind) -> bool {
    kind != ShelfKind::LiveNow
}

fn scope_servers(client: &Client, origin: &str) -> Result<Vec<Server>, BridgeError> {
    let selected = client.owner(Some(origin))?;
    let state = client.state.lock().unwrap();
    Ok(std::iter::once(selected)
        .chain(
            state
                .server
                .iter()
                .chain(&state.connected)
                .filter(|server| {
                    server
                        .identity()
                        .is_some_and(|profile| profile.key() != origin)
                })
                .cloned(),
        )
        .collect())
}

impl Client {
    fn home_cards(&self, items: Vec<Item>) -> Vec<HomeCard> {
        let titles = self.titles(items.clone());
        titles
            .into_iter()
            .zip(items)
            .map(|(title, item)| {
                let run_time = item
                    .run_time_ticks
                    .filter(|ticks| *ticks > 0)
                    .map(seconds_from_ticks);
                let resume_seconds = seconds_from_ticks(item.position());
                HomeCard {
                    title,
                    series_name: item.series_name,
                    overview: item.overview,
                    reason: item
                        .featured_reason
                        .map(|reason| reason.caption())
                        .or_else(|| item.recommendation_reason.map(|reason| reason.caption())),
                    progress: run_time.map_or(0.0, |duration| {
                        (resume_seconds / duration).clamp(0.0, 1.0) as f32
                    }),
                    remaining_seconds: run_time
                        .map(|duration| (duration - resume_seconds).max(0.0)),
                    resume_seconds,
                }
            })
            .collect()
    }
}

#[uniffi::export]
impl Client {
    pub fn start_discover(&self, origin: String) -> Result<Arc<DiscoverLoad>, BridgeError> {
        let servers = scope_servers(self, &origin)?;
        let prefs = action(
            servers[0]
                .profile_path()
                .and_then(|profile| load_preferences(&profile)),
            "Could not load Discover settings.",
        )?
        .home;
        let mut state = DiscoverState::default();
        state.home.sync(&servers);
        let mut requests = Vec::new();
        // Start the visible library feeds before optional recommendation work.
        for feed in HomeFeed::ALL {
            if matches!(feed, HomeFeed::Discovery(kind) if !supported_shelf(kind))
                || !home_feed_enabled(&prefs, feed)
            {
                continue;
            }
            for server in &servers {
                let Some(profile) = server.identity() else {
                    continue;
                };
                let origin = profile.key();
                if let Some(token) = state.home.begin(&origin, feed) {
                    requests.push(FeedRequest {
                        server: server.clone(),
                        origin,
                        feed,
                        token,
                    });
                }
            }
        }
        Ok(Arc::new(DiscoverLoad {
            state: Mutex::new(state),
            prefs,
            requests,
        }))
    }

    pub fn discover_snapshot(&self, load: Arc<DiscoverLoad>) -> DiscoverSnapshot {
        let (revision, featured, rows, loading, partial) = {
            let mut state = load.state.lock().unwrap();
            let now = chrono::Utc::now();
            let mut rows = state.home.shelves(&load.prefs, now);
            rows.retain(|row| supported_shelf(row.kind) && load.prefs.shelf_visible(row.kind));
            let featured = state
                .home
                .featured_lineup(&rows, &load.prefs, now.date_naive(), None);
            let partial = state.home.failures().next().is_some();
            (
                state.revision,
                featured,
                rows,
                state.home.loading(),
                partial,
            )
        };
        DiscoverSnapshot {
            revision,
            featured: self.home_cards(featured),
            rows: rows
                .into_iter()
                .map(|row| HomeRow {
                    id: ShelfKind::ALL
                        .iter()
                        .position(|kind| *kind == row.kind)
                        .unwrap_or(0) as u32,
                    name: row.heading(),
                    landscape: row.kind == ShelfKind::Continue,
                    cards: self.home_cards(row.items),
                })
                .collect(),
            loading,
            partial,
        }
    }

    pub fn search_titles(
        &self,
        origin: String,
        category: SearchCategory,
        query: String,
        offset: u32,
    ) -> Result<SearchPage, BridgeError> {
        let owner = self.owner(Some(&origin))?;
        let category = SearchGroup::from(category);
        let (start, page) = action(
            category.search_page(&owner, query.trim(), offset as usize),
            "This library did not answer the search.",
        )?;
        let next = if page.items.is_empty() || start < offset as usize {
            page.total_record_count
        } else {
            start.saturating_add(page.items.len())
        };
        Ok(SearchPage {
            titles: self.titles(page.items),
            total: page.total_record_count as u32,
            next_offset: next as u32,
        })
    }

    pub fn search_history(&self, origin: String) -> Result<Vec<String>, BridgeError> {
        let owner = self.owner(Some(&origin))?;
        action(
            owner
                .profile_path()
                .and_then(|path| preferences::load(&path.join("search-history.json"))),
            "Could not open recent searches.",
        )
    }

    pub fn save_search(&self, origin: String, query: String) -> Result<Vec<String>, BridgeError> {
        let owner = self.owner(Some(&origin))?;
        action(
            (|| {
                let path = owner.profile_path()?.join("search-history.json");
                let mut history = preferences::load(&path)?;
                if remember_search(&mut history, &query) {
                    preferences::save(&path, &history)?;
                }
                Ok(history)
            })(),
            "Could not save recent searches.",
        )
    }

    pub fn similar_titles(&self, key: TitleKey) -> Result<Vec<Title>, BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        let items = action(owner.similar_titles(&key.id), "Could not load similar titles.")?;
        Ok(self.titles(items))
    }

    pub fn set_personal_rating(&self, key: TitleKey, likes: Option<bool>) -> Result<(), BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        let target = ItemRef { account: &key.origin, id: &key.id };
        action(
            owner.apply_title_feedback(target, TitleFeedback::Thumb(likes)),
            "Could not save your rating.",
        ).map(|_| ())
    }

    pub fn set_watched(&self, key: TitleKey, enabled: bool) -> Result<(), BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        action(owner.set_user_flag(&key.id, false, enabled), "Could not save watched state.")
            .map(|_| ())
    }

    pub fn set_favourite(&self, key: TitleKey, enabled: bool) -> Result<(), BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        action(
            owner.set_user_flag(&key.id, true, enabled),
            "Could not save favourite.",
        )
        .map(|_| ())
    }
}

pub(crate) fn load_preferences(profile: &Path) -> Result<Preferences> {
    let path = profile.join("preferences.json");
    if path.try_exists()? {
        preferences::load(&path)
    } else {
        // Keep the existing Android subtitle size for profiles without settings.
        Ok(Preferences {
            subtitle_size: 55,
            ..Preferences::default()
        })
    }
}

pub(crate) struct PlaybackDefaults {
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub autoplay: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub performance: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub subtitle_size: u32,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub resume_rewind: ResumeRewind,
}

impl From<Preferences> for PlaybackDefaults {
    fn from(prefs: Preferences) -> Self {
        Self {
            autoplay: prefs.autoplay,
            performance: prefs.performance_overlay,
            subtitle_size: prefs.subtitle_size.clamp(16, 72),
            resume_rewind: prefs.resume_rewind,
        }
    }
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum GridSize {
    Small,
    Medium,
    Large,
}

#[derive(uniffi::Record)]
pub struct ShelfOption {
    pub id: u32,
    pub name: String,
    pub visible: bool,
}

#[derive(uniffi::Record)]
pub struct PhoneSettings {
    pub background: BackgroundStyle,
    pub adaptive_light: LightLevel,
    pub live_backdrops: LightLevel,
    pub reduce_motion: bool,
    pub technical_badges: bool,
    pub show_ratings: bool,
    pub show_logos: bool,
    pub collection_spotlight: bool,
    pub rotate_featured: bool,
    pub search_all: bool,
    pub autoplay: bool,
    pub performance: bool,
    pub detail_theme_songs: bool,
    pub detail_theme_backdrops: bool,
    pub subtitle_size: u32,
    pub resume_rewind_seconds: u32,
    pub remote_bitrate: Option<u32>,
    pub download_codec: super::offline::DownloadCodec,
    pub download_destination: Option<String>,
    pub grid_size: GridSize,
    pub rustyfin_recommendations: bool,
    pub shelves: Vec<ShelfOption>,
}

impl From<Preferences> for PhoneSettings {
    fn from(prefs: Preferences) -> Self {
        Self {
            background: prefs.home.featured.background.into(),
            adaptive_light: prefs.appearance.adaptive_light.into(),
            live_backdrops: prefs.appearance.live_backdrops.into(),
            reduce_motion: prefs.appearance.reduce_motion,
            technical_badges: prefs.appearance.show_technical_badges,
            show_ratings: prefs.appearance.show_rating_badges,
            show_logos: prefs.appearance.show_title_logos,
            collection_spotlight: prefs.appearance.collection_spotlight,
            rotate_featured: prefs.rotate,
            search_all: prefs.all_servers,
            autoplay: prefs.autoplay,
            performance: prefs.performance_overlay,
            detail_theme_songs: prefs.detail_theme_songs,
            detail_theme_backdrops: prefs.detail_theme_backdrops,
            subtitle_size: prefs.subtitle_size.clamp(16, 72),
            resume_rewind_seconds: prefs.resume_rewind.seconds(),
            remote_bitrate: prefs.remote_streaming_bitrate.map(NonZeroU32::get),
            download_codec: prefs.download_transcode_codec.into(),
            download_destination: prefs.download_destination.as_ref().map(|path| path.to_string_lossy().into_owned()),
            grid_size: match prefs.poster_size {
                PosterSize::Small => GridSize::Small,
                PosterSize::Medium => GridSize::Medium,
                PosterSize::Large => GridSize::Large,
            },
            rustyfin_recommendations: prefs.home.use_rustyfin(),
            shelves: ShelfKind::ALL
                .into_iter()
                .enumerate()
                .filter(|(_, kind)| {
                    supported_shelf(*kind)
                        && (prefs.home.use_rustyfin()
                            || !kind.ranked()
                            || *kind == ShelfKind::BecauseYouWatched)
                })
                .map(|(id, kind)| ShelfOption {
                    id: id as u32,
                    name: kind.title().into(),
                    visible: prefs.home.shelf_visible(kind),
                })
                .collect(),
        }
    }
}

#[derive(uniffi::Enum)]
pub enum SettingsChange {
    Background { style: BackgroundStyle },
    AdaptiveLight { level: LightLevel },
    LiveBackdrops { level: LightLevel },
    ReduceMotion { enabled: bool },
    TechnicalBadges { enabled: bool },
    ShowRatings { enabled: bool },
    ShowLogos { enabled: bool },
    CollectionSpotlight { enabled: bool },
    RotateFeatured { enabled: bool },
    SearchAll { enabled: bool },
    Autoplay { enabled: bool },
    Performance { enabled: bool },
    DetailThemeSongs { enabled: bool },
    DetailThemeBackdrops { enabled: bool },
    HideUnwatchedPreviews { enabled: bool },
    SubtitleSize { points: u32 },
    ResumeRewind { seconds: u32 },
    RemoteBitrate { bits_per_second: Option<u32> },
    ConvertedDownloadCodec { codec: super::offline::DownloadCodec },
    DownloadDestination { directory: Option<String> },
    PosterGrid { size: GridSize },
    Recommendations { rustyfin: bool },
    Shelf { id: u32, visible: bool },
    ResetHome,
}

#[derive(uniffi::Enum)]
pub enum ServiceKind {
    Seerr,
    AniList,
    MdbList,
}

#[uniffi::export]
impl Client {
    pub fn phone_settings(&self, origin: String) -> Result<PhoneSettings, BridgeError> {
        let owner = self.owner(Some(&origin))?;
        action(
            owner
                .profile_path()
                .and_then(|profile| load_preferences(&profile))
                .map(Into::into),
            "Could not read this profile's settings.",
        )
    }

    pub fn update_phone_settings(
        &self,
        origin: String,
        change: SettingsChange,
    ) -> Result<PhoneSettings, BridgeError> {
        let owner = self.owner(Some(&origin))?;
        action(
            (|| {
                let profile = owner.profile_path()?;
                let _write = self.preferences_write.lock().unwrap();
                let mut prefs = load_preferences(&profile)?;
                match change {
                    SettingsChange::Background { style } => prefs.home.featured.background = style.into(),
                    SettingsChange::AdaptiveLight { level } => prefs.appearance.adaptive_light = level.into(),
                    SettingsChange::LiveBackdrops { level } => prefs.appearance.live_backdrops = level.into(),
                    SettingsChange::ReduceMotion { enabled } => prefs.appearance.reduce_motion = enabled,
                    SettingsChange::TechnicalBadges { enabled } => prefs.appearance.show_technical_badges = enabled,
                    SettingsChange::ShowRatings { enabled } => prefs.appearance.show_rating_badges = enabled,
                    SettingsChange::ShowLogos { enabled } => prefs.appearance.show_title_logos = enabled,
                    SettingsChange::CollectionSpotlight { enabled } => prefs.appearance.collection_spotlight = enabled,
                    SettingsChange::RotateFeatured { enabled } => prefs.rotate = enabled,
                    SettingsChange::SearchAll { enabled } => prefs.all_servers = enabled,
                    SettingsChange::Autoplay { enabled } => prefs.autoplay = enabled,
                    SettingsChange::Performance { enabled } => prefs.performance_overlay = enabled,
                    SettingsChange::DetailThemeSongs { enabled } => prefs.detail_theme_songs = enabled,
                    SettingsChange::HideUnwatchedPreviews { enabled } => prefs.appearance.hide_unwatched_previews = enabled,
                    SettingsChange::DetailThemeBackdrops { enabled } => prefs.detail_theme_backdrops = enabled,
                    SettingsChange::SubtitleSize { points } => prefs.subtitle_size = points,
                    SettingsChange::ResumeRewind { seconds } => {
                        prefs.resume_rewind = ResumeRewind::CHOICES.into_iter()
                            .find(|rewind| rewind.seconds() == seconds)
                            .context("Unsupported rewind duration")?;
                    }
                    SettingsChange::RemoteBitrate { bits_per_second } => {
                        prefs.remote_streaming_bitrate = bits_per_second.and_then(NonZeroU32::new);
                    }
                    SettingsChange::ConvertedDownloadCodec { codec } => prefs.download_transcode_codec = codec.into(),
                    SettingsChange::DownloadDestination { directory } => {
                        let directory = directory.map(std::path::PathBuf::from);
                        if let Some(directory) = directory.as_deref() {
                            rustyfin_core::jellyfin::offline::prepare_download_destination(&profile, directory)?;
                        }
                        prefs.download_destination = directory;
                    }
                    SettingsChange::PosterGrid { size } => {
                        prefs.poster_size = match size {
                            GridSize::Small => PosterSize::Small,
                            GridSize::Medium => PosterSize::Medium,
                            GridSize::Large => PosterSize::Large,
                        }
                    }
                    SettingsChange::Recommendations { rustyfin } => {
                        prefs.home.set_use_rustyfin(rustyfin)
                    }
                    SettingsChange::Shelf { id, visible } => {
                        let kind = *ShelfKind::ALL
                            .get(id as usize)
                            .filter(|k| supported_shelf(**k))
                            .context("Unknown shelf.")?;
                        if prefs.home.shelf_visible(kind) != visible {
                            prefs.home.toggle_shelf(kind);
                        }
                    }
                    SettingsChange::ResetHome => prefs.home.reset_layout(),
                }
                prefs.validate_portable()?;
                preferences::save(&profile.join("preferences.json"), &prefs)?;
                Ok(prefs.into())
            })(),
            "Could not save this profile's settings.",
        )
    }

    pub fn export_phone_settings(&self, origin: String) -> Result<Vec<u8>, BridgeError> {
        let owner = self.owner(Some(&origin))?;
        action(
            owner.profile_path()
                .and_then(|profile| load_preferences(&profile))
                .and_then(|prefs| prefs.encode_backup()),
            "Could not export this profile's settings.",
        )
    }

    pub fn import_phone_settings(
        &self,
        origin: String,
        bytes: Vec<u8>,
    ) -> Result<PhoneSettings, BridgeError> {
        let owner = self.owner(Some(&origin))?;
        action(
            (|| {
                let mut prefs = Preferences::decode_backup(&bytes)?;
                let profile = owner.profile_path()?;
                let _write = self.preferences_write.lock().unwrap();
                prefs.restore_device_settings(&load_preferences(&profile)?);
                preferences::save(&profile.join("preferences.json"), &prefs)?;
                Ok(prefs.into())
            })(),
            "Could not import the file. Choose a valid RustyFin version 1 settings backup.",
        )
    }

    pub fn make_active(&self, key: String) -> Result<Profile, BridgeError> {
        let active = action(self.vault.load(), "Could not read the active profile.")?
            .ok_or_else(|| failure("Sign in first."))?;
        if active.key() == key {
            return Ok(active.profile().into());
        }
        let saved = action(self.vault.profiles(), "Could not read connected profiles.")?;
        let next = saved
            .into_iter()
            .find(|account| account.key() == key)
            .ok_or_else(|| failure("This profile is unavailable."))?;
        action(
            (|| {
                self.vault
                    .0
                    .write_profile(active.key(), active.encode_for_vault()?)?;
                self.vault.save(&next)?;
                Ok(())
            })(),
            "Could not switch the active profile.",
        )?;
        let profile = self.register(next, true)?;
        self.register(active, false)?;
        Ok(profile)
    }

    pub fn check_service(
        &self,
        service: ServiceKind,
        address: String,
        secret: String,
    ) -> Result<(), BridgeError> {
        let secret = secret.trim().to_owned();
        if secret.is_empty() {
            return Err(failure("Enter a service key or token."));
        }
        let checked = match service {
            ServiceKind::Seerr => seerr::Seerr::new(&seerr::Connection {
                address,
                key: secret,
            })
            .and_then(|client| client.check()),
            ServiceKind::AniList => AniList::new(Some(secret))
                .and_then(|client| client.viewer())
                .map(|_| ()),
            ServiceKind::MdbList => Ratings::new(secret).and_then(|client| client.verify()),
        };
        action(
            checked,
            "The service could not verify this connection. Check the address, key or token.",
        )
    }
}
