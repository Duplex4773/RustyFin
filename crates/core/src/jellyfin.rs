use std::{borrow::Cow, collections::HashMap, num::NonZeroU32, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use url::Url;

pub mod account;
pub mod carousel;
mod catalog;
pub mod catalog_cache;
pub mod catalog_pages;
pub mod detail;
mod discover_shelves;
pub mod discovery;
pub mod edit;
pub mod episodes;
pub mod failure;
pub mod featured;
pub mod federation;
pub mod feedback;
pub mod file_info;
pub mod formats;
pub mod hdr;
mod sdr;
pub use sdr::{SdrPlayback, TranscodeCodec, TranscodeReason};
mod download_accounts;
pub mod home_state;
pub mod identity;
pub mod lineup;
pub mod live;
mod media;
pub mod offline;
mod theme_media;
pub use theme_media::DetailThemeMedia;
pub mod playlists;
mod preparation;
pub use preparation::{
    PlaybackLimits, PlaybackOptions, PlaybackPolicy, PlaybackRequest, PlaybackSelection,
    PlaybackWarning, PreparedMedia, PreparedPlayback, VideoResolution, next_title,
};
pub mod recommendations;
pub mod search;
mod series_tracks;
pub mod title_summary;
pub mod trickplay;
pub use catalog::catalog_initial;
pub use catalog::{
    Art, ArtKind, BrowseFilters, CatalogQuery, LIBRARY_PAGE_SIZE, PAGE_SIZE, Shelf, ShelfKind,
};
pub use media::{Chapter, ExtraKind, Lyric, MediaChoice, Segment, SelectableTrack, SubtitleChoice};

// Jellyfin accepts `ApiKey` even when legacy query authentication is disabled.
const MEDIA_AUTH_QUERY: &str = "ApiKey";

/// Identity and durable per-installation storage supplied by the host.
#[derive(Clone)]
pub struct ClientConfig {
    pub device_name: String,
    pub installation_id: String,
    pub app_version: String,
    pub storage: crate::preferences::StorageRoots,
}

/// Implement with the platform credential vault. Account serialization is for the vault only.
pub trait CredentialStore {
    fn load(&self) -> Result<Option<Account>>;
    fn save(&self, account: &Account) -> Result<()>;
    fn clear(&self) -> Result<()>;
    fn profiles(&self) -> Result<Vec<Account>>;
}

#[derive(Clone, Debug, Serialize)]
pub struct AccountProfile {
    pub server: String,
    pub user: String,
    pub username: Option<String>,
    pub key: String,
}

impl AccountProfile {
    pub fn key(&self) -> String {
        self.key.clone()
    }
}

impl Account {
    /// Serialize only for secure storage. The format matches the original Windows records.
    pub fn encode_for_vault(&self) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Record<'a> {
            server: &'a str,
            device: &'a str,
            user: &'a str,
            username: Option<&'a str>,
            token: &'a str,
        }
        Ok(serde_json::to_vec(&Record {
            server: &self.server,
            device: &self.device,
            user: &self.user,
            username: self.username.as_deref(),
            token: &self.token,
        })?)
    }

    pub fn decode_from_vault(bytes: &[u8]) -> Result<Self> {
        Ok(serde_json::from_slice(bytes)?)
    }

    pub fn profile(&self) -> AccountProfile {
        self.profile_for(self.profile_address().into_owned())
    }

    /// The canonical account identity used for catalog and download ownership.
    pub fn key(&self) -> String {
        crate::preferences::account_key(&self.profile_address(), &self.user)
    }

    fn profile_address(&self) -> Cow<'_, str> {
        // Keep the address in the vault record as received so vault targets stay stable.
        // A malformed address can still be displayed or removed, but restore rejects it.
        match server_base(&self.server) {
            Ok(base) => Cow::Owned(base.into()),
            Err(_) => Cow::Borrowed(&self.server),
        }
    }

    fn profile_for(&self, server: String) -> AccountProfile {
        AccountProfile {
            key: crate::preferences::account_key(&server, &self.user),
            server,
            user: self.user.clone(),
            username: self.username.clone(),
        }
    }
}

/// Opaque credential vault record. Only the explicitly requested vault representation includes the token.
#[derive(Clone, Deserialize)]
pub struct Account {
    pub server: String,
    pub device: String,
    pub user: String,
    #[serde(default)]
    pub username: Option<String>,
    token: String,
}

#[derive(Clone)]
pub struct Server {
    base: Url,
    http: Client,
    config: ClientConfig,
    profile: Option<AccountProfile>,
    account: Option<Account>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Pairing {
    pub code: String,
    pub secret: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Page {
    pub items: Vec<Item>,
    pub total_record_count: usize,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    #[serde(skip)]
    pub origin: Option<String>,
    #[serde(skip)]
    pub copies: Vec<Item>,
    #[serde(skip)]
    pub shelf_context: Option<String>,
    #[serde(skip)]
    pub featured_reason: Option<featured::Reason>,
    #[serde(skip)]
    pub recommendation_reason: Option<recommendations::PickReason>,
    #[serde(skip)]
    pub showcase_source: Option<String>,
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(default, rename = "Type")]
    pub kind: String,
    pub playlist_item_id: Option<String>,
    pub can_download: Option<bool>,
    pub provider_ids: Option<HashMap<String, String>>,
    pub official_rating: Option<String>,
    pub community_rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub critic_rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production_locations: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_access: Option<String>,
    pub genres: Option<Vec<String>>,
    pub media_streams: Option<Vec<Stream>>,
    pub media_sources: Option<Vec<Source>>,
    pub chapters: Option<Vec<Chapter>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trickplay: Option<trickplay::Manifest>,
    pub people: Option<Vec<Person>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studios: Option<Vec<Studio>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    pub current_program: Option<Box<Item>>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub timer_id: Option<String>,
    pub series_timer_id: Option<String>,
    pub is_series: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_sports: Option<bool>,
    pub channel_number: Option<String>,
    pub local_trailer_count: Option<u32>,
    pub special_feature_count: Option<u32>,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub album_id: Option<String>,
    pub album: Option<String>,
    pub artists: Option<Vec<String>>,
    pub album_primary_image_tag: Option<String>,
    pub series_primary_image_tag: Option<String>,
    pub parent_backdrop_item_id: Option<String>,
    pub parent_backdrop_image_tags: Option<Vec<String>>,
    pub backdrop_image_tags: Option<Vec<String>>,
    pub parent_logo_item_id: Option<String>,
    pub parent_logo_image_tag: Option<String>,
    pub collection_type: Option<String>,
    pub series_name: Option<String>,
    pub parent_index_number: Option<u32>,
    pub index_number: Option<u32>,
    pub production_year: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub premiere_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_last_media_added: Option<String>,
    pub overview: Option<String>,
    pub run_time_ticks: Option<u64>,
    pub image_tags: Option<HashMap<String, String>>,
    pub user_data: Option<UserData>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub played_percentage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unplayed_item_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_played_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub likes: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    pub playback_position_ticks: Option<u64>,
    pub played: Option<bool>,
    pub is_favorite: Option<bool>,
}

impl UserData {
    pub fn thumb(&self) -> Option<bool> {
        // Some Jellyfin versions return only Rating. Likes is derived at 6.5/10.
        self.likes.or_else(|| {
            self.rating
                .filter(|r| (0.0..=10.0).contains(r))
                .map(|r| r >= 6.5)
        })
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Studio {
    pub name: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Person {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_tag: Option<String>,
    #[serde(rename = "Type")]
    pub kind: Option<String>,
}

impl Item {
    pub fn caption(&self) -> String {
        if let Some(series) = &self.series_name {
            return match (self.parent_index_number, self.index_number) {
                (Some(s), Some(e)) => format!("{series}  ·  S{s} E{e}"),
                _ => series.clone(),
            };
        }
        [
            self.production_year.map(|year| year.to_string()),
            self.run_time_ticks
                .map(|ticks| format!("{} min", ticks / 600_000_000)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  ·  ")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlaybackInfo {
    #[serde(default)]
    media_sources: Vec<Source>,
    play_session_id: Option<String>,
    error_code: Option<serde_json::Value>,
}

fn direct_play_profile() -> serde_json::Value {
    // Jellyfin evaluates the selected subtitle when deciding whether it can
    // serve the original file. A forced text track must be playable as-is.
    json!({
        "Name": "RustyFin",
        "MaxStreamingBitrate": i32::MAX,
        "MaxStaticBitrate": i32::MAX,
        "DirectPlayProfiles": [{"Type": "Video"}, {"Type": "Audio"}],
        "SubtitleProfiles": [
            {"Format": "subrip", "Method": "Embed"},
            {"Format": "srt", "Method": "Embed"},
            {"Format": "ass", "Method": "Embed"},
            {"Format": "ssa", "Method": "Embed"},
            {"Format": "webvtt", "Method": "Embed"},
            {"Format": "vtt", "Method": "Embed"},
            {"Format": "mov_text", "Method": "Embed"},
            {"Format": "srt", "Method": "External"},
            {"Format": "ass", "Method": "External"},
            {"Format": "vtt", "Method": "External"}
        ]
    })
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Source {
    #[serde(skip)]
    pub series_subtitle: bool,
    pub id: String,
    pub name: Option<String>,
    pub path: Option<String>,
    pub video_type: Option<String>,
    pub iso_type: Option<String>,
    pub size: Option<u64>,
    pub bitrate: Option<u64>,
    pub run_time_ticks: Option<u64>,
    pub supports_direct_play: bool,
    #[serde(skip_serializing)]
    open_token: Option<String>,
    #[serde(skip_serializing)]
    pub live_stream_id: Option<String>,
    pub requires_opening: bool,
    pub is_infinite_stream: bool,
    pub default_subtitle_stream_index: Option<i32>,
    pub container: Option<String>,
    pub media_streams: Option<Vec<Stream>>,
    pub default_audio_stream_index: Option<i32>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Stream {
    pub display_title: Option<String>,
    pub title: Option<String>,
    pub language: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub channels: Option<u32>,
    pub average_frame_rate: Option<f64>,
    pub real_frame_rate: Option<f64>,
    pub is_external: bool,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_hearing_impaired: bool,
    pub is_text_subtitle_stream: Option<bool>,
    pub supports_external_stream: Option<bool>,
    #[serde(rename = "Type")]
    pub kind: String,
    pub index: Option<i32>,
    pub codec: Option<String>,
    codec_tag: Option<String>,
    pub video_range_type: Option<String>,
    pub video_range: Option<String>,
    pub is_interlaced: Option<bool>,
    pub is_anamorphic: Option<bool>,
    pub is_attached_pic: bool,
    pub profile: Option<String>,
    pub level: Option<f64>,
    #[serde(rename = "BitRate", alias = "Bitrate")]
    pub bitrate: Option<u64>,
    pub bit_depth: Option<u32>,
    pub pixel_format: Option<String>,
    pub aspect_ratio: Option<String>,
    pub color_space: Option<String>,
    pub color_primaries: Option<String>,
    pub color_transfer: Option<String>,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub audio_spatial_format: Option<String>,
    pub time_base: Option<String>,
    pub dv_profile: Option<u8>,
    pub dv_bl_signal_compatibility_id: Option<u8>,
    dv_version_major: Option<u8>,
    pub rpu_present_flag: Option<i32>,
    pub el_present_flag: Option<i32>,
}

/// The selected original file and its source facts. Keep this value alive during live TV playback.
/// The renderer URLs carry credentials for byte-range requests and must stay out of logs and views.
#[derive(Clone)]
pub struct OriginalPlayback {
    pub url: Url,
    pub source: Source,
    pub session: String,
    pub item: String,
    pub resume: f64,
    pub format: String,
    pub audio_index: Option<i32>,
    pub subtitle_index: Option<i32>,
    pub subtitle_track: Option<Stream>,
    pub external_subtitle: Option<Url>,
    pub audio_only: bool,
    /// The automatic budget on a confirmed remote connection, including during Direct Play.
    pub remote_bitrate_limit: Option<NonZeroU32>,
    pub remote_connection: bool,
    pub frame_rate: Option<f64>,
    pub seekable: bool,
    pub reporter: Option<PlaybackReporter>,
    _live: Option<std::sync::Arc<live::LiveStream>>,
    _offline: Option<std::sync::Arc<std::fs::File>>,
}

/// Reports are bound to the account, edition and play session that opened the file.
#[derive(Clone)]
pub struct PlaybackReporter {
    server: Server,
    ids: (String, String, String),
    seekable: bool,
    transcoded: bool,
}

#[derive(Clone, Copy)]
pub enum PlaybackEvent {
    Started,
    Progress,
    Stopped,
}
impl PlaybackReporter {
    pub fn report(&self, event: PlaybackEvent, seconds: f64, paused: bool) -> Result<()> {
        let suffix = match event {
            PlaybackEvent::Started => "",
            PlaybackEvent::Progress => "Progress",
            PlaybackEvent::Stopped => "Stopped",
        };
        self.server.report(
            suffix,
            &self.ids,
            seconds,
            paused,
            self.seekable,
            self.transcoded,
        )
    }
}

fn server_base(address: &str) -> Result<Url> {
    let mut base = Url::parse(address.trim())
        .context("Enter a full server address, including http:// or https://.")?;
    ensure!(
        matches!(base.scheme(), "http" | "https")
            && base.host().is_some()
            && base.username().is_empty()
            && base.password().is_none()
            && base.query().is_none(),
        "Enter an HTTP or HTTPS server address with an optional base path."
    );
    // Accept the Jellyfin web client address people commonly copy from a
    // browser, including the optional reverse-proxy prefix.
    if base.path().ends_with("/web/index.html") {
        base.path_segments_mut().unwrap().pop().pop();
        base.set_fragment(None);
    } else if base.path().ends_with("/web/") && base.fragment().is_some() {
        base.path_segments_mut().unwrap().pop_if_empty().pop();
        base.set_fragment(None);
    }
    ensure!(
        base.fragment().is_none(),
        "Enter the Jellyfin server address without a URL fragment."
    );
    base.path_segments_mut().unwrap().pop_if_empty().push("");
    Ok(base)
}

impl Server {
    /// A new desktop login has its own stable device session at each address.
    /// Restored credentials continue to use the device ID issued at sign-in.
    pub fn new_for_sign_in(address: &str, config: ClientConfig) -> Result<Self> {
        let mut server = Self::new(address, config)?;
        server.config.installation_id =
            crate::preferences::account_key(server.base.as_str(), &server.config.installation_id);
        Ok(server)
    }

    pub fn new(address: &str, config: ClientConfig) -> Result<Self> {
        ensure!(
            [
                &config.device_name,
                &config.installation_id,
                &config.app_version
            ]
            .into_iter()
            .all(|v| !v.is_empty()
                && v.bytes()
                    .all(|b| (32..127).contains(&b) && b != b'"' && b != 92)),
            "Invalid Jellyfin client identity."
        );
        let base = server_base(address)?;
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if let Some(first) = attempt.previous().first()
                    && first.path().ends_with("/Users/AuthenticateByName")
                    && first.origin() != attempt.url().origin()
                {
                    // A 307 or 308 can replay the password in the request body.
                    return attempt.stop();
                }
                reqwest::redirect::Policy::limited(10).redirect(attempt)
            }))
            .build()?;
        Ok(Self {
            base,
            http,
            config,
            profile: None,
            account: None,
        })
    }

    pub fn identity(&self) -> Option<&AccountProfile> {
        self.profile.as_ref()
    }
    pub fn restore(account: Account, config: ClientConfig) -> Result<Self> {
        let mut server = Self::new(&account.server, config)?;
        server.profile = Some(account.profile_for(server.base.to_string()));
        server.account = Some(account);
        Ok(server)
    }

    fn request(&self, method: reqwest::Method, segments: &[&str]) -> RequestBuilder {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .extend(segments.iter().copied());
        let mut auth = format!(
            r#"MediaBrowser Client="RustyFin", Device="{}", DeviceId="{}", Version="{}""#,
            self.config.device_name, self.config.installation_id, self.config.app_version
        );
        if let Some(a) = &self.account {
            auth.push_str(&format!(r#", Token="{}""#, a.token));
        }
        self.http.request(method, url).header("Authorization", auth)
    }

    fn get(&self, path: &[&str]) -> RequestBuilder {
        self.request(reqwest::Method::GET, path)
    }
    fn post(&self, path: &[&str]) -> RequestBuilder {
        self.request(reqwest::Method::POST, path)
    }

    fn is_remote_connection(&self) -> bool {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Endpoint {
            is_in_network: Option<bool>,
            is_local: Option<bool>,
        }
        // Query at playback time because a saved profile can move between networks.
        // Require an explicit remote classification before applying the cap.
        read::<Endpoint>(
            self.get(&["System", "Endpoint"])
                .timeout(Duration::from_secs(3)),
        )
        .is_ok_and(|info| info.is_in_network == Some(false) && info.is_local != Some(true))
    }

    pub fn pair(&self) -> Result<Option<Pairing>> {
        let response = self
            .post(&["QuickConnect", "Initiate"])
            .send()
            .map_err(|e| e.without_url())
            .context("Could not reach Jellyfin for Quick Connect.")?;
        if matches!(response.status().as_u16(), 401 | 403 | 404 | 405 | 501) {
            return Ok(None);
        }
        read_response(response)
            .map(Some)
            .context("Quick Connect could not start. Check the server address.")
    }

    pub fn authenticate_by_name(&self, username: &str, password: &str) -> Result<Account> {
        let response = self
            .post(&["Users", "AuthenticateByName"])
            .json(&json!({ "Username": username, "Pw": password }))
            .send()
            .map_err(|e| e.without_url())
            .context("Could not reach Jellyfin to sign in.")?;
        if response.status().is_redirection() {
            return Err(failure::AccountFailure::Redirected.into());
        }
        if matches!(response.status().as_u16(), 401 | 403) {
            return Err(failure::AccountFailure::SignInDeclined.into());
        }
        self.authenticated_account(response)
    }

    pub fn claim(&self, secret: &str) -> Result<Option<Account>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Status {
            authenticated: bool,
        }
        let status: Status = read(
            self.get(&["QuickConnect", "Connect"])
                .query(&[("secret", secret)]),
        )?;
        if !status.authenticated {
            return Ok(None);
        }
        let response = self
            .post(&["Users", "AuthenticateWithQuickConnect"])
            .json(&json!({"Secret": secret}))
            .send()
            .map_err(|e| e.without_url())?;
        self.authenticated_account(response).map(Some)
    }

    fn authenticated_account(&self, response: Response) -> Result<Account> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Identity {
            id: String,
            name: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Auth {
            user: Identity,
            server_id: Option<String>,
            access_token: String,
        }
        let auth: Auth = read_response(response)?;
        let account = Account {
            server: self.base.to_string(),
            device: self.config.installation_id.clone(),
            user: auth.user.id,
            username: auth.user.name,
            token: auth.access_token,
        };
        download_accounts::bind(
            &self.config.storage.data,
            &account.profile(),
            auth.server_id.as_deref().unwrap_or_default(),
        )?;
        Ok(account)
    }

    pub(crate) fn ensure_origin(&self, item: &Item) -> Result<()> {
        let profile = self
            .identity()
            .ok_or(failure::AccountFailure::SignInRequired)?;
        if item.origin.as_ref().is_some_and(|key| key != &profile.key) {
            return Err(failure::AccountFailure::WrongProfile.into());
        }
        Ok(())
    }

    pub fn playback(&self, item: &Item, choice: &MediaChoice) -> Result<OriginalPlayback> {
        self.playback_with_selection(
            item,
            choice,
            false,
            None,
            PlaybackOptions::default(),
            PlaybackLimits::default(),
            |_| false,
        )?
        .0
        .into_original()
    }

    fn playback_with_selection(
        &self,
        item: &Item,
        choice: &MediaChoice,
        recover_saved_subtitle: bool,
        position: Option<f64>,
        options: PlaybackOptions,
        limits: PlaybackLimits,
        requires_transcode: impl FnOnce(&Source) -> bool,
    ) -> Result<(PlaybackRequest, Option<PlaybackWarning>)> {
        let policy = options.policy;
        let account = self.account.as_ref().context("Sign in before playback.")?;
        self.ensure_origin(item)?;
        let mut request = self.post(&["Items", &item.id, "PlaybackInfo"]);
        if let Some(id) = &choice.source {
            request = request.query(&[("mediaSourceId", id)]);
        }
        let info: PlaybackInfo = read(request.json(&json!({
            "UserId": account.user, "EnableDirectPlay": true, "EnableDirectStream": false,
            "EnableTranscoding": false, "MaxStreamingBitrate": i32::MAX,
            "DeviceProfile": direct_play_profile()
        })))?;
        let no_compatible_stream = info.error_code.as_ref().is_some_and(|code| {
            code.as_str() == Some("NoCompatibleStream") || code.as_u64() == Some(1)
        });
        ensure!(
            info.error_code.is_none() || no_compatible_stream,
            "Jellyfin refused playback for this title."
        );
        if no_compatible_stream {
            ensure!(
                policy != PlaybackPolicy::DirectPlayOnly
                    && !matches!(item.kind.as_str(), "TvChannel" | "Audio"),
                "Jellyfin does not allow Direct Play for this source."
            );
        }
        // A server can decline the original without including stream metadata in PlaybackInfo.
        // Recover the edition from this account's catalog only after an explicit compatibility denial.
        let refreshed;
        let sources = if no_compatible_stream && info.media_sources.is_empty() {
            if let Some(sources) = item.media_sources.as_deref().filter(|s| !s.is_empty()) {
                sources
            } else {
                refreshed = self.item(&item.id)?;
                refreshed.media_sources.as_deref().unwrap_or_default()
            }
        } else {
            &info.media_sources
        };
        let source = match &choice.source {
            Some(id) => sources
                .iter()
                .find(|s| &s.id == id)
                .context("The selected version is no longer available. Choose another version.")?,
            None => sources
                .iter()
                .find(|s| s.supports_direct_play)
                .or_else(|| sources.first())
                .context("Jellyfin supplied no media sources.")?,
        };
        let finite_video = !source.requires_opening
            && !source.is_infinite_stream
            && !matches!(item.kind.as_str(), "TvChannel" | "Audio");
        let use_limits = finite_video && policy != PlaybackPolicy::DirectPlayOnly;
        let resolution_limit = limits
            .display
            .filter(|limit| use_limits && limit.exceeded_by(source));
        let adaptive = matches!(policy, PlaybackPolicy::AdaptRemote(_));
        let remote_connection = use_limits
            && (limits.detect_remote || limits.remote_bitrate.is_some() || adaptive)
            && self.is_remote_connection();
        ensure!(
            !adaptive || remote_connection,
            "This Jellyfin connection is no longer confirmed remote."
        );
        let remote_bitrate_limit = limits.remote_bitrate.filter(|_| remote_connection);
        let exceeds_remote_bitrate = remote_bitrate_limit.is_some_and(|limit| {
            // An unknown source rate still has to respect the explicit remote budget.
            source
                .estimated_bitrate()
                .is_none_or(|rate| rate > u64::from(limit.get()))
        });
        let manual_limit = policy.bitrate_limit();
        let reason = if adaptive {
            Some(TranscodeReason::RemoteBuffering)
        } else if exceeds_remote_bitrate
            && remote_bitrate_limit
                .is_some_and(|remote| manual_limit.is_none_or(|manual| remote <= manual))
        {
            Some(TranscodeReason::RemoteBitrate)
        } else if manual_limit.is_some() {
            Some(TranscodeReason::SelectedBitrate)
        } else if resolution_limit.is_some() {
            Some(TranscodeReason::DisplayResolution)
        } else if no_compatible_stream
            || (policy == PlaybackPolicy::PreferOriginal
                && !source.requires_opening
                && !source.supports_direct_play)
        {
            Some(TranscodeReason::DirectPlayUnavailable)
        } else if policy.requires_transcode()
            || (policy == PlaybackPolicy::PreferOriginal
                && finite_video
                && requires_transcode(source))
        {
            Some(TranscodeReason::DeviceCompatibility)
        } else {
            None
        };
        let (mut source, lease) = if source.requires_opening && reason.is_none() {
            self.open_tuner(
                item,
                source,
                info.play_session_id
                    .as_deref()
                    .context("Jellyfin did not open a playback session.")?,
            )?
        } else {
            (source.clone(), None)
        };
        if item.showcase_source.as_deref() == Some(&source.id) {
            ensure!(
                source.uhd_disc(),
                "This edition no longer reports a qualifying UHD Blu-ray source. Refresh Discover or choose another edition in Details."
            );
        }
        ensure!(
            reason.is_some() || source.supports_direct_play,
            "Jellyfin does not allow Direct Play for this source."
        );
        self.apply_series_defaults(item, &mut source)?;
        let streams = source.media_streams.as_deref().unwrap_or_default();
        let music = matches!(item.kind.as_str(), "Audio" | "TvChannel")
            && streams.iter().any(|s| s.kind == "Audio")
            && !streams.iter().any(|s| s.kind == "Video");
        let audio = source.selected_audio(choice.audio)?;
        let sub_index = choice
            .subtitle
            .or(source.default_subtitle_stream_index)
            .unwrap_or(-1);
        let mut subtitle = source.subtitle_track(sub_index);
        let warning = if choice.subtitle.is_some_and(|i| i >= 0) && subtitle.is_none() {
            ensure!(
                recover_saved_subtitle,
                "The selected subtitle track is unavailable."
            );
            subtitle = source
                .default_subtitle_stream_index
                .and_then(|i| source.subtitle_track(i));
            Some(PlaybackWarning::SavedSubtitleUnavailable)
        } else {
            None
        };
        let resume =
            position.unwrap_or_else(|| crate::timeline::seconds_from_ticks(item.position()));
        let seekable = !source.is_infinite_stream && item.kind != "TvChannel";
        if let Some(reason) = reason {
            ensure!(
                seekable && !source.requires_opening && item.kind != "Audio" && !music,
                "This source cannot use Jellyfin SDR playback."
            );
            let audio_index = audio.and_then(|s| s.index);
            let subtitle = subtitle.cloned();
            let effective_limit = policy
                .bitrate_limit()
                .into_iter()
                .chain(remote_bitrate_limit)
                .min();
            let mut request = self.negotiate_server_sdr(
                &item.id,
                source,
                audio_index,
                subtitle,
                resume,
                PlaybackOptions {
                    policy: effective_limit.map_or(policy, PlaybackPolicy::RequireCappedServerSdr),
                    ..options
                },
                resolution_limit,
            )?;
            request.remote_bitrate_limit = remote_bitrate_limit;
            request.remote_connection = remote_connection;
            request.reason = reason;
            return Ok((PlaybackRequest::ServerSdr(request), warning));
        }
        let session = info
            .play_session_id
            .filter(|id| !id.is_empty())
            .context("Jellyfin did not open a playback session.")?;
        let container = source
            .container
            .as_deref()
            .and_then(|s| s.split(',').next())
            .filter(|s| !s.is_empty())
            .context("Missing container")?;
        let mut url = self.base.clone();
        url.path_segments_mut().unwrap().pop_if_empty().extend([
            if item.kind == "Audio" {
                "Audio"
            } else {
                "Videos"
            },
            &item.id,
            &format!("stream.{container}"),
        ]);
        // Players open their own byte-range connections to this authenticated original-file URL.
        url.query_pairs_mut().extend_pairs([
            ("static", "true"),
            ("mediaSourceId", &source.id),
            ("playSessionId", &session),
            ("deviceId", &self.config.installation_id),
            (MEDIA_AUTH_QUERY, &account.token),
        ]);
        if let Some(id) = &source.live_stream_id {
            url.query_pairs_mut().append_pair("liveStreamId", id);
        }
        let external_subtitle = match subtitle {
            Some(s) if s.is_external && !s.bitmap_subtitle() => {
                Some(self.subtitle_url(&item.id, &source.id, s)?)
            }
            _ => None,
        };
        let format = format!(
            "{} · {}",
            container.to_ascii_uppercase(),
            audio
                .and_then(|s| s.codec.as_deref())
                .unwrap_or("no audio")
                .to_ascii_uppercase()
        );
        let request = OriginalPlayback {
            url,
            frame_rate: source.frame_rate(),
            seekable,
            session: session.clone(),
            item: item.id.clone(),
            audio_only: music,
            remote_bitrate_limit,
            remote_connection,
            reporter: Some(PlaybackReporter {
                server: self.clone(),
                ids: (item.id.clone(), source.id.clone(), session),
                seekable,
                transcoded: false,
            }),
            _live: lease,
            _offline: None,
            format,
            audio_index: audio.and_then(|s| s.index),
            subtitle_index: subtitle.and_then(|s| s.index),
            subtitle_track: subtitle.cloned(),
            source,
            external_subtitle,
            resume,
        };
        Ok((PlaybackRequest::Original(request), warning))
    }

    fn report(
        &self,
        event: &str,
        ids: &(String, String, String),
        position: f64,
        paused: bool,
        seekable: bool,
        transcoded: bool,
    ) -> Result<()> {
        let mut path = vec!["Sessions", "Playing"];
        if !event.is_empty() {
            path.push(event);
        }
        self.post(&path).json(&json!({ "ItemId": ids.0, "MediaSourceId": ids.1, "PlaySessionId": ids.2,
            "PositionTicks": crate::timeline::ticks_from_seconds(position), "IsPaused": paused,
            "PlayMethod": if transcoded { "Transcode" } else { "DirectPlay" }, "CanSeek": seekable }))
            .send().and_then(|r| r.error_for_status()).map_err(|e| e.without_url())?;
        Ok(())
    }
}

fn read<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    read_response(request.send().map_err(|e| e.without_url())?)
}

fn read_response<T: DeserializeOwned>(response: Response) -> Result<T> {
    let response = response.error_for_status().map_err(|e| e.without_url())?;
    Ok(response.json().map_err(|e| e.without_url())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn remote_web_client_addresses_keep_the_reverse_proxy_path() -> Result<()> {
        for address in [
            "https://media.example/jellyfin",
            "https://media.example/jellyfin/web/index.html#!/home.html",
            "https://media.example/jellyfin/web/#/home.html",
        ] {
            let server = Server::new(address, test_config())?;
            assert_eq!(server.base.as_str(), "https://media.example/jellyfin/");
        }
        for address in [
            "https://name@media.example/jellyfin/web/index.html",
            "https://media.example/web/index.html?token=secret",
            "https://media.example/jellyfin#arbitrary",
        ] {
            assert!(Server::new(address, test_config()).is_err());
        }
        Ok(())
    }

    #[test]
    fn disabled_quick_connect_falls_back_to_password_authentication() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/jellyfin/", listener.local_addr().unwrap());
        let server = Server::new(&base, test_config()).unwrap();
        let fake_api = std::thread::spawn(move || {
            let password_endpoint = "/jellyfin/Users/AuthenticateByName";
            let account = r#"{"User":{"Id":"user-id","Name":"Viewer"},"AccessToken":"token"}"#;
            for (endpoint, status, reply, password) in [
                (
                    "/jellyfin/QuickConnect/Initiate",
                    "401 Unauthorized",
                    "",
                    None,
                ),
                (password_endpoint, "401 Unauthorized", "", Some("incorrect")),
                (password_endpoint, "200 OK", account, Some("")),
                (
                    password_endpoint,
                    "307 Temporary Redirect",
                    "",
                    Some("another"),
                ),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
                }
                assert!(headers.starts_with(&format!("POST {endpoint} HTTP/")));
                assert!(headers.contains(r#"DeviceId="test-device""#));
                if let Some(password) = password {
                    let length = headers
                        .lines()
                        .filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .unwrap()
                        .1
                        .trim()
                        .parse()
                        .unwrap();
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    assert_eq!(
                        serde_json::from_slice::<Value>(&body).unwrap(),
                        json!({"Username": "Viewer", "Pw": password})
                    );
                }
                let redirect = if status.starts_with("307") {
                    "Location: http://127.0.0.1:1/other\r\n"
                } else {
                    ""
                };
                write!(socket, "HTTP/1.1 {status}\r\n{redirect}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            }
        });
        assert!(server.pair().unwrap().is_none());
        let denied = server
            .authenticate_by_name("Viewer", "incorrect")
            .err()
            .unwrap();
        assert!(denied.to_string().contains("declined sign-in"));
        let account = server.authenticate_by_name("Viewer", "").unwrap();
        assert_eq!(account.user, "user-id");
        assert_eq!(account.username.as_deref(), Some("Viewer"));
        assert_eq!(account.server, base);
        assert_eq!(account.device, "test-device");
        assert_eq!(account.token, "token");
        let redirected = server
            .authenticate_by_name("Viewer", "another")
            .err()
            .unwrap();
        assert!(redirected.to_string().contains("redirected"));
        fake_api.join().unwrap();
    }

    #[test]
    fn dolby_with_incompatible_audio_requests_only_the_original_file() {
        exercise_direct_play(false, false);
    }
    #[test]
    fn alternate_version_uses_its_own_tracks_and_engine() {
        exercise_direct_play(true, false);
    }
    #[test]
    fn audio_choice_precedes_server_default_then_file_default() {
        let mut source: Source = serde_json::from_value(json!({"MediaStreams":[
            {"Type":"Audio","Index":1},
            {"Type":"Audio","Index":2,"IsDefault":true,"IsExternal":true},
            {"Type":"Audio","Index":3,"IsDefault":true},
            {"Type":"Audio","Index":4}
        ]}))
        .unwrap();
        let selected = |s: &Source, choice| s.selected_audio(choice).unwrap().unwrap().index;
        assert_eq!(selected(&source, None), Some(3));
        source.default_audio_stream_index = Some(4);
        assert_eq!(selected(&source, None), Some(4));
        assert_eq!(selected(&source, Some(1)), Some(1));
        assert!(source.selected_audio(Some(2)).is_err());
    }
    #[test]
    fn mel_compatibility_requests_the_original_file_and_selected_audio() {
        exercise_direct_play(false, true);
    }
    fn exercise_direct_play(alternate: bool, mel: bool) {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/jellyfin/", listener.local_addr().unwrap());
        let api = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let path = if alternate {
                "POST /jellyfin/Items/episode/PlaybackInfo?mediaSourceId=other "
            } else {
                "POST /jellyfin/Items/episode/PlaybackInfo "
            };
            assert!(line.starts_with(path));
            let mut length = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line.trim().is_empty() {
                    break;
                }
                if let Some((key, value)) = line.split_once(':')
                    && key.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut data = vec![0; length];
            reader.read_exact(&mut data).unwrap();
            let body: Value = serde_json::from_slice(&data).unwrap();
            assert_eq!(body["EnableDirectPlay"], true);
            assert_eq!(body["EnableTranscoding"], false);
            assert_eq!(body["EnableDirectStream"], false);
            let can_embed_subrip = body["DeviceProfile"]["SubtitleProfiles"]
                .as_array()
                .is_some_and(|profiles| {
                    profiles.contains(&json!({"Format":"subrip","Method":"Embed"}))
                });
            let profile = if mel { 7 } else { 5 };
            let response=json!({"PlaySessionId":"session","MediaSources":[{"Id":"source","Container":"mkv",
                "SupportsDirectPlay":can_embed_subrip,"DefaultAudioStreamIndex":2,"DefaultSubtitleStreamIndex":3,"MediaStreams":[
                    {"Type":"Video","Codec":"hevc","DvProfile":profile},{"Type":"Audio","Codec":"aac","Index":1},
                    {"Type":"Audio","Codec":"eac3","Index":2},
                    {"Type":"Subtitle","Codec":"subrip","Index":3,"IsForced":true,"IsTextSubtitleStream":true}]},
                {"Id":"other","Container":"mp4","SupportsDirectPlay":true,"MediaStreams":[
                    {"Type":"Video","VideoRangeType":"SDR","Codec":"h264"},{"Type":"Audio","Codec":"aac","Index":3},
                    {"Type":"Subtitle","Codec":"srt","Index":4,"IsTextSubtitleStream":true}]}]}).to_string();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
        });
        let server = Server::restore(
            Account {
                server: base,
                device: "test".into(),
                user: "test".into(),
                username: None,
                token: "test".into(),
            },
            test_config(),
        )
        .unwrap();
        let item = serde_json::from_value(json!({"Id":"episode","Name":"Test"})).unwrap();
        let choice = if alternate {
            MediaChoice {
                source: Some("other".into()),
                audio: Some(3),
                subtitle: Some(4),
            }
        } else {
            MediaChoice::default()
        };
        let request = server.playback(&item, &choice).unwrap();
        api.join().unwrap();
        if alternate {
            assert_eq!(
                request.source.media_streams.as_ref().unwrap()[0]
                    .codec
                    .as_deref(),
                Some("h264")
            );
            assert_eq!(request.source.id, "other");
            assert_eq!(request.audio_index, Some(3));
            assert_eq!(request.subtitle_index, Some(4));
            assert_eq!(request.url.path(), "/jellyfin/Videos/episode/stream.mp4");
            return;
        }
        assert_eq!(request.url.path(), "/jellyfin/Videos/episode/stream.mkv");
        assert!(
            request
                .url
                .query_pairs()
                .any(|(name, value)| name == "static" && value == "true")
        );
        assert_eq!(request.audio_index, Some(2));
        assert_eq!(request.subtitle_index, Some(3));
        assert!(request.external_subtitle.is_none());
        assert_eq!(
            request.source.media_streams.unwrap()[0].dv_profile,
            Some(if mel { 7 } else { 5 })
        );
    }
}

#[cfg(test)]
fn test_config() -> ClientConfig {
    ClientConfig {
        device_name: "Fixture".into(),
        installation_id: "test-device".into(),
        app_version: "1".into(),
        storage: crate::preferences::StorageRoots {
            data: std::env::temp_dir(),
            cache: std::env::temp_dir(),
        },
    }
}
