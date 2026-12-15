use crate::jellyfin::{Item, ShelfKind};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

mod home_edits;
pub use home_edits::{FeaturedFeedback, HomeEdit};

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Channels {
    #[default]
    System,
    Stereo,
    Surround,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScalingQuality {
    #[default]
    Standard,
    High,
    UltraHigh,
}

impl ScalingQuality {
    pub const ALL: [Self; 3] = [Self::Standard, Self::High, Self::UltraHigh];

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::High => "High",
            Self::UltraHigh => "Ultra High",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Standard => "Use mpv’s default scaling filters.",
            Self::High => "Sharper upscaling with anti-ringing to limit halos around edges.",
            Self::UltraHigh => {
                "A wider, sharper upscale filter with dedicated chroma and downscaling filters. Uses more GPU time when scaling."
            }
        }
    }

    /// Only override spatial filters. Output depth is negotiated separately for every preset.
    pub fn overrides(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Standard => &[],
            Self::High => &[("scale", "ewa_lanczossharp"), ("scale-antiring", "0.6")],
            Self::UltraHigh => &[
                ("scale", "ewa_lanczos4sharpest"),
                ("scale-antiring", "0.8"),
                ("cscale", "ewa_lanczos"),
                ("cscale-antiring", "0.6"),
                ("dscale", "spline36"),
            ],
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shader {
    #[default]
    Off,
    Sharpen,
    Soften,
    ArtCnn16,
    ArtCnn32,
    ArtCnn16Ds,
    Fsrcnnx8,
    Fsrcnnx16,
    RavuLite,
    RavuZoom,
    Nnedi3,
    SsimSuperRes,
    RtxVsr,
    Anime4k,
    Custom(PathBuf),
}

impl Shader {
    pub const PRESETS: &[Self] = &[
        Self::Off,
        Self::Fsrcnnx8,
        Self::Fsrcnnx16,
        Self::RavuLite,
        Self::RavuZoom,
        Self::Nnedi3,
        Self::SsimSuperRes,
        Self::ArtCnn16,
        Self::ArtCnn32,
        Self::ArtCnn16Ds,
        Self::Anime4k,
        Self::Sharpen,
        Self::Soften,
    ];

    pub fn label(&self) -> &str {
        match self {
            Self::Off => "Off",
            Self::Sharpen => "Sharpen",
            Self::Soften => "Soften",
            Self::ArtCnn16 => "ArtCNN C4F16",
            Self::ArtCnn32 => "ArtCNN C4F32",
            Self::ArtCnn16Ds => "ArtCNN C4F16 DS",
            Self::Fsrcnnx8 => "FSRCNNX 8",
            Self::Fsrcnnx16 => "FSRCNNX 16",
            Self::RavuLite => "RAVU Lite AR",
            Self::RavuZoom => "RAVU Zoom AR r3",
            Self::Nnedi3 => "NNEDI3",
            Self::SsimSuperRes => "SSimSuperRes",
            Self::RtxVsr => "RTX Video Super Resolution",
            Self::Anime4k => "Anime4K ×2",
            Self::Custom(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Custom shader"),
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Off => "Use the scaling preset from Playback settings",
            Self::Sharpen | Self::Soften => "All output sizes",
            Self::Fsrcnnx8 => "Live action · Balanced",
            Self::Fsrcnnx16 => "Live action · Higher GPU cost",
            Self::RavuLite => "Live action · Anti-ringing",
            Self::RavuZoom => "Live action · Fractional scaling",
            Self::Nnedi3 => "Edge-directed · 64 neurons",
            Self::SsimSuperRes => "Sharpen and reduce ringing",
            Self::RtxVsr => "NVIDIA video processing",
            Self::ArtCnn16 => "Animation · Balanced",
            Self::ArtCnn32 => "Animation · Higher GPU cost",
            Self::ArtCnn16Ds => "Denoise and sharpen",
            Self::Anime4k => "Animation · CNN upscaling",
            Self::Custom(_) => "Custom file",
        }
    }

    pub fn disabled_reason(&self) -> Option<&'static str> {
        match self {
            Self::ArtCnn32 if !cfg!(any(windows, target_os = "linux")) => {
                Some("The packed C4F32 preset is available on Windows and Linux desktops.")
            }
            _ => None,
        }
    }

    pub fn asset(&self) -> Option<&'static str> {
        Some(match self {
            Self::Off | Self::RtxVsr | Self::Custom(_) => return None,
            Self::Sharpen => "sharpen.glsl",
            Self::Soften => "soften.glsl",
            Self::ArtCnn16 => "ArtCNN_C4F16.glsl",
            Self::ArtCnn32 => "ArtCNN_C4F32_Packed.glsl",
            Self::ArtCnn16Ds => "ArtCNN_C4F16_DS.glsl",
            Self::Fsrcnnx8 => "FSRCNNX_x2_8-0-4-1.glsl",
            Self::Fsrcnnx16 => "FSRCNNX_x2_16-0-4-1.glsl",
            Self::RavuLite => "ravu-lite-ar-r3.hook",
            Self::RavuZoom => "ravu-zoom-ar-r3.hook",
            Self::Nnedi3 => "nnedi3-nns64-win8x4.hook",
            Self::SsimSuperRes => "SSimSuperRes.glsl",
            Self::Anime4k => "Anime4K_Upscale_CNN_x2_M.glsl",
        })
    }
}
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum SubtitleStyle {
    #[default]
    Authored,
    WhiteOutline,
    YellowOutline,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MpvSettings {
    pub scaling: ScalingQuality,
    pub channels: Channels,
    pub normalize: bool,
    pub center: bool,
    pub shader: Shader,
    pub rtx_video_hdr: bool,
    pub custom_shaders: Vec<PathBuf>,
    pub subtitle: SubtitleStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GalleryMode {
    #[default]
    Off,
    Artwork,
    ArtworkThenBlack,
}

/// Independent desktop effects. Existing profiles keep their static artwork.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtworkEffect {
    #[default]
    Off,
    Subtle,
    Vivid,
    Bold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundLight {
    #[default]
    Waterline,
    Aurora,
    Beacon,
    Eclipse,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundMotion {
    Still,
    #[default]
    Slow,
    Normal,
    Fast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearancePreferences {
    pub background_light: BackgroundLight,
    pub background_intensity: ArtworkEffect,
    pub background_motion: BackgroundMotion,
    /// Blur radius in logical pixels behind the desktop Settings overlay.
    pub settings_blur: u8,
    pub adaptive_light: ArtworkEffect,
    pub live_backdrops: ArtworkEffect,
    pub oled_surfaces: bool,
    pub show_technical_badges: bool,
    pub collection_spotlight: bool,
    pub poster_gallery: bool,
    pub show_rating_badges: bool,
    pub ambient_shelf_lighting: bool,
    pub show_title_logos: bool,
    pub hide_unwatched_previews: bool,
    pub reduce_motion: bool,
    pub blur_player_dock: bool,
    pub artwork_accent_colours: bool,
    pub artwork_glass_navigation: bool,
    pub gallery_mode: GalleryMode,
}

impl Default for AppearancePreferences {
    fn default() -> Self {
        Self {
            background_light: BackgroundLight::default(),
            background_intensity: ArtworkEffect::Vivid,
            background_motion: BackgroundMotion::default(),
            settings_blur: 7,
            adaptive_light: ArtworkEffect::Off,
            live_backdrops: ArtworkEffect::Off,
            oled_surfaces: false,
            show_technical_badges: true,
            collection_spotlight: false,
            poster_gallery: false,
            show_rating_badges: true,
            ambient_shelf_lighting: true,
            show_title_logos: true,
            hide_unwatched_previews: false,
            reduce_motion: false,
            blur_player_dock: true,
            artwork_accent_colours: false,
            artwork_glass_navigation: false,
            gallery_mode: GalleryMode::Off,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub appearance: AppearancePreferences,
    pub saved_views: std::collections::BTreeMap<String, crate::jellyfin::CatalogQuery>,
    pub audio_endpoint: Option<String>,
    pub fullscreen_display: Option<String>,
    pub poster_size: PosterSize,
    pub detail_theme_songs: bool,
    pub detail_theme_backdrops: bool,
    pub autoplay: bool,
    pub resume_rewind: crate::session::ResumeRewind,
    pub mpv: MpvSettings,
    pub auto_skip: bool,
    pub all_servers: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discord_app: Option<String>,
    pub rotate: bool,
    pub match_refresh: bool,
    pub performance_overlay: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anime_sync: bool,
    pub subtitle_size: u32,
    pub passthrough: bool,
    pub windows_dolby: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub transcode_av1: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub transcode_hevc: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub transcode_above_display: bool,
    /// Automatic limit in bits per second for remote video playback.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_streaming_bitrate: Option<std::num::NonZeroU32>,
    pub transcode_codec: crate::jellyfin::TranscodeCodec,
    pub download_transcode_codec: crate::jellyfin::TranscodeCodec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_destination: Option<PathBuf>,
    /// None reads ahead to the end of a finite title.
    #[serde(alias = "windows_buffer_seconds")]
    pub playback_buffer_seconds: Option<u32>,
    pub mel_to_81: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub dismissed_controller_guides: std::collections::BTreeSet<String>,
    pub shortcuts: std::collections::BTreeMap<String, String>,
    pub home: HomePreferences,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            appearance: Default::default(),
            saved_views: Default::default(),
            audio_endpoint: None,
            fullscreen_display: None,
            poster_size: PosterSize::default(),
            detail_theme_songs: false,
            detail_theme_backdrops: false,
            mpv: Default::default(),
            auto_skip: false,
            all_servers: false,
            discord_app: None,
            autoplay: true,
            resume_rewind: Default::default(),
            rotate: true,
            match_refresh: false,
            performance_overlay: false,
            anime_sync: false,
            subtitle_size: 36,
            passthrough: true,
            windows_dolby: true,
            transcode_av1: false,
            transcode_hevc: false,
            transcode_above_display: false,
            remote_streaming_bitrate: None,
            transcode_codec: Default::default(),
            download_transcode_codec: crate::jellyfin::offline::DownloadQuality::DEFAULT_CODEC,
            download_destination: None,
            playback_buffer_seconds: Some(DEFAULT_BUFFER_SECONDS),
            mel_to_81: true,
            dismissed_controller_guides: Default::default(),
            shortcuts: Default::default(),
            home: Default::default(),
        }
    }
}

pub const DEFAULT_BUFFER_SECONDS: u32 = 10;
pub const MAX_BUFFER_SECONDS: u32 = 180;
pub const BUFFER_CHOICES: [Option<u32>; 7] = [
    Some(3),
    Some(DEFAULT_BUFFER_SECONDS),
    Some(30),
    Some(60),
    Some(120),
    Some(MAX_BUFFER_SECONDS),
    None,
];

impl Preferences {
    pub fn playback_buffer(&self, live: bool) -> Option<u32> {
        self.playback_buffer_seconds
            .map(|seconds| seconds.clamp(1, MAX_BUFFER_SECONDS))
            .or_else(|| live.then_some(MAX_BUFFER_SECONDS))
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HomePreferences {
    pub recommendations: RecommendationMode,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    prefer_additions_on_return: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    jellyfin_because_visible: Option<bool>,
    pub layout: HomeLayout,
    pub dismissed: Vec<DismissedTitle>,
    pub featured: FeaturedPreferences,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecommendationMode {
    #[default]
    Personalised,
    PersonalAdditions,
    Jellyfin,
}

impl HomePreferences {
    pub fn use_rustyfin(&self) -> bool {
        self.recommendations != RecommendationMode::Jellyfin
    }

    pub fn set_use_rustyfin(&mut self, enabled: bool) {
        if enabled == self.use_rustyfin() {
            return;
        }
        self.recommendations = if enabled {
            if self.prefer_additions_on_return {
                RecommendationMode::PersonalAdditions
            } else {
                RecommendationMode::Personalised
            }
        } else {
            self.prefer_additions_on_return =
                self.recommendations == RecommendationMode::PersonalAdditions;
            self.jellyfin_because_visible.get_or_insert(true);
            RecommendationMode::Jellyfin
        };
    }

    pub fn shelf_visible(&self, kind: ShelfKind) -> bool {
        if !self.use_rustyfin() && kind.ranked() {
            return kind == ShelfKind::BecauseYouWatched
                && self
                    .jellyfin_because_visible
                    .unwrap_or_else(|| self.layout.visible(kind));
        }
        self.layout.visible(kind)
    }

    pub fn toggle_shelf(&mut self, kind: ShelfKind) {
        if !self.use_rustyfin() && kind == ShelfKind::BecauseYouWatched {
            self.jellyfin_because_visible = Some(!self.shelf_visible(kind));
        } else {
            self.layout.toggle(kind);
        }
    }

    pub fn reset_layout(&mut self) {
        self.layout = HomeLayout::default();
        self.jellyfin_because_visible = Some(true);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FeaturedMode {
    ForYou,
    RecentlyAdded,
    CurrentMix,
}

fn read_featured_modes<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeSet<FeaturedMode>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Multiple(BTreeSet<FeaturedMode>),
        Single(FeaturedMode),
    }
    Ok(match Saved::deserialize(deserializer)? {
        Saved::Multiple(modes) => modes,
        Saved::Single(mode) => [mode].into(),
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeaturedMedia {
    #[default]
    All,
    Movies,
    Shows,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeaturedBackground {
    #[default]
    OledBlack,
    ArtworkHalo,
    ArtworkWash,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtworkColourIntensity {
    #[default]
    Subtle,
    Vivid,
    Bold,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FeaturedPreferences {
    #[serde(alias = "mode", deserialize_with = "read_featured_modes")]
    pub modes: BTreeSet<FeaturedMode>,
    pub media: FeaturedMedia,
    pub background: FeaturedBackground,
    pub colour_intensity: ArtworkColourIntensity,
    pub include_continue: bool,
    pub prefer_disc: bool,
    pub genres: Vec<String>,
    pub hidden: Vec<DismissedTitle>,
    pub more_like: Vec<DismissedTitle>,
}

impl Default for FeaturedPreferences {
    fn default() -> Self {
        Self {
            modes: [FeaturedMode::CurrentMix].into(),
            media: FeaturedMedia::All,
            background: FeaturedBackground::default(),
            colour_intensity: ArtworkColourIntensity::default(),
            include_continue: true,
            prefer_disc: false,
            genres: Vec::new(),
            hidden: Vec::new(),
            more_like: Vec::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeLayout {
    pub shelves: Vec<ShelfKind>,
    pub hidden: Vec<ShelfKind>,
    pub enabled_discovery: Vec<ShelfKind>,
    pub live_sport_only: bool,
    pub pin_favourites: bool,
    pub pinned_libraries: Vec<String>,
}

impl Default for HomeLayout {
    fn default() -> Self {
        Self {
            shelves: ShelfKind::ALL.to_vec(),
            hidden: Vec::new(),
            enabled_discovery: Vec::new(),
            live_sport_only: false,
            pin_favourites: false,
            pinned_libraries: Vec::new(),
        }
    }
}

impl HomeLayout {
    pub fn visible(&self, kind: ShelfKind) -> bool {
        if kind.optional() {
            self.enabled_discovery.contains(&kind)
        } else {
            !self.hidden.contains(&kind)
        }
    }

    pub fn toggle(&mut self, kind: ShelfKind) {
        let list = if kind.optional() {
            &mut self.enabled_discovery
        } else {
            &mut self.hidden
        };
        if list.contains(&kind) {
            list.retain(|&k| k != kind);
        } else {
            list.push(kind);
        }
    }

    pub fn shelf_order(&self) -> Vec<ShelfKind> {
        let mut shelves = Vec::with_capacity(ShelfKind::ALL.len());
        for kind in self.shelves.iter().copied().chain(ShelfKind::ALL) {
            if !shelves.contains(&kind) {
                shelves.push(kind);
            }
        }
        shelves
    }

    pub fn move_shelf_to(&mut self, kind: ShelfKind, target: ShelfKind) {
        let mut order = self.shelf_order();
        if kind != target
            && let (Some(from), Some(to)) = (
                order.iter().position(|&k| k == kind),
                order.iter().position(|&k| k == target),
            )
        {
            order.remove(from);
            order.insert(to, kind);
            self.shelves = order;
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DismissedTitle {
    pub name: String,
    pub copies: Vec<ResumeKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeKey {
    pub account: String,
    pub title: String,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PosterSize {
    Small,
    #[default]
    Medium,
    Large,
}
#[derive(Clone, Debug)]
pub struct StorageRoots {
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl StorageRoots {
    pub fn account_path(&self, server: &str, user: &str) -> PathBuf {
        self.data.join(account_key(server, user))
    }

    pub fn artwork_cache_path(&self) -> PathBuf {
        self.cache.join("artwork-cache-v1")
    }
}
pub(crate) fn account_key(server: &str, user: &str) -> String {
    item_key(&format!("{server}\0{user}"))
}

pub fn item_key(id: &str) -> String {
    format!("{:x}", Sha256::digest(id.as_bytes()))
}
pub fn item_path(folder: &Path, id: &str) -> PathBuf {
    folder
        .join("tracks")
        .join(format!("{:x}.json", Sha256::digest(id.as_bytes())))
}
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, |out| {
        serde_json::to_writer(out, value).map_err(Into::into)
    })
}

fn write_atomic(path: &Path, write: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let parent = path.parent().context("Invalid preferences location.")?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut())?;
    temp.flush()?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod buffer_tests {
    use super::*;

    #[test]
    fn controller_notice_dismissals_survive_a_profile_round_trip() {
        let mut prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert!(prefs.dismissed_controller_guides.is_empty());
        prefs.dismissed_controller_guides.insert("DualSense".into());
        let saved = serde_json::to_value(prefs).unwrap();
        let restored: Preferences = serde_json::from_value(saved).unwrap();
        assert!(restored.dismissed_controller_guides.contains("DualSense"));
        assert!(!restored.dismissed_controller_guides.contains("Xbox"));
    }

    #[test]
    fn migrates_windows_target_and_keeps_until_end_across_restarts() {
        let legacy: Preferences = serde_json::from_str(r#"{"windows_buffer_seconds":30}"#).unwrap();
        assert_eq!(legacy.playback_buffer(false), Some(30));
        let default: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(default.playback_buffer(false), Some(DEFAULT_BUFFER_SECONDS));
        let full = Preferences {
            playback_buffer_seconds: None,
            ..default
        };
        let saved = serde_json::to_value(full).unwrap();
        let restored: Preferences = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.playback_buffer(false), None);
        assert_eq!(restored.playback_buffer(true), Some(MAX_BUFFER_SECONDS));
    }
}

impl Preferences {
    pub fn binding(&self, id: &str, default: &str) -> String {
        self.shortcuts
            .get(id)
            .cloned()
            .unwrap_or_else(|| default.to_owned())
    }
}

const MAX_SETTINGS_BYTES: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Backup<T> {
    version: u8,
    preferences: T,
}

impl Preferences {
    pub fn validate_portable(&self) -> Result<()> {
        anyhow::ensure!(
            (16..=72).contains(&self.subtitle_size),
            "Subtitle size must be between 16 and 72."
        );
        Ok(())
    }

    /// Retain portable preferences and omit local endpoint names and file paths.
    pub fn portable_copy(&self) -> Self {
        let mut settings = self.clone();
        settings.discord_app = None;
        settings.anime_sync = false;
        settings.download_destination = None;
        settings.audio_endpoint = None;
        settings.fullscreen_display = None;
        settings.mpv.custom_shaders.clear();
        if matches!(settings.mpv.shader, Shader::Custom(_)) {
            settings.mpv.shader = Shader::Off;
        }
        settings
    }

    /// Merge device settings after decoding a portable backup.
    pub fn restore_device_settings(&mut self, current: &Self) {
        self.discord_app.clone_from(&current.discord_app);
        self.anime_sync = current.anime_sync;
        self.download_destination
            .clone_from(&current.download_destination);
        self.audio_endpoint.clone_from(&current.audio_endpoint);
        self.fullscreen_display
            .clone_from(&current.fullscreen_display);
        self.mpv
            .custom_shaders
            .clone_from(&current.mpv.custom_shaders);
    }

    fn backup(&self) -> Result<Backup<Self>> {
        self.validate_portable()?;
        Ok(Backup {
            version: 1,
            preferences: self.portable_copy(),
        })
    }

    /// Encode a version 1 settings backup for a platform's file picker or share sheet.
    pub fn encode_backup(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(&self.backup()?)?;
        anyhow::ensure!(
            bytes.len() <= MAX_SETTINGS_BYTES,
            "The settings file is too large."
        );
        Ok(bytes)
    }

    pub fn decode_backup(bytes: &[u8]) -> Result<Self> {
        anyhow::ensure!(
            bytes.len() <= MAX_SETTINGS_BYTES,
            "The settings file is too large."
        );
        let data: Backup<Self> = serde_json::from_slice(bytes)?;
        anyhow::ensure!(data.version == 1, "Unsupported settings backup version.");
        let settings = data.preferences.portable_copy();
        settings.validate_portable()?;
        Ok(settings)
    }

    pub fn export(&self, path: &Path) -> Result<()> {
        let bytes = self.encode_backup()?;
        write_atomic(path, |out| out.write_all(&bytes).map_err(Into::into))
    }

    pub fn import(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(MAX_SETTINGS_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Self::decode_backup(&bytes)
    }
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn legacy_and_new_backups_preserve_the_receiving_devices_settings() {
        let mut source = Preferences {
            autoplay: false,
            subtitle_size: 48,
            audio_endpoint: Some("old audio".into()),
            fullscreen_display: Some("old display".into()),
            download_destination: Some("old downloads".into()),
            ..Default::default()
        };
        source.mpv.shader = Shader::Custom("old shader".into());
        source.appearance.settings_blur = 13;
        source.mpv.custom_shaders.push("old shader".into());

        let old = serde_json::to_vec(&Backup {
            version: 1,
            preferences: &source,
        })
        .unwrap();
        let fresh = source.encode_backup().unwrap();
        assert!(!String::from_utf8_lossy(&fresh).contains("old "));
        let mut current = Preferences {
            audio_endpoint: Some("current audio".into()),
            fullscreen_display: Some("current display".into()),
            download_destination: Some("current downloads".into()),
            ..Default::default()
        };
        current.mpv.custom_shaders.push("current shader".into());
        for bytes in [&old, &fresh] {
            let mut settings = Preferences::decode_backup(bytes).unwrap();
            assert!(settings.audio_endpoint.is_none());
            assert!(settings.fullscreen_display.is_none());
            assert_eq!(settings.mpv.shader, Shader::Off);
            assert!(settings.mpv.custom_shaders.is_empty());
            settings.restore_device_settings(&current);
            assert_eq!(settings.audio_endpoint, current.audio_endpoint);
            assert_eq!(settings.fullscreen_display, current.fullscreen_display);
            assert_eq!(settings.download_destination, current.download_destination);
            assert_eq!(settings.mpv.custom_shaders, current.mpv.custom_shaders);
            assert_eq!(settings.subtitle_size, 48);
            assert_eq!(settings.appearance.settings_blur, 13);
            assert!(!settings.autoplay);
        }
    }

    #[test]
    fn both_backup_decoders_validate_v1_and_its_size() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for invalid in [
            br#"{"version":2,"preferences":{}}"#.to_vec(),
            br#"{"version":1,"preferences":{"subtitle_size":8}}"#.to_vec(),
            vec![b' '; MAX_SETTINGS_BYTES + 1],
        ] {
            fs::write(file.path(), &invalid).unwrap();
            assert!(Preferences::decode_backup(&invalid).is_err());
            assert!(Preferences::import(file.path()).is_err());
        }
    }
}

#[derive(Clone, Copy)]
pub enum RemovalScope {
    Item,
    Series,
}
impl DismissedTitle {
    pub fn from_item(item: &Item, scope: RemovalScope) -> Self {
        let mut copies = Vec::new();
        for copy in std::iter::once(item).chain(&item.copies) {
            if let Some(account) = &copy.origin {
                let title = match scope {
                    RemovalScope::Item => &copy.id,
                    RemovalScope::Series => copy.series_id.as_ref().unwrap_or(&copy.id),
                };
                let key = ResumeKey {
                    account: account.clone(),
                    title: title.clone(),
                };
                if !copies.contains(&key) {
                    copies.push(key);
                }
            }
        }
        let name = match (&item.series_name, scope) {
            (Some(series), RemovalScope::Series) => series.clone(),
            (Some(_), RemovalScope::Item) => format!("{} · {}", item.caption(), item.name),
            (None, _) => item.name.clone(),
        };
        Self {
            name,
            copies,
            providers: Vec::new(),
        }
    }

    pub fn contains(&self, item: &Item) -> bool {
        self.copies.iter().any(|key| {
            // Jellyfin item and series IDs share a namespace. Existing profile
            // entries for a whole series already store its series ID.
            item.origin.as_ref() == Some(&key.account)
                && (item.id == key.title
                    || (item.kind == "Episode" && item.series_id.as_ref() == Some(&key.title)))
        })
    }
}
