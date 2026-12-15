use anyhow::Result;
use rustyfin_core::{
    artwork_cache::ArtworkCache,
    downloads::Coordinator,
    jellyfin::{
        Account, AccountProfile, ArtKind, CatalogQuery, Chapter, ClientConfig, CredentialStore,
        Item, MediaChoice, OriginalPlayback, PlaybackLimits, PlaybackOptions, PlaybackPolicy,
        PlaybackRequest, PlaybackSelection, PreparedPlayback, SdrPlayback, Segment, Server, Stream,
        TranscodeReason,
        account::{PairingClock, PairingGeneration, PairingSession},
        catalog_cache as shared_catalog,
        episodes::{EpisodeProgress, following_episodes, spotlight_index},
        failure::{FailureKind, LibraryProbe, classify, unreachable},
        hdr::{DolbyBaseLayer, StandardHdr, VideoFacts, standard_hdr},
        offline::{Download, SavedEdition},
    },
    preferences::{self, StorageRoots},
    timeline::seconds_from_ticks,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

mod artwork;
mod presentation;
mod cast;
mod catalog_cache;
mod destinations;
mod offline;
#[cfg(test)]
mod offline_recovery_tests;
#[cfg(target_os = "android")]
mod player;
#[cfg(any(target_os = "android", test))]
mod letterbox;
mod updater;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum BridgeError {
    #[error("{0}")]
    Failed(String),
}

fn failure(message: &str) -> BridgeError {
    BridgeError::Failed(message.into())
}

// Map transport errors at the action boundary. Native errors can contain authenticated URLs.
fn action<T>(result: Result<T>, message: &str) -> Result<T, BridgeError> {
    result.map_err(|_| failure(message))
}

#[uniffi::export(callback_interface)]
pub trait AndroidVault: Send + Sync {
    fn read(&self) -> Result<Option<Vec<u8>>, BridgeError>;
    fn write(&self, bytes: Vec<u8>) -> Result<(), BridgeError>;
    fn delete(&self) -> Result<(), BridgeError>;
    fn read_profiles(&self) -> Result<Vec<Vec<u8>>, BridgeError>;
    fn write_profile(&self, key: String, bytes: Vec<u8>) -> Result<(), BridgeError>;
}

struct Vault(Box<dyn AndroidVault>);

impl CredentialStore for Vault {
    fn load(&self) -> Result<Option<Account>> {
        self.0
            .read()?
            .as_deref()
            .map(Account::decode_from_vault)
            .transpose()
    }

    fn save(&self, account: &Account) -> Result<()> {
        Ok(self.0.write(account.encode_for_vault()?)?)
    }

    fn clear(&self) -> Result<()> {
        Ok(self.0.delete()?)
    }

    fn profiles(&self) -> Result<Vec<Account>> {
        self.0
            .read_profiles()?
            .iter()
            .map(|record| Account::decode_from_vault(record))
            .collect()
    }
}

#[derive(uniffi::Record)]
pub struct Profile {
    pub key: String,
    pub server: String,
    pub name: String,
}

impl From<AccountProfile> for Profile {
    fn from(profile: AccountProfile) -> Self {
        Self {
            key: profile.key(),
            server: profile.server,
            name: profile.username.unwrap_or(profile.user),
        }
    }
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct TitleKey {
    pub origin: String,
    pub id: String,
}

#[derive(Clone, uniffi::Record)]
pub struct Title {
    pub key: TitleKey,
    pub name: String,
    pub kind: String,
    pub year: Option<u32>,
    pub runtime_seconds: Option<f64>,
    pub index_number: Option<u32>,
    pub season_number: Option<u32>,
    pub rating: Option<f64>,
    pub release_date: Option<String>,
    pub synopsis: Option<String>,
    pub has_logo: bool,
    pub format: presentation::VideoFormat,
    pub has_artwork: bool,
    pub has_backdrop: bool,
    pub favourite: bool,
    pub watched: bool,
    pub resume_seconds: f64,
    pub episode_progress: f32,
}

impl From<Item> for Title {
    fn from(item: Item) -> Self {
        let format = presentation::item_format(&item);
        let has_logo = item.art(ArtKind::Logo).is_some();
        let has_artwork = item.art(ArtKind::Poster).is_some();
        let has_backdrop = browse_landscape(&item).is_some();
        let resume_seconds = seconds_from_ticks(item.position());
        let episode_progress = if item.kind == "Episode" {
            EpisodeProgress::from_item(&item).fraction()
        } else { 0.0 };
        let watched = item.user_data.as_ref().and_then(|data| data.played) == Some(true);
        Self {
            key: TitleKey {
                origin: item.origin.unwrap_or_default(),
                id: item.id,
            },
            rating: item.community_rating.filter(|n| n.is_finite() && *n > 0.),
            release_date: item.premiere_date.as_deref().and_then(|date| date.get(..10))
                .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
                .map(|day| day.to_string()),
            synopsis: item.overview,
            has_logo,
            format,
            name: if item.name.trim().is_empty() { "Untitled".into() } else { item.name },
            kind: item.kind,
            year: item.production_year,
            runtime_seconds: item.run_time_ticks.filter(|ticks| *ticks > 0).map(seconds_from_ticks),
            index_number: item.index_number,
            season_number: item.parent_index_number,
            has_artwork,
            has_backdrop,
            favourite: item.user_data.and_then(|data| data.is_favorite).unwrap_or(false),
            watched,
            resume_seconds,
            episode_progress,
        }
    }
}

fn browse_landscape(item: &Item) -> Option<rustyfin_core::jellyfin::Art> {
    if item.kind == "Episode" {
        item.landscape()
    } else {
        item.background_art().or_else(|| item.landscape())
    }
}

fn details_backdrop<'a>(
    item: &'a Item,
    children: &'a [Item],
    next_episode: Option<&'a Item>,
) -> Option<&'a Item> {
    let has_landscape = |item: &&Item| {
        if item.kind == "Episode" {
            item.landscape().is_some()
        } else {
            item.art(ArtKind::Backdrop).is_some()
        }
    };
    Some(item).filter(has_landscape).or_else(|| match item.kind.as_str() {
        "BoxSet" | "Season" => children.iter().find(has_landscape),
        "Series" => next_episode.filter(has_landscape),
        _ => None,
    })
}

#[cfg(test)]
#[test]
fn details_use_backdrops_and_episode_stills_without_stretching_posters() {
    let item = |value| serde_json::from_value::<Item>(value).unwrap();
    let collection = item(serde_json::json!({
        "Id": "collection", "Name": "Collection", "Type": "BoxSet",
        "ImageTags": { "Primary": "cover" }
    }));
    let movie = item(serde_json::json!({
        "Id": "movie", "Name": "Movie", "Type": "Movie", "RunTimeTicks": 54_000_000_000u64,
        "BackdropImageTags": ["movie-backdrop"]
    }));
    let episode = item(serde_json::json!({
        "Id": "episode", "Name": "Episode", "Type": "Episode", "IndexNumber": 2,
        "ImageTags": { "Primary": "episode-still" }, "ParentBackdropItemId": "series",
        "ParentBackdropImageTags": ["series-backdrop"]
    }));
    assert!(details_backdrop(&collection, &[], None).is_none());
    assert_eq!(
        details_backdrop(&collection, std::slice::from_ref(&movie), None).unwrap().id,
        "movie"
    );
    let still = browse_landscape(&episode).unwrap();
    assert_eq!(still.owner, "episode");
    assert_eq!(still.kind, ArtKind::Thumb);
    assert_eq!(Title::from(movie).runtime_seconds, Some(5_400.0));
    assert_eq!(Title::from(episode).index_number, Some(2));
    assert_eq!(Title::from(collection).runtime_seconds, None);
}

#[derive(uniffi::Enum)]
pub enum BrowseLibrary {
    Movies,
    Shows,
    Collections,
}

impl BrowseLibrary {
    const ALL: [Self; 3] = [Self::Movies, Self::Shows, Self::Collections];

    fn query(&self) -> CatalogQuery {
        CatalogQuery {
            kind: match self {
                Self::Movies => "Movie",
                Self::Shows => "Series",
                Self::Collections => "BoxSet",
            },
            ..CatalogQuery::default()
        }
    }
}

#[derive(uniffi::Record)]
pub struct CatalogPage {
    pub titles: Vec<Title>,
    pub total: u32,
    pub offline: bool,
}

#[derive(Clone, uniffi::Record)]
pub struct Selection {
    pub edition: Option<String>,
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
}

impl From<Selection> for MediaChoice {
    fn from(selection: Selection) -> Self {
        Self {
            source: selection.edition,
            audio: selection.audio,
            subtitle: selection.subtitle,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Track {
    pub index: i32,
    pub name: String,
    pub kind: String,
}

impl Track {
    fn from_stream(stream: &Stream) -> Option<Self> {
        let index = stream.index?;
        matches!(stream.kind.as_str(), "Audio" | "Subtitle").then(|| Self {
            index,
            name: stream
                .display_title
                .clone()
                .or_else(|| stream.title.clone())
                .or_else(|| stream.language.clone())
                .or_else(|| stream.codec.clone())
                .unwrap_or_else(|| format!("{} {}", stream.kind, index)),
            kind: stream.kind.clone(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum NativeHdrFormat {
    Hdr10,
    Hdr10Plus,
    Hlg,
}

#[derive(uniffi::Record)]
pub struct Edition {
    pub id: String,
    pub name: String,
    pub native_hdr: Option<NativeHdrFormat>,
    pub tracks: Vec<Track>,
    pub format: presentation::VideoFormat,
    pub base_layer: Option<String>,
}

fn native_hdr_stream(source: &rustyfin_core::jellyfin::Source) -> Option<(&Stream, NativeHdrFormat)> {
    let streams = source.media_streams.as_deref()?;
    // The native host cannot promise the transfer of another selectable video track.
    let facts = VideoFacts::from_streams(streams);
    if facts.track_count != 1 || facts.dolby.is_some() {
        return None;
    }
    let stream = streams.iter().find(|stream| stream.kind == "Video" && !stream.is_attached_pic)?;
    if !matches!(stream.codec.as_deref(), Some("hevc" | "h265")) {
        return None;
    }
    let format = match standard_hdr(stream)? {
        StandardHdr::Hdr10 => NativeHdrFormat::Hdr10,
        StandardHdr::Hdr10Plus => NativeHdrFormat::Hdr10Plus,
        StandardHdr::Hlg => NativeHdrFormat::Hlg,
    };
    Some((stream, format))
}

fn native_hdr_format(source: &rustyfin_core::jellyfin::Source) -> Option<NativeHdrFormat> {
    native_hdr_stream(source).map(|(_, format)| format)
}

fn dolby_base_label(source: &rustyfin_core::jellyfin::Source) -> Option<&'static str> {
    match VideoFacts::from_streams(source.media_streams.as_deref()?).dolby?.base_layer()? {
        DolbyBaseLayer::Hdr10 => Some("HDR10 base layer"),
        DolbyBaseLayer::Hlg => Some("HLG base layer"),
        DolbyBaseLayer::Sdr => Some("SDR base layer"),
    }
}

#[derive(uniffi::Record)]
pub struct NativeHdrVideo {
    pub format: NativeHdrFormat,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[test]
fn native_hdr_matches_the_hevc_transfer_and_excludes_dolby_vision() {
    let source = |codec, range| {
        serde_json::from_value(serde_json::json!({
            "Id": "fixture",
            "MediaStreams": [{"Type": "Video", "Codec": codec, "VideoRangeType": range}],
        }))
        .unwrap()
    };
    assert_eq!(native_hdr_format(&source("hevc", "HDR10PLUS")), Some(NativeHdrFormat::Hdr10Plus));
    assert_eq!(native_hdr_format(&source("h265", "HDR10")), Some(NativeHdrFormat::Hdr10));
    assert_eq!(native_hdr_format(&source("hevc", "DOVIWithHDR10Plus")), None);
    let dolby = source("hevc", "DOVIWithHLG");
    assert_eq!(dolby_base_label(&dolby), Some("HLG base layer"));
    assert_eq!(native_hdr_format(&dolby), None);
    let mut profile_five = source("hevc", "DOVIWithHDR10");
    profile_five.media_streams.as_mut().unwrap()[0].dv_profile = Some(5);
    assert_eq!(dolby_base_label(&profile_five), None);
    assert_eq!(native_hdr_format(&source("hevc", "SDR")), None);
    assert_eq!(native_hdr_format(&source("hevc", "HLG")), Some(NativeHdrFormat::Hlg));
    let mut tagged = source("hevc", "Unknown");
    let video = &mut tagged.media_streams.as_mut().unwrap()[0];
    video.color_transfer = Some("arib-std-b67".into());
    assert_eq!(native_hdr_format(&tagged), Some(NativeHdrFormat::Hlg));
    tagged.media_streams.as_mut().unwrap()[0].dv_profile = Some(8);
    assert_eq!(native_hdr_format(&tagged), None);
    assert_eq!(native_hdr_format(&source("av1", "HDR10Plus")), None);
}

#[derive(uniffi::Record)]
pub struct DetailCredit {
    pub has_portrait: bool,
    pub key: TitleKey,
    pub name: String,
    pub role: Option<String>,
}

#[derive(uniffi::Record)]
pub struct DetailChapter {
    pub index: u32,
    pub name: Option<String>,
    pub position: f64,
    pub has_image: bool,
    pub resume_progress: Option<f32>,
}

#[derive(uniffi::Record)]
pub struct Details {
    pub chapters: Vec<DetailChapter>,
    pub hide_unwatched_previews: bool,
    pub credits: Vec<DetailCredit>,
    pub community_rating: Option<f64>,
    pub personal_rating: Option<bool>,
    pub related_key: Option<TitleKey>,
    pub title: Title,
    pub backdrop: Option<Title>,
    pub overview: Option<String>,
    pub official_rating: Option<String>,
    pub genres: Vec<String>,
    pub resume_seconds: f64,
    pub editions: Vec<Edition>,
    pub selection: Selection,
    pub children: Vec<Title>,
    pub next_episode: Option<Title>,
    pub following: Vec<Title>,
    pub offline: bool,
    pub downloads: Vec<offline::SavedDownload>,
    pub offline_episodes: u32,
    pub can_play_offline: bool,
    pub series_downloads: Option<offline::SeriesDownloads>,
}

#[derive(uniffi::Object)]
pub struct Prepared {
    request: OriginalPlayback,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    online: Option<Arc<OnlinePlayback>>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    transcode: Option<StreamTranscode>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    playback_defaults: destinations::PlaybackDefaults,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    title: Title,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    chapters: Vec<Chapter>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    previous: Option<Title>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    segments: Vec<Segment>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    next: Option<Title>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    offline: Option<offline::LocalMedia>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    preference: Option<(PathBuf, MediaChoice)>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    warning: Option<String>,
}

struct OnlinePlayback {
    owner: Server,
    item: Item,
    limits: PlaybackLimits,
}

impl OnlinePlayback {
    fn prepare(
        &self,
        position: Option<f64>,
        selection: PlaybackSelection,
        policy: PlaybackPolicy,
    ) -> Result<PreparedPlayback> {
        self.owner.prepare_playback_with_stream_limits(
            self.item.clone(),
            position,
            selection,
            PlaybackOptions {
                policy,
                ..PlaybackOptions::default()
            },
            self.limits,
            |_| false,
        )
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct StreamTranscode {
    reason: TranscodeReason,
    limit: Option<std::num::NonZeroU32>,
}

impl From<&SdrPlayback> for StreamTranscode {
    fn from(stream: &SdrPlayback) -> Self {
        Self { reason: stream.reason, limit: stream.bitrate_limit }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ConnectionState {
    Online,
    Offline,
    SignInRequired,
    Failed,
}

const ARTWORK_DISK_BUDGET: u64 = 256 * 1024 * 1024;

#[derive(Default)]
struct ActivePairing {
    generation: PairingGeneration,
    requested: bool,
    session: Option<PairingSession>,
}

#[derive(Default)]
struct ClientState {
    server: Option<Server>,
    connected: Vec<Server>,
    artwork: HashMap<(String, String, ArtKind), rustyfin_core::jellyfin::Art>,
}

impl ClientState {
    fn title(&mut self, item: Item) -> Title {
        if let Some(origin) = &item.origin {
            for (kind, art) in [
                (ArtKind::Poster, item.art(ArtKind::Poster)),
                (ArtKind::Logo, item.art(ArtKind::Logo)),
                (ArtKind::Backdrop, browse_landscape(&item)),
            ] {
                if let Some(art) = art {
                    self.artwork.insert((origin.clone(), item.id.clone(), kind), art);
                }
            }
        }
        item.into()
    }
}

#[derive(uniffi::Object)]
pub struct Client {
    config: ClientConfig,
    vault: Vault,
    state: Mutex<ClientState>,
    pairing: Mutex<ActivePairing>,
    downloads: Mutex<HashMap<String, Coordinator>>,
    preferences_write: Mutex<()>,
}

impl Client {
    fn server_at(&self, address: &str) -> Result<Server, BridgeError> {
        action(
            Server::new(address, self.config.clone()),
            "Enter a full Jellyfin HTTP or HTTPS server address.",
        )
    }

    fn register(&self, account: Account, active: bool) -> Result<Profile, BridgeError> {
        let profile = account.profile().into();
        let server = action(
            Server::restore(account, self.config.clone()),
            "This account could not be restored.",
        )?;
        let mut state = self.state.lock().unwrap();
        let key = server.identity().map(|account| account.key());
        state.connected.retain(|existing| existing.identity().map(|a| a.key()) != key);
        if active {
            state.server = Some(server);
        } else if state.server.as_ref().and_then(Server::identity).map(AccountProfile::key) != key {
            state.connected.push(server);
        }
        Ok(profile)
    }

    fn save_account(&self, account: Account) -> Result<Profile, BridgeError> {
        let active = self
            .state
            .lock()
            .unwrap()
            .server
            .as_ref()
            .and_then(Server::identity)
            .is_none_or(|current| current.key() == account.key());
        action(
            (|| {
                if active {
                    self.vault.save(&account)?;
                } else {
                    self.vault
                        .0
                        .write_profile(account.key(), account.encode_for_vault()?)?;
                }
                Ok(())
            })(),
            "Android could not save this account.",
        )?;
        self.register(account, active)
    }

    fn reauthentication_address(&self, origin: &str) -> Result<String, BridgeError> {
        self.owner(Some(origin))?.identity().map(|profile| profile.server.clone())
            .ok_or_else(|| failure("This library account is unavailable."))
    }

    fn finish_sign_in(&self, account: Account, expected: Option<&str>) -> Result<Profile, BridgeError> {
        if expected.is_some_and(|origin| origin != account.key()) {
            return Err(failure("Use the Jellyfin account already associated with this address."));
        }
        self.save_account(account)
    }

    fn pair_at(
        &self,
        address: &str,
        expected: Option<String>,
        attempt: u64,
    ) -> Result<Option<String>, BridgeError> {
        {
            let mut pairing = self.pairing.lock().unwrap();
            if !pairing.generation.is_current(attempt) || pairing.requested {
                return Ok(None);
            }
            pairing.requested = true;
        }
        let server = self.server_at(address)?;
        let result = PairingSession::start(server, expected);
        let mut pairing = self.pairing.lock().unwrap();
        if !pairing.generation.is_current(attempt) {
            return Ok(None);
        }
        let session = action(result, "Could not contact Jellyfin for Quick Connect.")?
            .ok_or_else(|| failure("Quick Connect is disabled. Sign in with a password."))?;
        let code = session.code().to_owned();
        pairing.session = Some(session);
        Ok(Some(code))
    }

    fn owner(&self, origin: Option<&str>) -> Result<Server, BridgeError> {
        let state = self.state.lock().unwrap();
        let server = state
            .server
            .as_ref()
            .ok_or_else(|| failure("Sign in first."))?;
        server
            .source_server(&state.connected, &[], origin)
            .ok_or_else(|| failure("This title belongs to a different account."))
    }

    fn titles(&self, items: Vec<Item>) -> Vec<Title> {
        let mut state = self.state.lock().unwrap();
        items.into_iter().map(|item| state.title(item)).collect()
    }

    fn title(&self, item: Item) -> Title {
        self.state.lock().unwrap().title(item)
    }
}

fn cached_fallback(error: &anyhow::Error) -> bool {
    unreachable(error) || classify(error) == FailureKind::Unauthorized
}

fn detail_children(owner: &Server, item: &Item) -> Result<Vec<Item>> {
    Ok(match item.kind.as_str() {
        "Series" => match owner.seasons(&item.id) {
            Ok(seasons) if !seasons.is_empty() => seasons,
            _ => owner.season_episodes(&item.id, None)?,
        },
        "Season" => {
            let series = item.series_id.as_deref()
                .ok_or_else(|| anyhow::anyhow!("Season is missing its series"))?;
            owner.season_episodes(series, Some(&item.id))?
        }
        "BoxSet" => owner.collection_lineup(item)?.items,
        "Person" => owner.children(item, None, 0)?.items,
        _ => Vec::new(),
    })
}

fn next_series_episode(owner: &Server, series: &Item, children: &[Item]) -> Option<Item> {
    use rustyfin_core::jellyfin::episodes::{first_playable_episode, first_season};
    owner.series_target(&series.id).ok().flatten().or_else(|| {
        let season = first_season(children).filter(|item| item.kind == "Season");
        if let Some(season) = season {
            let episodes = owner.season_episodes(&series.id, Some(&season.id)).ok()?;
            first_playable_episode(&episodes)
        } else {
            first_playable_episode(children)
        }
    })
}

#[uniffi::export]
impl Client {
    #[uniffi::constructor]
    pub fn new(
        device_name: String,
        installation_id: String,
        app_version: String,
        data: String,
        cache: String,
        vault: Box<dyn AndroidVault>,
    ) -> Arc<Self> {
        Arc::new(Self {
            config: ClientConfig {
                device_name,
                installation_id,
                app_version,
                storage: StorageRoots {
                    data: PathBuf::from(data),
                    cache: PathBuf::from(cache),
                },
            },
            vault: Vault(vault),
            state: Mutex::new(ClientState::default()),
            pairing: Mutex::default(),
            downloads: Mutex::default(),
            preferences_write: Mutex::default(),
        })
    }

    pub fn restore(&self) -> Result<Option<Profile>, BridgeError> {
        let profile = action(
            self.vault.load(),
            "Android could not open the saved account. Clear it and sign in again.",
        )?
        .map(|account| self.register(account, true))
        .transpose()?;
        if profile.is_some() {
            for account in action(self.vault.profiles(), "Could not open saved libraries.")? {
                self.register(account, false)?;
            }
        }
        Ok(profile)
    }

    pub fn profiles(&self) -> Vec<Profile> {
        let state = self.state.lock().unwrap();
        state
            .server
            .iter()
            .chain(&state.connected)
            .filter_map(Server::identity)
            .cloned()
            .map(Profile::from)
            .collect()
    }

    pub fn sign_in(
        &self,
        address: String,
        username: String,
        password: String,
    ) -> Result<Profile, BridgeError> {
        self.cancel_pairing();
        let server = self.server_at(&address)?;
        let account = action(
            server.authenticate_by_name(&username, &password),
            "Sign-in failed. Check the server address, username and password.",
        )?;
        self.save_account(account)
    }

    pub fn reauthenticate(
        &self, origin: String, username: String, password: String,
    ) -> Result<Profile, BridgeError> {
        self.cancel_pairing();
        let address = self.reauthentication_address(&origin)?;
        let server = self.server_at(&address)?;
        let account = action(
            server.authenticate_by_name(&username, &password),
            "Sign-in failed. Check your Jellyfin username and password.",
        )?;
        self.finish_sign_in(account, Some(&origin))
    }

    pub fn cancel_pairing(&self) -> u64 {
        let mut pairing = self.pairing.lock().unwrap();
        pairing.session = None;
        pairing.requested = false;
        pairing.generation.advance()
    }

    pub fn pairing_poll_interval_ms(&self) -> u64 {
        PairingClock::POLL_INTERVAL.as_millis() as u64
    }

    pub fn begin_pairing(
        &self,
        address: String,
        attempt: u64,
    ) -> Result<Option<String>, BridgeError> {
        self.pair_at(&address, None, attempt)
    }

    pub fn begin_reauthentication_pairing(
        &self,
        origin: String,
        attempt: u64,
    ) -> Result<Option<String>, BridgeError> {
        let address = self.reauthentication_address(&origin)?;
        self.pair_at(&address, Some(origin), attempt)
    }

    pub fn claim_pairing(&self, attempt: u64) -> Result<Option<Profile>, BridgeError> {
        let session = {
            let pairing = self.pairing.lock().unwrap();
            if !pairing.generation.is_current(attempt) {
                return Ok(None);
            }
            pairing.session.clone()
        };
        let Some(session) = session else {
            return Ok(None);
        };
        let claimed = session.claim();
        let mut pairing = self.pairing.lock().unwrap();
        if !pairing.generation.is_current(attempt) {
            return Ok(None);
        }
        let Some(account) = action(
            claimed,
            "Quick Connect failed. Request a new code or use a password.",
        )?
        else {
            return Ok(None);
        };
        // Saving uses local secure storage. Keep the attempt current through that commit.
        pairing.session = None;
        pairing.generation.advance();
        self.save_account(account).map(Some)
    }

    pub fn sign_out(&self) -> Result<(), BridgeError> {
        self.cancel_pairing();
        action(
            self.vault.clear(),
            "Android could not clear the saved account.",
        )?;
        *self.state.lock().unwrap() = ClientState::default();
        self.downloads.lock().unwrap().clear();
        Ok(())
    }

    pub fn connection_state(&self, origin: String) -> ConnectionState {
        let Ok(server) = self.owner(Some(&origin)) else { return ConnectionState::Failed; };
        match server.probe_libraries(Duration::from_secs(4)) {
            LibraryProbe::Online(libraries) => {
                if let Ok(profile) = server.profile_path() {
                    shared_catalog::remember_libraries(&profile, &libraries);
                }
                ConnectionState::Online
            }
            LibraryProbe::Offline => ConnectionState::Offline,
            LibraryProbe::SignInRequired => ConnectionState::SignInRequired,
            LibraryProbe::Failed(_) => ConnectionState::Failed,
        }
    }

    pub fn cache_library(&self, origin: String, library: BrowseLibrary) -> Result<(), BridgeError> {
        let server = self.owner(Some(&origin))?;
        let result = server.profile_path()
            .and_then(|profile| shared_catalog::cache_library(&server, &profile, &library.query()));
        action(result, "Could not refresh the cached library.")
    }

    pub fn cached_library(&self, origin: String) -> Option<BrowseLibrary> {
        let profile = self.owner(Some(&origin)).ok()?.profile_path().ok()?;
        BrowseLibrary::ALL.into_iter().find(|library| {
            shared_catalog::cached_catalog(&profile, &library.query(), &origin)
                .is_some_and(|page| !page.items.is_empty())
        })
    }

    pub fn catalog(
        &self,
        library: BrowseLibrary,
        offset: u32,
        origin: Option<String>,
        filter: destinations::LibraryFilter,
        sort: destinations::LibrarySort,
        offline: bool,
    ) -> Result<CatalogPage, BridgeError> {
        let query = CatalogQuery {
            favorites: filter == destinations::LibraryFilter::Favourites,
            unwatched: filter == destinations::LibraryFilter::Unwatched,
            sort: match sort {
                destinations::LibrarySort::Title => "SortName",
                destinations::LibrarySort::RecentlyAdded => "DateCreated",
                destinations::LibrarySort::ReleaseYear => "ProductionYear,SortName",
            },
            descending: sort != destinations::LibrarySort::Title,
            ..library.query()
        };
        let server = self.owner(origin.as_deref())?;
        let profile = action(server.profile_path(), "Could not open this library.")?;
        let account = server.identity().ok_or_else(|| failure("Sign in first."))?.key();
        let offset = offset as usize;
        const PAGE_SIZE: usize = 36;
        let live = (!offline).then(|| server.catalog(&query, None, offset, PAGE_SIZE));
        let (page, offline) = match live {
            Some(Ok(page)) => {
                shared_catalog::remember_page(&profile, shared_catalog::View::Catalog(&query), offset, &page);
                (page, false)
            }
            Some(Err(error)) if !cached_fallback(&error) =>
                return Err(failure("Could not load the library.")),
            _ => {
                let page = catalog_cache::browse(&profile, &query, &account)
                    .unwrap_or(rustyfin_core::jellyfin::Page { items: Vec::new(), total_record_count: 0 });
                (rustyfin_core::jellyfin::Page {
                    items: page.items.into_iter().skip(offset).take(PAGE_SIZE).collect(),
                    total_record_count: page.total_record_count,
                }, true)
            }
        };
        Ok(CatalogPage {
            titles: self.titles(page.items),
            total: page.total_record_count as u32,
            offline,
        })
    }

    pub fn details(
        &self,
        key: TitleKey,
        offline: bool,
        edition_override: Option<Selection>,
    ) -> Result<Details, BridgeError> {
        self.child_details(key, offline, edition_override, None)
    }

    pub fn child_details(
        &self, key: TitleKey, offline: bool, edition_override: Option<Selection>,
        parent: Option<TitleKey>,
    ) -> Result<Details, BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        let profile = action(owner.profile_path(), "Could not open this library.")?;
        let live = (!offline).then(|| {
            let item = owner.item(&key.id)?;
            let children = detail_children(&owner, &item)?;
            Ok::<_, anyhow::Error>((item, children))
        });
        let (item, children, offline) = match live {
            Some(Ok((item, children))) => {
                let children = catalog_cache::remember_details(&profile, &item, children);
                (item, children, false)
            }
            Some(Err(error)) if !cached_fallback(&error) =>
                return Err(failure("Could not load title details.")),
            _ => {
                let (item, children) = catalog_cache::cached_details(&profile, &key, parent.as_ref())
                    .ok_or_else(|| failure("This title was not cached. Open Downloads to see what you can play offline."))?;
                (item, children, true)
            }
        };
        let saved: MediaChoice = action(
            preferences::load(&preferences::item_path(&profile, &item.id)),
            "Could not load saved track preferences.",
        )?;
        let editions = item
            .media_sources
            .iter()
            .flatten()
            .map(|source| Edition {
                id: source.id.clone(),
                native_hdr: native_hdr_format(source),
                format: item.file_formats(Some(&source.id)).into(),
                base_layer: dolby_base_label(source).map(str::to_owned),
                name: source
                    .name
                    .clone()
                    .or_else(|| source.container.clone())
                    .unwrap_or_else(|| "Original".into()),
                tracks: source
                    .media_streams
                    .iter()
                    .flatten()
                    .filter_map(Track::from_stream)
                    .collect(),
            })
            .collect();
        let downloads = if item.playable() {
            self.download_rows(&profile, Some(&item.id)).unwrap_or_default()
        } else {
            Vec::new()
        };
        let local_records = Download::list(&profile).unwrap_or_default();
        let preferred = edition_override.as_ref()
            .map_or(saved.source.as_deref(), |choice| choice.edition.as_deref());
        let offline_copy = Download::saved_copy(&local_records, &profile, &item,
            preferred.map_or(SavedEdition::Any, SavedEdition::Prefer));
        let next_episode = if item.kind != "Series" {
            None
        } else if offline {
            offline_copy.and_then(|d| d.item_with_progress(&profile).ok())
        } else {
            next_series_episode(&owner, &item, &children)
        };
        let following = next_episode.as_ref().map_or_else(Vec::new, |target| {
            let episodes = if offline {
                let mut seen = std::collections::HashSet::new();
                let mut saved: Vec<_> = local_records.iter()
                    .filter(|copy| copy.belongs_to(&item)
                        && copy.item.season_id == target.season_id
                        && copy.playable_on_disk(&profile)
                        && seen.insert(copy.item.id.clone()))
                    .filter_map(|copy| copy.item_with_progress(&profile).ok())
                    .collect();
                saved.sort_by_key(|episode| (episode.parent_index_number, episode.index_number));
                saved
            } else if children.iter().any(|child| child.kind == "Season") {
                owner.season_episodes(&item.id, target.season_id.as_deref()).unwrap_or_default()
            } else {
                children.clone()
            };
            spotlight_index(&episodes, Some(target), |_| true)
                .filter(|&index| episodes[index].id == target.id && episodes[index].origin == target.origin)
                .map_or_else(Vec::new, |index| following_episodes(&episodes, index, &[]).cloned().collect())
        });
        let offline_episodes = if matches!(item.kind.as_str(), "Series" | "Season") {
            local_records.iter().filter(|d| d.belongs_to(&item) && d.playable_on_disk(&profile))
                .map(|d| &d.item.id).collect::<std::collections::HashSet<_>>().len() as u32
        } else { 0 };
        let resume_ticks = if offline {
            offline_copy
                .and_then(|d| d.item_with_progress(&profile).ok())
                .map_or(0, |item| item.position())
        } else {
            item.position()
        };
        let credits = {
            let mut state = self.state.lock().unwrap();
            item.people.iter().flatten().filter(|person| !person.id.is_empty()).map(|person| {
                let portrait = person.portrait(Some(&key.origin));
                let has_portrait = portrait.is_some();
                if let Some(art) = portrait {
                    state.artwork.insert((key.origin.clone(), person.id.clone(), ArtKind::Poster), art);
                }
                DetailCredit {
                    key: TitleKey { origin: key.origin.clone(), id: person.id.clone() },
                    name: person.name.clone(),
                    role: person.role.clone().or_else(|| person.kind.clone()),
                    has_portrait,
                }
            }).collect()
        };
        let chapters = {
            let mut state = self.state.lock().unwrap();
            let chapters = item.chapters.as_deref().unwrap_or_default();
            let active = (resume_ticks > 0).then(|| rustyfin_core::timeline::chapter_at_ticks(chapters, resume_ticks)).flatten();
            chapters.iter().enumerate().map(|(index, chapter)| {
                let kind = ArtKind::Chapter(index);
                let art = item.art(kind);
                let has_image = art.is_some() || item.trickplay.is_some();
                if let Some(art) = art {
                    state.artwork.insert((key.origin.clone(), key.id.clone(), kind), art);
                }
                let end = chapters.get(index + 1).map(|next| next.start_position_ticks)
                    .or(item.run_time_ticks);
                let resume_progress = (active == Some(index)).then(|| {
                    rustyfin_core::timeline::chapter_progress(resume_ticks, chapter.start_position_ticks, end)
                }).flatten();
                DetailChapter { index: index as u32, name: chapter.name.clone(),
                    position: chapter.start_seconds(), has_image, resume_progress }
            }).collect()
        };
        Ok(Details {
            chapters,
            hide_unwatched_previews: if matches!(item.kind.as_str(), "Series" | "Season") {
                action(destinations::load_preferences(&profile), "Could not load preview preferences.")?
                    .appearance.hide_unwatched_previews
            } else { false },
            credits,
            community_rating: item.community_rating,
            personal_rating: item.user_data.as_ref().and_then(|data| data.thumb()),
            related_key: item.related_id().map(|id| TitleKey { origin: key.origin.clone(), id: id.to_owned() }),
            series_downloads: (item.kind == "Series")
                .then(|| offline::SeriesDownloads::load(&profile, &item.id).unwrap_or_default()),
            backdrop: details_backdrop(&item, &children, next_episode.as_ref())
                .map(|item| self.title(item.clone())),
            overview: item.overview.clone(),
            official_rating: item.official_rating.clone(),
            genres: item.genres.clone().unwrap_or_default(),
            resume_seconds: seconds_from_ticks(resume_ticks),
            title: self.title(item),
            editions,
            selection: Selection {
                edition: saved.source,
                audio: saved.audio,
                subtitle: saved.subtitle,
            },
            children: self.titles(children),
            next_episode: next_episode.map(|episode| self.title(episode)),
            following: self.titles(following),
            offline,
            downloads,
            offline_episodes,
            can_play_offline: offline_copy.is_some(),
        })
    }

    pub fn artwork(&self, key: TitleKey, wide: bool, local_only: bool) -> Option<Vec<u8>> {
        self.detail_art(&key, if wide { ArtKind::Backdrop } else { ArtKind::Poster }, local_only)
    }

    pub fn chapter_artwork(
        &self, key: TitleKey, index: u32, edition: Option<String>, local_only: bool,
    ) -> Option<Vec<u8>> {
        if let Some(bytes) = self.detail_art(&key, ArtKind::Chapter(index as usize), true) {
            return Some(bytes);
        }
        let owner = self.owner(Some(&key.origin)).ok()?;
        let root = self.config.storage.cache.join("posters");
        let cache = ArtworkCache::new(&root, ARTWORK_DISK_BUDGET);
        let entry = cache.chapter_preview(&owner, &key.id, index as usize, edition.as_deref());
        if let Some(bytes) = entry.as_ref().and_then(|entry| entry.read_with_legacy()) {
            return Some(bytes);
        }
        if local_only {
            return None;
        }
        let item = owner.profile_path().ok()
            .and_then(|profile| catalog_cache::title(&profile, &key, None))
            .or_else(|| owner.item(&key.id).ok())?;
        let bytes = owner.chapter_preview_bytes(&item, index as usize, edition.as_deref(), 240).ok()??;
        if let Some(entry) = entry {
            let _ = entry.store(&bytes);
        }
        Some(bytes)
    }
}

impl Client {
    fn detail_art(&self, key: &TitleKey, kind: ArtKind, local_only: bool) -> Option<Vec<u8>> {
        let art = self.state.lock().unwrap().artwork
            .get(&(key.origin.clone(), key.id.clone(), kind))
            .cloned()?;
        let owner = self.owner(Some(&key.origin)).ok()?;
        let root = self.config.storage.cache.join("posters");
        let cache = ArtworkCache::new(&root, ARTWORK_DISK_BUDGET);
        let entry = cache.entry(&owner, &art);
        if let Some(bytes) = entry.as_ref().and_then(|entry| entry.read_with_legacy()) {
            return Some(bytes);
        }
        if local_only {
            return None;
        }
        let bytes = owner.artwork(&art).ok()?;
        if let Some(entry) = entry {
            let _ = entry.store(&bytes);
        }
        Some(bytes)
    }
}

#[uniffi::export]
impl Client {
    pub fn prepare(
        &self,
        key: TitleKey,
        from_beginning: bool,
        selection: Option<Selection>,
        offline: bool,
    ) -> Result<Arc<Prepared>, BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        let choice = selection.map(MediaChoice::from);
        if !offline {
            let live = owner.item(&key.id).and_then(|item| {
                self.prepare_online(owner.clone(), item, from_beginning, choice.clone())
            });
            match live {
                Ok(prepared) => return Ok(prepared),
                Err(error) if !cached_fallback(&error) => {
                    return Err(failure("Jellyfin could not open this edition or its selected tracks."));
                }
                Err(_) => {}
            }
        }
        let profile = action(owner.profile_path(), "Could not open this playback profile.")?;
        let saved: MediaChoice = action(
            preferences::load(&preferences::item_path(&profile, &key.id)),
            "Could not read this title's track preferences.",
        )?;
        let preferred = choice.as_ref().unwrap_or(&saved).source.as_deref();
        let records = action(Download::list(&profile), "Could not open saved downloads.")?;
        let download = offline::saved_copy(&records, &profile, &key, preferred)
            .ok_or_else(|| failure("This title has no playable download on this device."))?;
        offline::prepare_local(download.clone(), owner, profile, from_beginning)
    }

    pub fn prepare_next(&self, key: TitleKey) -> Result<Arc<Prepared>, BridgeError> {
        let owner = self.owner(Some(&key.origin))?;
        let item = action(owner.item(&key.id), "Could not open the next episode.")?;
        action(self.prepare_online(owner, item, true, None), "Could not open the next episode.")
    }

    pub fn playback_episodes(
        &self,
        key: TitleKey,
        offline: bool,
    ) -> Result<Vec<Title>, BridgeError> {
        if offline {
            return self.downloaded_episodes(&key);
        }
        let owner = self.owner(Some(&key.origin))?;
        action(
            (|| {
                let episode = owner.item(&key.id)?;
                Ok(owner
                    .episode_group(&episode, vec![], 0)?
                    .episodes
                    .into_iter()
                    .map(Title::from)
                    .collect())
            })(),
            "Could not load episodes for this season.",
        )
    }
}

impl Client {
    fn prepare_online(
        &self,
        owner: Server,
        item: Item,
        from_beginning: bool,
        choice: Option<MediaChoice>,
    ) -> Result<Arc<Prepared>> {
        let profile = owner.profile_path()?;
        let prefs = destinations::load_preferences(&profile)?;
        let mut online = OnlinePlayback {
            owner,
            item,
            limits: PlaybackLimits {
                remote_bitrate: prefs.remote_streaming_bitrate,
                detect_remote: true,
                ..PlaybackLimits::default()
            },
        };
        let prepared = online.prepare(
            from_beginning.then_some(0.0),
            choice.map_or(PlaybackSelection::Profile, PlaybackSelection::Explicit),
            PlaybackPolicy::PreferOriginal,
        )?;
        let path = preferences::item_path(&profile, &prepared.item.id);
        preferences::save(&path, &prepared.choice)?;
        let (previous, next) = if prepared.item.kind == "Episode" {
            online
                .owner
                .episode_neighbors(&prepared.item)
                .unwrap_or_else(|_| {
                    (
                        None,
                        online.owner.next_episode(&prepared.item).ok().flatten(),
                    )
                })
        } else {
            (None, None)
        };
        let chapters = prepared.item.chapters.clone().unwrap_or_default();
        let (request, transcode) = match prepared.request {
            PlaybackRequest::Original(request) => (request, None),
            PlaybackRequest::ServerSdr(stream) => {
                let transcode = StreamTranscode::from(&stream);
                (stream.into_renderer_input(), Some(transcode))
            }
        };
        online.item = prepared.item.clone();
        Ok(Arc::new(Prepared {
            request,
            online: Some(Arc::new(online)),
            transcode,
            playback_defaults: prefs.into(),
            title: prepared.item.into(),
            chapters,
            previous: previous.map(Title::from),
            segments: prepared.segments,
            next: next.map(Title::from),
            offline: None,
            preference: Some((path, prepared.choice)),
            warning: prepared.warning.map(|warning| warning.message().into()),
        }))
    }
}

#[uniffi::export]
impl Prepared {
    pub fn native_hdr_video(&self) -> Option<NativeHdrVideo> {
        let (stream, format) = native_hdr_stream(&self.request.source)?;
        (!self.request.is_server_sdr()).then_some(NativeHdrVideo {
            format,
            width: stream.width,
            height: stream.height,
        })
    }

    pub fn resume_seconds(&self) -> f64 {
        self.request.resume
    }

    pub fn downloaded_title(&self) -> Option<Title> {
        self.offline.as_ref().map(|_| self.title.clone())
    }
}
