use anyhow::Result;
use rustyfin_core::{
    jellyfin::{CatalogQuery, TranscodeCodec},
    preferences::{
        AppearancePreferences, HomePreferences, MAX_BUFFER_SECONDS, MpvSettings, PosterSize,
        Preferences as ProfilePreferences,
    },
    session::ResumeRewind,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    num::NonZeroU32,
    path::{Path, PathBuf},
};

/// Desktop runtime settings, stored in the shared profile format.
#[derive(Clone, Serialize, Deserialize)]
#[serde(from = "ProfilePreferences", into = "ProfilePreferences")]
pub struct DesktopSettings {
    pub appearance: AppearancePreferences,
    pub video: VideoSettings,
    pub playback: PlaybackSettings,
    pub network: NetworkSettings,
    pub saved_views: BTreeMap<String, CatalogQuery>,
    pub poster_size: PosterSize,
    pub detail_theme_songs: bool,
    pub detail_theme_backdrops: bool,
    pub discord_app: Option<String>,
    pub rotate: bool,
    pub anime_sync: bool,
    pub download_transcode_codec: TranscodeCodec,
    pub download_destination: Option<PathBuf>,
    pub dismissed_controller_guides: std::collections::BTreeSet<String>,
    pub shortcuts: BTreeMap<String, String>,
    pub home: HomePreferences,
}

#[derive(Clone)]
pub struct VideoSettings {
    pub transcoding: TranscodingSettings,
    pub mpv: MpvSettings,
    pub match_refresh: bool,
    pub windows_dolby: bool,
    pub mel_to_81: bool,
    pub fullscreen_display: Option<String>,
}

#[derive(Clone)]
pub struct TranscodingSettings {
    pub force_av1: bool,
    pub force_hevc: bool,
    pub above_display: bool,
    pub codec: TranscodeCodec,
}

#[derive(Clone)]
pub struct PlaybackSettings {
    pub autoplay: bool,
    pub auto_skip: bool,
    pub resume_rewind: ResumeRewind,
    pub buffer_seconds: Option<u32>,
    pub performance_overlay: bool,
    pub audio_endpoint: Option<String>,
    pub passthrough: bool,
    pub subtitle_size: u32,
}

#[derive(Clone)]
pub struct NetworkSettings {
    pub all_servers: bool,
    pub remote_streaming_bitrate: Option<NonZeroU32>,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        ProfilePreferences::default().into()
    }
}

impl From<ProfilePreferences> for DesktopSettings {
    fn from(profile: ProfilePreferences) -> Self {
        let ProfilePreferences {
            appearance,
            mpv,
            match_refresh,
            windows_dolby,
            mel_to_81,
            fullscreen_display,
            transcode_av1,
            transcode_hevc,
            transcode_above_display,
            transcode_codec,
            autoplay,
            auto_skip,
            resume_rewind,
            playback_buffer_seconds,
            performance_overlay,
            audio_endpoint,
            passthrough,
            subtitle_size,
            all_servers,
            remote_streaming_bitrate,
            saved_views,
            poster_size,
            detail_theme_songs,
            detail_theme_backdrops,
            discord_app,
            rotate,
            anime_sync,
            download_transcode_codec,
            download_destination,
            dismissed_controller_guides,
            shortcuts,
            home,
        } = profile;
        Self {
            appearance,
            video: VideoSettings {
                transcoding: TranscodingSettings {
                    force_av1: transcode_av1,
                    force_hevc: transcode_hevc,
                    above_display: transcode_above_display,
                    codec: transcode_codec,
                },
                mpv,
                match_refresh,
                windows_dolby,
                mel_to_81,
                fullscreen_display,
            },
            playback: PlaybackSettings {
                autoplay,
                auto_skip,
                resume_rewind,
                buffer_seconds: playback_buffer_seconds,
                performance_overlay,
                audio_endpoint,
                passthrough,
                subtitle_size,
            },
            network: NetworkSettings {
                all_servers,
                remote_streaming_bitrate,
            },
            saved_views,
            poster_size,
            detail_theme_songs,
            detail_theme_backdrops,
            discord_app,
            rotate,
            anime_sync,
            download_transcode_codec,
            download_destination,
            dismissed_controller_guides,
            shortcuts,
            home,
        }
    }
}

impl From<DesktopSettings> for ProfilePreferences {
    fn from(settings: DesktopSettings) -> Self {
        Self {
            appearance: settings.appearance,
            mpv: settings.video.mpv,
            match_refresh: settings.video.match_refresh,
            windows_dolby: settings.video.windows_dolby,
            mel_to_81: settings.video.mel_to_81,
            fullscreen_display: settings.video.fullscreen_display,
            transcode_av1: settings.video.transcoding.force_av1,
            transcode_hevc: settings.video.transcoding.force_hevc,
            transcode_above_display: settings.video.transcoding.above_display,
            transcode_codec: settings.video.transcoding.codec,
            autoplay: settings.playback.autoplay,
            auto_skip: settings.playback.auto_skip,
            resume_rewind: settings.playback.resume_rewind,
            playback_buffer_seconds: settings.playback.buffer_seconds,
            performance_overlay: settings.playback.performance_overlay,
            audio_endpoint: settings.playback.audio_endpoint,
            passthrough: settings.playback.passthrough,
            subtitle_size: settings.playback.subtitle_size,
            all_servers: settings.network.all_servers,
            remote_streaming_bitrate: settings.network.remote_streaming_bitrate,
            saved_views: settings.saved_views,
            poster_size: settings.poster_size,
            detail_theme_songs: settings.detail_theme_songs,
            detail_theme_backdrops: settings.detail_theme_backdrops,
            discord_app: settings.discord_app,
            rotate: settings.rotate,
            anime_sync: settings.anime_sync,
            download_transcode_codec: settings.download_transcode_codec,
            download_destination: settings.download_destination,
            dismissed_controller_guides: settings.dismissed_controller_guides,
            shortcuts: settings.shortcuts,
            home: settings.home,
        }
    }
}

impl PlaybackSettings {
    pub fn buffer(&self, live: bool) -> Option<u32> {
        self.buffer_seconds
            .map(|seconds| seconds.clamp(1, MAX_BUFFER_SECONDS))
            .or_else(|| live.then_some(MAX_BUFFER_SECONDS))
    }
}

impl DesktopSettings {
    pub fn binding(&self, id: &str, default: &str) -> String {
        self.shortcuts
            .get(id)
            .cloned()
            .unwrap_or_else(|| default.to_owned())
    }

    pub fn export(&self, path: &Path) -> Result<()> {
        ProfilePreferences::from(self.clone()).export(path)
    }

    pub fn import(path: &Path) -> Result<Self> {
        Ok(ProfilePreferences::import(path)?.into())
    }

    pub fn restore_device_settings(&mut self, current: &Self) {
        let mut imported = ProfilePreferences::from(self.clone());
        imported.restore_device_settings(&ProfilePreferences::from(current.clone()));
        *self = imported.into();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn artwork_effects_are_independent_and_old_profiles_keep_reduced_motion() {
        use crate::preferences::{ArtworkEffect, BackgroundLight, BackgroundMotion};
        let mut profile: super::DesktopSettings =
            serde_json::from_str(r#"{"appearance":{"reduce_motion":true}}"#).unwrap();
        assert_eq!(profile.appearance.adaptive_light, ArtworkEffect::Off);
        assert_eq!(profile.appearance.live_backdrops, ArtworkEffect::Off);
        assert_eq!(profile.appearance.settings_blur, 7);
        assert!(profile.appearance.reduce_motion);
        assert_eq!(
            profile.appearance.background_light,
            BackgroundLight::Waterline
        );
        assert_eq!(
            profile.appearance.background_intensity,
            ArtworkEffect::Vivid
        );
        assert_eq!(profile.appearance.background_motion, BackgroundMotion::Slow);
        profile.appearance.settings_blur = 12;
        profile.appearance.adaptive_light = ArtworkEffect::Subtle;
        profile.appearance.live_backdrops = ArtworkEffect::Bold;
        let json = serde_json::to_string(&profile).unwrap();
        let loaded: super::DesktopSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(profile.appearance, loaded.appearance);
        assert!(loaded.appearance.reduce_motion);
    }

    use super::*;
    use crate::preferences::{self, ArtworkColourIntensity, FeaturedBackground};

    #[test]
    fn desktop_settings_keep_the_existing_profile_schema() {
        let raw = serde_json::json!({
            "mpv": {"normalize": true, "scaling": "UltraHigh"},
            "windows_buffer_seconds": null,
            "transcode_av1": true,
            "autoplay": false,
            "remote_streaming_bitrate": 6_000_000,
            "all_servers": true
        });
        let desktop: DesktopSettings = serde_json::from_value(raw.clone()).unwrap();
        let profile: ProfilePreferences = serde_json::from_value(raw).unwrap();
        assert!(desktop.video.transcoding.force_av1);
        assert!(!desktop.playback.autoplay);
        assert_eq!(desktop.playback.buffer(false), None);
        assert_eq!(desktop.playback.buffer(true), Some(MAX_BUFFER_SECONDS));
        assert_eq!(
            desktop.network.remote_streaming_bitrate.unwrap().get(),
            6_000_000
        );
        assert!(desktop.network.all_servers);
        assert_eq!(desktop.appearance, AppearancePreferences::default());
        assert_eq!(
            desktop.home.featured.background,
            FeaturedBackground::OledBlack
        );
        assert_eq!(
            desktop.home.featured.colour_intensity,
            ArtworkColourIntensity::Subtle
        );
        assert_eq!(
            serde_json::to_value(&desktop).unwrap(),
            serde_json::to_value(&profile).unwrap(),
        );
    }

    #[test]
    fn portable_settings_round_trip_through_core_without_service_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        assert!(
            preferences::load::<DesktopSettings>(&path)
                .unwrap()
                .playback
                .autoplay
        );

        let mut desktop = DesktopSettings::default();
        desktop.playback.autoplay = false;
        desktop.video.transcoding.force_hevc = true;
        desktop.home.featured.background = FeaturedBackground::ArtworkWash;
        desktop.home.featured.colour_intensity = ArtworkColourIntensity::Bold;
        desktop.discord_app = Some("device-setting".into());
        desktop.anime_sync = true;
        desktop.download_destination = Some(dir.path().join("Media"));
        preferences::save(&path, &desktop).unwrap();
        assert!(
            preferences::load::<DesktopSettings>(&path)
                .unwrap()
                .anime_sync
        );

        let backup = dir.path().join("rustyfin-settings.json");
        desktop.export(&backup).unwrap();
        let wire = ProfilePreferences::import(&backup).unwrap();
        assert!(!wire.autoplay);
        assert!(wire.transcode_hevc);
        assert_eq!(
            wire.home.featured.background,
            FeaturedBackground::ArtworkWash
        );
        assert!(wire.discord_app.is_none());
        assert!(!wire.anime_sync);
        assert!(wire.download_destination.is_none());

        let mut restored = DesktopSettings::import(&backup).unwrap();
        restored.restore_device_settings(&desktop);
        assert_eq!(restored.discord_app, desktop.discord_app);
        assert_eq!(restored.download_destination, desktop.download_destination);
        assert!(restored.anime_sync);
        assert!(!restored.playback.autoplay);
        assert!(restored.video.transcoding.force_hevc);
        assert_eq!(
            restored.home.featured.background,
            FeaturedBackground::ArtworkWash
        );
        assert_eq!(
            restored.home.featured.colour_intensity,
            ArtworkColourIntensity::Bold
        );
    }

    #[test]
    fn appearance_overrides_are_profile_local_and_portable() {
        let dir = tempfile::tempdir().unwrap();
        let legacy: AppearancePreferences =
            serde_json::from_str(r#"{"artwork_accent_colours":true}"#).unwrap();
        assert!(legacy.artwork_accent_colours);
        assert!(!legacy.artwork_glass_navigation);
        assert!(!legacy.collection_spotlight);
        assert!(!legacy.poster_gallery);
        let settings = DesktopSettings {
            appearance: AppearancePreferences {
                background_light: preferences::BackgroundLight::Beacon,
                background_intensity: preferences::ArtworkEffect::Off,
                background_motion: preferences::BackgroundMotion::Fast,
                settings_blur: 15,
                adaptive_light: preferences::ArtworkEffect::Vivid,
                live_backdrops: preferences::ArtworkEffect::Subtle,
                oled_surfaces: true,
                show_technical_badges: false,
                collection_spotlight: true,
                poster_gallery: true,
                show_rating_badges: false,
                ambient_shelf_lighting: false,
                show_title_logos: false,
                hide_unwatched_previews: true,
                reduce_motion: true,
                blur_player_dock: false,
                artwork_accent_colours: true,
                artwork_glass_navigation: true,
                gallery_mode: preferences::GalleryMode::ArtworkThenBlack,
            },
            ..Default::default()
        };
        let profile = dir.path().join("first/settings.json");
        preferences::save(&profile, &settings).unwrap();
        assert_eq!(
            preferences::load::<DesktopSettings>(&profile)
                .unwrap()
                .appearance,
            settings.appearance
        );
        let other = dir.path().join("second/settings.json");
        assert_eq!(
            preferences::load::<DesktopSettings>(&other)
                .unwrap()
                .appearance,
            AppearancePreferences::default()
        );
        let backup = dir.path().join("appearance-backup.json");
        settings.export(&backup).unwrap();
        assert_eq!(
            DesktopSettings::import(&backup).unwrap().appearance,
            settings.appearance
        );
    }
}
