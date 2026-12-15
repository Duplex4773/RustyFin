use super::*;
use crate::preferences;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, ETAG, IF_RANGE, LAST_MODIFIED, RANGE};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

/// The saved rendition of a particular Jellyfin media source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadQuality {
    #[default]
    Original,
    #[serde(rename = "source-compressed")]
    SourceCompressed,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "720p")]
    P720,
}

impl DownloadQuality {
    pub const ALL: [Self; 4] = [
        Self::Original,
        Self::SourceCompressed,
        Self::P1080,
        Self::P720,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::SourceCompressed => "Source resolution (compressed)",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
        }
    }

    /// Default for new optimized downloads. Legacy records default to H.264.
    pub const DEFAULT_CODEC: TranscodeCodec = TranscodeCodec::H265;

    fn video_limits(self, codec: TranscodeCodec, source: &Source) -> Option<(u32, u32, u32)> {
        match (self, codec) {
            (Self::Original, _) => None,
            (Self::SourceCompressed, _) => {
                let video = download_video(source)?;
                let (width, height) = (video.width?, video.height?);
                // A 4:2:0 conversion needs even dimensions. Keep the encoded size exactly.
                if width < 2
                    || height < 2
                    || !width.is_multiple_of(2)
                    || !height.is_multiple_of(2)
                    || width > 4096
                    || height > 4096
                {
                    return None;
                }
                let source_rate = video
                    .bitrate
                    .filter(|&rate| rate != 0)
                    .or_else(|| source.estimated_bitrate());
                let bitrate = source_compressed_bitrate(width, height, codec, source_rate)?;
                Some((width, height, bitrate))
            }
            (Self::P1080, TranscodeCodec::H264) => Some((1920, 1080, 8_000_000)),
            (Self::P720, TranscodeCodec::H264) => Some((1280, 720, 3_000_000)),
            (Self::P1080, TranscodeCodec::H265) => Some((1920, 1080, 5_000_000)),
            (Self::P720, TranscodeCodec::H265) => Some((1280, 720, 2_000_000)),
        }
    }

    pub fn estimate_bytes(self, item: &Item, source: &Source) -> Option<u64> {
        self.estimate_bytes_with_codec(item, source, Self::DEFAULT_CODEC)
    }

    pub fn estimate_bytes_with_codec(
        self,
        item: &Item,
        source: &Source,
        codec: TranscodeCodec,
    ) -> Option<u64> {
        let rate = if self == Self::Original {
            if let Some(size) = source.size.filter(|size| *size != 0) {
                return Some(size);
            }
            source.bitrate.filter(|rate| *rate != 0)?
        } else {
            let (_, _, video) = self.video_limits(codec, source)?;
            u64::from(video)
                + u64::from(AUDIO_BITRATE)
                    * u64::from(source.selected_audio(None).ok().flatten().is_some())
        };
        let ticks = source
            .run_time_ticks
            .or(item.run_time_ticks)
            .filter(|ticks| *ticks > 0)?;
        u64::try_from(u128::from(rate) * u128::from(ticks) / 80_000_000).ok()
    }

    pub fn is_available_for(self, item: &Item, choice: &MediaChoice) -> bool {
        self.is_available_for_codec(item, choice, Self::DEFAULT_CODEC)
    }

    pub fn is_available_for_codec(
        self,
        item: &Item,
        choice: &MediaChoice,
        codec: TranscodeCodec,
    ) -> bool {
        downloadable_source(item, choice)
            .is_ok_and(|source| self.supports_source(item, source, codec))
    }

    fn supports_source(self, item: &Item, source: &Source, codec: TranscodeCodec) -> bool {
        self == Self::Original
            || (matches!(item.kind.as_str(), "Movie" | "Episode" | "Video")
                && self.video_limits(codec, source).is_some())
    }

    fn storage_key(self, source_id: &str, codec: TranscodeCodec) -> String {
        let key = preferences::item_key(source_id);
        let quality = match self {
            Self::Original => return key,
            Self::SourceCompressed => "source-compressed",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
        };
        match codec {
            TranscodeCodec::H264 => format!("{key}-{quality}"),
            TranscodeCodec::H265 => format!("{key}-{quality}-hevc"),
        }
    }
}

fn source_compressed_bitrate(
    width: u32,
    height: u32,
    codec: TranscodeCodec,
    source_rate: Option<u64>,
) -> Option<u32> {
    // Jellyfin treats requested dimensions as ceilings and may lower them based on
    // the H.264-equivalent bitrate. Allow the next width tier with a small margin
    // above its boundary. With no frame-rate limit, Jellyfin uses its 30 fps table.
    let h264_boundary: u64 = match width {
        ..=416 => 0,
        417..=640 => 365_000,
        641..=768 => 730_000,
        769..=960 => 1_100_000,
        961..=1280 => 3_000_000,
        1281..=1920 => 6_000_000,
        1921..=2560 => 13_500_000,
        2561..=3840 => 28_000_000,
        _ => 50_000_000,
    };
    let (target_at_4k, boundary) = match codec {
        TranscodeCodec::H264 => (18_000_000, h264_boundary),
        // Jellyfin stops applying its HEVC bitrate equivalence at 30 Mbps.
        TranscodeCodec::H265 if width > 3840 => (12_000_000, h264_boundary),
        TranscodeCodec::H265 => (12_000_000, h264_boundary * 3 / 5),
    };
    let floor = boundary + 100_000;
    let target = u64::from(width) * u64::from(height) * target_at_4k / (3840 * 2160);
    let budget = source_rate.map_or(target, |rate| target.min(rate - rate / 3));
    let bitrate = floor.max(budget);
    source_rate
        .is_none_or(|rate| bitrate < rate)
        .then_some(bitrate as u32)
}

fn download_video(source: &Source) -> Option<&Stream> {
    let videos = source
        .media_streams
        .iter()
        .flatten()
        .filter(|s| s.kind == "Video" && !s.is_attached_pic && !s.is_external);
    videos.min_by_key(|stream| !stream.is_default)
}

const AUDIO_BITRATE: u32 = 160_000;
const DOWNLOAD_FOLDER: &str = "RustyFin Downloads";

#[derive(Clone, Serialize, Deserialize)]
pub struct Download {
    pub item: Item,
    pub source: Source,
    pub subtitle: Option<i32>,
    pub audio: Option<i32>,
    pub format: String,
    pub queued: u64,
    #[serde(default)]
    pub quality: DownloadQuality,
    #[serde(default)]
    codec: TranscodeCodec,
    #[serde(default)]
    automatic: bool,
    #[serde(default)]
    pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaces: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    destination: Option<PathBuf>,
    // Reconstructed from verified local storage; never accepted from metadata.
    #[serde(skip)]
    storage_profile: Option<PathBuf>,
}
#[derive(Default, Serialize, Deserialize)]
struct PartialFile {
    validator: Option<String>,
}
#[derive(Default, Serialize, Deserialize, PartialEq, Clone)]
pub struct Progress {
    pub ticks: u64,
    pub played: bool,
    revision: String,
}
#[derive(Default)]
pub struct Transfer {
    pub pause: AtomicBool,
    pub received: AtomicU64,
    pub total: AtomicU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalIntegrity {
    Missing,
    Ready { bytes: u64 },
    SizeMismatch { bytes: u64, expected: Option<u64> },
}

/// How an existing download may satisfy a requested edition.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum SavedEdition<'a> {
    #[default]
    Any,
    Prefer(&'a str),
    Require(&'a str),
}

impl Download {
    /// Check the local copy before offering playback. Unlike `ready`, this
    /// rejects empty and truncated files. Opening the copy checks it again.
    pub fn playable_on_disk(&self, profile: &Path) -> bool {
        !self.removed(profile)
            && matches!(self.integrity(profile), Ok(LocalIntegrity::Ready { .. }))
    }

    /// Match a title or its downloaded descendants. An owner restored by
    /// `Download::list` refers to the active verified account address.
    pub fn belongs_to(&self, title: &Item) -> bool {
        let item = &self.item;
        title
            .origin
            .as_ref()
            .is_none_or(|owner| item.origin.as_ref() == Some(owner))
            && (item.id == title.id
                || (title.kind == "Series" && item.series_id.as_ref() == Some(&title.id))
                || (title.kind == "Season" && item.season_id.as_ref() == Some(&title.id))
                || (title.kind == "MusicAlbum" && item.album_id.as_ref() == Some(&title.id)))
    }

    /// Pick a valid local copy. For a group, prefer resuming an in-progress
    /// entry, then watching the next entry, then replaying completed media.
    pub fn saved_copy<'a>(
        records: &'a [Self],
        profile: &Path,
        item: &Item,
        edition: SavedEdition<'_>,
    ) -> Option<&'a Self> {
        records
            .iter()
            .filter(|record| {
                record.belongs_to(item)
                    && !matches!(edition, SavedEdition::Require(id) if record.source.id != id)
                    && record.playable_on_disk(profile)
            })
            .min_by_key(|record| {
                let progress = (record.item.id != item.id).then(|| {
                    record
                        .item_with_progress(profile)
                        .unwrap_or_else(|_| record.item.clone())
                });
                let priority = match progress.as_ref() {
                    Some(entry)
                        if entry.user_data.as_ref().and_then(|data| data.played) == Some(true) =>
                    {
                        2
                    }
                    Some(entry) if entry.position() == 0 => 1,
                    _ => 0,
                };
                (
                    matches!(edition, SavedEdition::Prefer(id) if record.source.id != id),
                    priority,
                    record.item.parent_index_number,
                    record.item.index_number,
                    record.transcode_codec().is_some(),
                )
            })
    }
}

fn expected_bytes(received: u64, response_total: Option<u64>, source_size: Option<u64>) -> bool {
    received > 0
        && response_total.is_none_or(|total| total == received)
        && source_size.is_none_or(|size| size == received)
}

/// Prepare the profile's writable media folder inside a user-selected directory.
pub fn prepare_download_destination(profile: &Path, destination: &Path) -> Result<()> {
    ensure!(
        destination.is_absolute() && destination.is_dir(),
        "Choose an existing download folder."
    );
    let root = destination.join(DOWNLOAD_FOLDER);
    let folder = destination_folder(profile, destination)?;
    create_directory(&root).context("Could not create the RustyFin Downloads folder.")?;
    create_directory(&folder).context("Could not create the download folder for this profile.")?;
    tempfile::NamedTempFile::new_in(&folder)
        .and_then(|test| test.close())
        .context("RustyFin cannot write to this download destination.")?;
    Ok(())
}

fn destination_folder(profile: &Path, destination: &Path) -> Result<PathBuf> {
    ensure!(
        destination.is_absolute(),
        "The download destination must be an absolute path."
    );
    let account = profile.file_name().context("Invalid download profile.")?;
    Ok(destination.join(DOWNLOAD_FOLDER).join(account))
}

fn available_destination(profile: &Path, destination: &Path) -> Result<PathBuf> {
    let folder = destination_folder(profile, destination)?;
    ensure!(
        folder.is_dir(),
        "Download destination “{}” is unavailable. Reconnect the drive or choose a folder in Settings.",
        destination.display()
    );
    Ok(folder)
}

fn create_directory(path: &Path) -> std::io::Result<()> {
    match fs::create_dir(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        result => result,
    }
}

fn current_download_destination(profile: &Path) -> Result<Option<PathBuf>> {
    let settings: preferences::Preferences = preferences::load(&profile.join("preferences.json"))?;
    if let Some(destination) = settings.download_destination.as_deref() {
        available_destination(profile, destination)?;
    }
    Ok(settings.download_destination)
}

impl Download {
    pub fn automatic(&self) -> bool {
        self.automatic
    }

    pub fn pinned(&self) -> bool {
        self.pinned
    }

    pub(crate) fn replaces(&self) -> Option<&str> {
        self.replaces.as_deref()
    }

    pub fn set_pinned(&self, profile: &Path, pinned: bool) -> Result<Self> {
        let dir = self.dir(profile);
        let _lock = metadata_lock(&dir)?;
        let path = dir.join("metadata.json");
        let mut current: Self = serde_json::from_reader(File::open(&path)?)?;
        current.pinned = pinned;
        preferences::save(&path, &current)?;
        current.storage_profile.clone_from(&self.storage_profile);
        current.restore_owner(profile);
        Ok(current)
    }

    pub fn storage_key(&self) -> String {
        self.quality.storage_key(&self.source.id, self.codec)
    }

    pub fn transcode_codec(&self) -> Option<TranscodeCodec> {
        (self.quality != DownloadQuality::Original).then_some(self.codec)
    }
    fn storage_profile<'a>(&'a self, profile: &'a Path) -> &'a Path {
        self.storage_profile.as_deref().unwrap_or(profile)
    }

    pub fn dir(&self, profile: &Path) -> PathBuf {
        self.storage_profile(profile)
            .join("downloads")
            .join(self.storage_key())
    }

    fn media_dir(&self, profile: &Path) -> Result<PathBuf> {
        match self.destination.as_deref() {
            Some(destination) => Ok(available_destination(
                self.storage_profile(profile),
                destination,
            )?
            .join(self.storage_key())),
            None => Ok(self.dir(profile)),
        }
    }

    pub fn destination_available(&self, profile: &Path) -> bool {
        self.media_dir(profile).is_ok()
    }

    // All renditions of an edition share the original progress journal.
    fn progress_dir(&self, profile: &Path) -> PathBuf {
        self.storage_profile(profile)
            .join("downloads")
            .join(DownloadQuality::Original.storage_key(&self.source.id, TranscodeCodec::default()))
    }

    pub fn has_pending_progress(&self, profile: &Path) -> bool {
        self.progress_dir(profile).join("pending.json").is_file()
    }

    /// Presence check for the transfer scheduler. Use `playable_on_disk` for playback.
    pub fn ready(&self, profile: &Path) -> bool {
        self.media_dir(profile)
            .is_ok_and(|dir| dir.join("original").is_file())
    }
    /// Inspect an existing file without deleting or rewriting downloaded media.
    pub fn integrity(&self, profile: &Path) -> Result<LocalIntegrity> {
        let file = self.media_dir(profile)?.join("original");
        let meta = match fs::metadata(file) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(LocalIntegrity::Missing),
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(LocalIntegrity::Missing),
            Err(err) => return Err(err.into()),
        };
        let bytes = meta.len();
        Ok(if expected_bytes(bytes, None, self.expected_size()) {
            LocalIntegrity::Ready { bytes }
        } else {
            LocalIntegrity::SizeMismatch {
                bytes,
                expected: self.expected_size(),
            }
        })
    }

    fn expected_size(&self) -> Option<u64> {
        // Jellyfin can report 0 when the length isn't known. Still verify the
        // response length during transfer and reject an empty file on disk.
        (self.quality == DownloadQuality::Original)
            .then_some(self.source.size)
            .flatten()
            .filter(|&size| size != 0)
    }

    fn subtitle_track(&self) -> Option<&Stream> {
        self.source
            .media_streams
            .iter()
            .flatten()
            .find(|s| s.kind == "Subtitle" && s.index == self.subtitle && s.index.is_some())
    }

    fn uses_sidecar(&self) -> bool {
        self.subtitle_track().is_some_and(|track| {
            if self.quality == DownloadQuality::Original {
                track.is_external
            } else {
                !track.bitmap_subtitle()
            }
        })
    }

    fn local_source(&self) -> Source {
        let Some((_, _, bitrate)) = self.quality.video_limits(self.codec, &self.source) else {
            return self.source.clone();
        };
        let mut streams = vec![Stream {
            kind: "Video".into(),
            codec: Some(self.codec.jellyfin_name().into()),
            average_frame_rate: self.source.frame_rate(),
            bit_depth: Some(8),
            ..Default::default()
        }];
        if let Some(audio) = self
            .source
            .media_streams
            .iter()
            .flatten()
            .find(|s| s.kind == "Audio" && s.index == self.audio)
        {
            streams.push(Stream {
                kind: "Audio".into(),
                codec: Some("aac".into()),
                language: audio.language.clone(),
                ..Default::default()
            });
        }
        if self.uses_sidecar()
            && let Some(track) = self.subtitle_track()
        {
            streams.push(Stream {
                is_external: true,
                ..track.clone()
            });
        }
        Source {
            id: self.source.id.clone(),
            container: Some("mp4".into()),
            media_streams: Some(streams),
            run_time_ticks: self.source.run_time_ticks,
            bitrate: Some(u64::from(bitrate)),
            ..Default::default()
        }
    }

    /// Legacy metadata omitted the account. Resolve it from the load directory.
    pub fn restore_owner(&mut self, profile: &Path) {
        self.item.origin = profile
            .file_name()
            .and_then(|key| key.to_str())
            .map(str::to_owned);
    }

    pub fn paused(&self, profile: &Path) -> bool {
        self.dir(profile).join("paused").exists() || self.failed_marker(profile).exists()
    }

    fn failed_marker(&self, profile: &Path) -> PathBuf {
        self.dir(profile).join(format!(
            "failed-{}",
            profile.file_name().unwrap_or_default().to_string_lossy()
        ))
    }

    /// Suppress retries at the failing address. Another verified address may retry.
    pub fn mark_transfer_failed(&self, profile: &Path) -> Result<()> {
        Ok(fs::write(self.failed_marker(profile), [])?)
    }
    pub fn removed(&self, profile: &Path) -> bool {
        self.dir(profile).join("removed").exists()
    }
    pub fn remove_local(&self, profile: &Path) -> Result<()> {
        let dir = self.dir(profile);
        let lock = transfer_lock(&dir)?;
        lock.try_lock()
            .context("Stop playback or pause the transfer before removing this download.")?;
        let _metadata = metadata_lock(&dir)?;
        let record: Self = serde_json::from_reader(File::open(dir.join("metadata.json"))?)?;
        ensure!(
            record.queued == self.queued,
            "The download has been replaced. Refresh Downloads and try again."
        );
        record.remove_files(self.storage_profile(profile))
    }

    pub(crate) fn remove_replaced(&self, profile: &Path, replacement: &Self) -> Result<()> {
        let replacement_lock = transfer_lock(&replacement.dir(profile))?;
        if replacement_lock.try_lock_shared().is_err() {
            return Ok(());
        }
        if !matches!(
            replacement.integrity(profile)?,
            LocalIntegrity::Ready { .. }
        ) {
            return Ok(());
        }
        let dir = self.dir(profile);
        let lock = transfer_lock(&dir)?;
        if lock.try_lock().is_err() {
            return Ok(()); // A player or transfer is still using the copy.
        }
        let _metadata = metadata_lock(&dir)?;
        let current: Self = serde_json::from_reader(File::open(dir.join("metadata.json"))?)?;
        let profile = self.storage_profile(profile);
        if current.automatic
            && !current.pinned
            && current.ready(profile)
            && !current.removed(profile)
        {
            current.remove_files(profile)?;
        }
        Ok(())
    }

    fn remove_files(&self, profile: &Path) -> Result<()> {
        let media = self.media_dir(profile)?;
        let dir = self.dir(profile);
        self.set_paused(profile, true)?;
        for path in ["original", "partial"]
            .map(|name| media.join(name))
            .into_iter()
            .chain(
                ["subtitles.vtt", "partial.json", "cover.jpg", "lyrics.json"]
                    .map(|name| dir.join(name)),
            )
        {
            if let Err(e) = fs::remove_file(path)
                && e.kind() != ErrorKind::NotFound
            {
                return Err(e.into());
            }
        }
        fs::write(dir.join("removed"), [])?;
        Ok(())
    }
    pub fn set_paused(&self, profile: &Path, paused: bool) -> Result<()> {
        let marker = self.dir(profile).join("paused");
        if paused {
            fs::write(marker, [])?;
        } else {
            for path in [marker, self.failed_marker(profile)] {
                if let Err(error) = fs::remove_file(path)
                    && error.kind() != ErrorKind::NotFound
                {
                    return Err(error.into());
                }
            }
        }
        Ok(())
    }
    pub fn list(profile: &Path) -> Result<Vec<Self>> {
        let mut records = std::collections::BTreeMap::<String, Self>::new();
        for physical in download_accounts::profiles(profile)? {
            let entries = match fs::read_dir(physical.join("downloads")) {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            for entry in entries {
                let path = entry?.path().join("metadata.json");
                if let Some(record) = Self::load_at(&path, &physical, profile)? {
                    let key = record.storage_key();
                    if records
                        .get(&key)
                        .is_none_or(|prior| record.priority(profile) > prior.priority(profile))
                    {
                        records.insert(key, record);
                    }
                }
            }
        }
        let mut all: Vec<_> = records.into_values().collect();
        all.sort_by_key(|d| d.queued);
        Ok(all)
    }

    fn load_at(path: &Path, physical: &Path, active: &Path) -> Result<Option<Self>> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let mut record: Self = serde_json::from_reader(file)?;
        record.storage_profile = Some(physical.to_owned());
        record.restore_owner(active);
        Ok(Some(record))
    }

    // Keep legacy duplicates on disk. Prefer a usable finished copy, then the
    // longest partial, with a stable tie-breaker across address switches.
    fn priority<'a>(&'a self, profile: &'a Path) -> (bool, bool, u64, &'a Path) {
        let partial = self
            .media_dir(profile)
            .ok()
            .and_then(|dir| fs::metadata(dir.join("partial")).ok())
            .map_or(0, |file| file.len());
        (
            !self.removed(profile),
            matches!(self.integrity(profile), Ok(LocalIntegrity::Ready { .. })),
            partial,
            self.storage_profile(profile),
        )
    }

    pub fn item_with_progress(&self, profile: &Path) -> Result<Item> {
        let dir = self.progress_dir(profile);
        fs::create_dir_all(&dir)?;
        let mut item = self.item.clone();
        let _lock = progress_lock(&dir)?;
        let pending = dir.join("pending.json");
        let progress_path = if pending.is_file() {
            pending
        } else {
            dir.join("progress.json")
        };
        if progress_path.is_file() {
            let progress: Progress = preferences::load(&progress_path)?;
            let data = item.user_data.get_or_insert_with(Default::default);
            data.playback_position_ticks = Some(progress.ticks);
            data.played = Some(progress.played);
        }
        Ok(item)
    }

    pub fn local(&self, profile: &Path) -> Result<(Item, OriginalPlayback, String)> {
        let dir = self.dir(profile);
        let lease = transfer_lock(&dir)?;
        lease
            .try_lock_shared()
            .context("This download is being updated.")?;
        let file = self.media_dir(profile)?.join("original");
        ensure!(
            !self.removed(profile)
                && matches!(self.integrity(profile)?, LocalIntegrity::Ready { .. }),
            "This download is incomplete or no longer available."
        );
        let item = self.item_with_progress(profile)?;
        let sub = dir.join("subtitles.vtt");
        let vtt = if sub.is_file() {
            fs::read_to_string(&sub)?
        } else {
            String::new()
        };
        let external = self.uses_sidecar();
        let local_url = |path: &Path| {
            Url::from_file_path(path).map_err(|_| anyhow::anyhow!("Invalid download path."))
        };
        let mut source = self.local_source();
        source.path = Some(file.to_string_lossy().into_owned());
        let req = OriginalPlayback {
            remote_bitrate_limit: None,
            remote_connection: false,
            seekable: true,
            frame_rate: self.source.frame_rate(),
            url: local_url(&file)?,
            subtitle_track: source
                .media_streams
                .iter()
                .flatten()
                .find(|s| s.kind == "Subtitle" && s.index == self.subtitle)
                .cloned(),
            source,
            session: uuid::Uuid::new_v4().to_string(),
            item: item.id.clone(),
            audio_index: if self.quality == DownloadQuality::Original {
                self.audio
            } else {
                None
            },
            subtitle_index: if external {
                (!vtt.is_empty()).then_some(self.subtitle).flatten()
            } else if self.quality == DownloadQuality::Original {
                self.subtitle
            } else {
                None
            },
            external_subtitle: if external && !vtt.is_empty() {
                Some(local_url(&sub)?)
            } else {
                None
            },
            format: self.format.clone(),
            resume: crate::timeline::seconds_from_ticks(item.position()),
            audio_only: item.kind == "Audio",
            reporter: None,
            _live: None,
            _offline: Some(std::sync::Arc::new(lease)),
        };
        Ok((item, req, vtt))
    }
    pub fn progress(&self, profile: &Path, ticks: u64, played: bool) -> Result<()> {
        let dir = self.progress_dir(profile);
        fs::create_dir_all(&dir)?;
        let _lock = progress_lock(&dir)?;
        let saved: Progress = preferences::load(&dir.join("progress.json"))?;
        let pending: Progress = preferences::load(&dir.join("pending.json"))?;
        let data = Progress {
            ticks,
            played: played || saved.played || pending.played,
            revision: uuid::Uuid::new_v4().to_string(),
        };
        preferences::save(&dir.join("pending.json"), &data)?;
        preferences::save(&dir.join("progress.json"), &data)
    }
}

// A progressive transcode can lack Content-Length. Reject partial MP4 boxes and
// responses that contain no initialized video file or media payload.
fn validate_mp4(path: &Path, length: u64) -> Result<()> {
    use std::io::{Seek, SeekFrom};

    let mut file = File::open(path)?;
    let mut movie = false;
    let mut media = false;
    let mut offset = 0;
    while offset < length {
        let mut header = [0; 8];
        file.read_exact(&mut header)
            .context("Incomplete MP4 download")?;
        let mut size = u64::from(u32::from_be_bytes(header[..4].try_into()?));
        let mut header_size = 8;
        if size == 1 {
            let mut large_size = [0; 8];
            file.read_exact(&mut large_size)
                .context("Incomplete MP4 download")?;
            size = u64::from_be_bytes(large_size);
            header_size = 16;
        } else if size == 0 {
            size = length - offset;
        }
        ensure!(
            size >= header_size && size <= length - offset,
            "Incomplete MP4 download."
        );
        movie |= &header[4..] == b"moov" && size > header_size;
        media |= &header[4..] == b"mdat" && size > header_size;
        offset += size;
        file.seek(SeekFrom::Start(offset))?;
    }
    ensure!(
        movie && media,
        "Jellyfin did not return a playable MP4 download."
    );
    Ok(())
}

fn transfer_lock(dir: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("download.lock"))?)
}

fn metadata_lock(dir: &Path) -> Result<File> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("metadata.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn progress_lock(dir: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("progress.lock"))?;
    f.lock()?;
    Ok(f)
}

fn downloadable_source<'a>(item: &'a Item, choice: &MediaChoice) -> Result<&'a Source> {
    ensure!(
        item.can_download != Some(false),
        "Jellyfin disallows downloading this title."
    );
    let source = item
        .detail_source(choice.source.as_deref())
        .context("The selected download source is unavailable.")?;
    ensure!(
        !source.id.is_empty()
            && !source.requires_opening
            && !source.is_infinite_stream
            && item.kind != "TvChannel",
        "This source has no downloadable original."
    );
    if item.showcase_source.as_deref() == Some(&source.id) {
        ensure!(
            source.uhd_disc(),
            "This edition no longer reports a qualifying UHD Blu-ray source."
        );
    }
    Ok(source)
}

impl Server {
    pub fn add_download(&self, item: &Item, choice: &MediaChoice) -> Result<Download> {
        self.add_download_with_quality(item, choice, DownloadQuality::Original)
    }

    pub fn add_download_with_quality(
        &self,
        item: &Item,
        choice: &MediaChoice,
        quality: DownloadQuality,
    ) -> Result<Download> {
        self.add_download_with_codec(item, choice, quality, DownloadQuality::DEFAULT_CODEC)
    }

    pub fn add_download_with_codec(
        &self,
        item: &Item,
        choice: &MediaChoice,
        quality: DownloadQuality,
        codec: TranscodeCodec,
    ) -> Result<Download> {
        self.queue_download(item, choice, quality, codec, false, None)
    }

    pub(crate) fn add_auto_download(
        &self,
        item: &Item,
        choice: &MediaChoice,
        replaces: Option<String>,
    ) -> Result<Download> {
        self.queue_download(
            item,
            choice,
            DownloadQuality::Original,
            DownloadQuality::DEFAULT_CODEC,
            true,
            replaces,
        )
    }

    fn queue_download(
        &self,
        item: &Item,
        choice: &MediaChoice,
        quality: DownloadQuality,
        codec: TranscodeCodec,
        automatic: bool,
        replaces: Option<String>,
    ) -> Result<Download> {
        self.ensure_origin(item)?;
        let item = self.item(&item.id)?;
        self.queue_resolved_download(item, choice, quality, codec, automatic, replaces)
    }

    pub(crate) fn queue_resolved_download(
        &self,
        mut item: Item,
        choice: &MediaChoice,
        quality: DownloadQuality,
        codec: TranscodeCodec,
        automatic: bool,
        replaces: Option<String>,
    ) -> Result<Download> {
        self.ensure_origin(&item)?;
        let profile = self.profile_path()?;
        let mut source = downloadable_source(&item, choice)?.clone();
        ensure!(
            quality.supports_source(&item, &source, codec),
            "The selected quality is unavailable for “{}”.",
            item.name
        );

        let root = profile.parent().context("Invalid download profile.")?;
        let _queue_lock = download_accounts::lock(root)?;
        let key = quality.storage_key(&source.id, codec);
        let profiles = download_accounts::profiles(&profile)?;
        let mut existing: Option<Download> = None;
        for physical in &profiles {
            let path = physical.join("downloads").join(&key).join("metadata.json");
            if let Some(record) = Download::load_at(&path, physical, &profile)?
                && existing
                    .as_ref()
                    .is_none_or(|prior| record.priority(&profile) > prior.priority(&profile))
            {
                existing = Some(record);
            }
        }
        // Co-locate new renditions with an existing edition's progress journal.
        let physical = if let Some(record) = &existing {
            record.storage_profile(&profile)
        } else {
            profiles
                .iter()
                .find(|path| {
                    DownloadQuality::ALL.iter().any(|quality| {
                        [TranscodeCodec::H264, TranscodeCodec::H265]
                            .iter()
                            .any(|codec| {
                                path.join("downloads")
                                    .join(quality.storage_key(&source.id, *codec))
                                    .is_dir()
                            })
                    })
                })
                .unwrap_or(&profile)
        };
        let folder = physical.join("downloads").join(key);
        fs::create_dir_all(&folder)?;
        let _metadata = metadata_lock(&folder)?;
        let path = folder.join("metadata.json");
        let mut queued = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as u64;
        let requeue_lock = if path.is_file() {
            let mut record: Download = serde_json::from_reader(File::open(&path)?)?;
            record.storage_profile = Some(physical.to_owned());
            record.restore_owner(&profile);
            if automatic || !record.removed(&profile) {
                if !automatic && record.automatic {
                    record.automatic = false;
                    preferences::save(&path, &record)?;
                }
                return Ok(record);
            }
            // A removed copy has no bytes to resume. Keep its progress journal,
            // but rebuild the metadata from the new source and track selection.
            let lock = transfer_lock(&folder)?;
            lock.try_lock().context("This download is still in use.")?;
            queued = queued.max(record.queued.saturating_add(1));
            Some(lock)
        } else {
            None
        };
        source.path = None;
        self.apply_series_defaults(&item, &mut source)?;
        let audio = source.selected_audio(choice.audio)?;
        let format = format!(
            "{} · {}",
            source
                .container
                .as_deref()
                .unwrap_or("unknown")
                .to_ascii_uppercase(),
            audio
                .and_then(|track| track.codec.as_deref())
                .unwrap_or("no audio")
                .to_ascii_uppercase()
        );
        let audio = audio.and_then(|track| track.index);
        let subtitle = choice
            .subtitle
            .or(source.default_subtitle_stream_index)
            .and_then(|index| source.subtitle_track(index))
            .and_then(|track| track.index);
        item.media_sources = Some(vec![source.clone()]);
        let format = match quality {
            DownloadQuality::Original => format,
            _ if audio.is_some() => format!("MP4 · {} · AAC", codec.label()),
            _ => format!("MP4 · {}", codec.label()),
        };
        let destination = current_download_destination(&profile)?;
        if (physical != profile || requeue_lock.is_some())
            && let Some(destination) = &destination
        {
            prepare_download_destination(physical, destination)?;
        }
        let download = Download {
            quality,
            codec,
            automatic,
            pinned: false,
            storage_profile: Some(physical.to_owned()),
            replaces,
            destination,
            item,
            source,
            subtitle,
            audio,
            format,
            queued,
        };
        preferences::save(&path, &download)?;
        if requeue_lock.is_some() {
            download.set_paused(&profile, false)?;
            fs::remove_file(folder.join("removed"))?;
        }
        Ok(download)
    }

    fn download_request(&self, download: &Download) -> Result<RequestBuilder> {
        if download.quality == DownloadQuality::Original {
            return Ok(self.get(&["Items", &download.source.id, "Download"]));
        }
        let (width, height, bitrate) = download.quality.video_limits(download.codec, &download.source)
            .context("This source cannot use the selected download quality. Choose another quality from Details.")?;
        // Jellyfin keys the progressive output file by device and play session.
        // Give every conversion its own session so a prior rendition cannot be reused.
        let session = uuid::Uuid::new_v4().to_string();
        let mut request = self
            .get(&["Videos", &download.item.id, "stream.mp4"])
            .query(&[
                ("mediaSourceId", download.source.id.as_str()),
                ("deviceId", self.config.installation_id.as_str()),
                ("playSessionId", session.as_str()),
                ("static", "false"),
                ("videoCodec", download.codec.jellyfin_name()),
                ("audioCodec", "aac"),
                ("enableAutoStreamCopy", "false"),
                ("allowVideoStreamCopy", "false"),
                ("allowAudioStreamCopy", "false"),
            ])
            .query(&[
                ("maxWidth", width),
                ("maxHeight", height),
                ("videoBitRate", bitrate),
                ("audioBitRate", AUDIO_BITRATE),
                ("maxAudioChannels", 2),
                ("maxVideoBitDepth", 8),
            ]);
        if download.quality == DownloadQuality::SourceCompressed
            && let Some(index) = download_video(&download.source).and_then(|stream| stream.index)
        {
            request = request.query(&[("videoStreamIndex", index)]);
        }
        if let Some(index) = download.audio {
            request = request.query(&[("audioStreamIndex", index)]);
        }
        if let Some(index) = download
            .subtitle_track()
            .filter(|track| track.bitmap_subtitle())
            .and_then(|track| track.index)
        {
            request = request
                .query(&[("subtitleStreamIndex", index)])
                .query(&[("subtitleMethod", "Encode")]);
        }
        Ok(request)
    }

    pub fn transfer(&self, d: &Download, state: &Transfer) -> Result<()> {
        self.transfer_download(d, state).with_context(|| {
            if let Some(codec) = d.transcode_codec() {
                format!("Could not save the {} {} download. For a conversion error, check the Jellyfin transcode log or choose the other codec in Settings and queue a new download from Details.", d.quality.label(), codec.label())
            } else {
                "Could not save the original download.".into()
            }
        })
    }

    fn transfer_download(&self, d: &Download, state: &Transfer) -> Result<()> {
        let profile = self.profile_path()?;
        self.ensure_origin(&d.item)?;
        let dir = d.dir(&profile);
        let lock = transfer_lock(&dir)?;
        lock.try_lock()
            .context("Another RustyFin window is downloading this version.")?;
        let mut record: Download = serde_json::from_reader(File::open(dir.join("metadata.json"))?)?;
        record.storage_profile.clone_from(&d.storage_profile);
        record.restore_owner(&profile);
        let d = &record;
        if d.removed(&profile) || d.paused(&profile) {
            return Ok(());
        }
        if d.ready(&profile) {
            return Ok(());
        }
        let media = d.media_dir(&profile)?;
        create_directory(&media).context("Could not create the media folder for this download.")?;
        let part = media.join("partial");
        let meta = dir.join("partial.json");
        let prior: PartialFile = preferences::load(&meta)?;
        let existing = fs::metadata(&part).map_or(0, |m| m.len());
        let get = || -> Result<_> {
            Ok(self
                .download_request(d)?
                .timeout(Duration::from_secs(24 * 3600))
                .header(ACCEPT_ENCODING, "identity"))
        };
        let mut req = get()?;
        let resume =
            d.quality == DownloadQuality::Original && existing > 0 && prior.validator.is_some();
        if let Some(tag) = prior.validator.as_ref().filter(|_| resume) {
            req = req
                .header(RANGE, format!("bytes={existing}-"))
                .header(IF_RANGE, tag);
        }
        let mut response = req.send().map_err(|e| e.without_url())?;
        let validator = |response: &reqwest::blocking::Response| {
            response
                .headers()
                .get(ETAG)
                .and_then(|v| v.to_str().ok())
                .filter(|s| !s.starts_with("W/"))
                .or_else(|| response.headers().get(LAST_MODIFIED)?.to_str().ok())
                .map(str::to_owned)
        };
        let range_total = |response: &reqwest::blocking::Response| -> Option<u64> {
            if !resume || validator(response) != prior.validator {
                return None;
            }
            let range = response
                .headers()
                .get(CONTENT_RANGE)?
                .to_str()
                .ok()?
                .strip_prefix("bytes ")?;
            let (start, rest) = range.split_once('-')?;
            let (end, total) = rest.split_once('/')?;
            let total = total.parse::<u64>().ok()?;
            (start.parse::<u64>().ok()? == existing
                && existing < total
                && end.parse::<u64>().ok()?.checked_add(1) == Some(total)
                && response
                    .content_length()
                    .is_none_or(|size| size == total - existing))
            .then_some(total)
        };
        let mut ranged_total = None;
        if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            ranged_total = range_total(&response);
        }
        if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
            || (response.status() == reqwest::StatusCode::PARTIAL_CONTENT && ranged_total.is_none())
        {
            response = get()?.send().map_err(|e| e.without_url())?;
            ensure!(
                response.status() != reqwest::StatusCode::PARTIAL_CONTENT,
                "The server returned a partial file to a full download request."
            );
        }
        let mut response = response
            .error_for_status()
            .map_err(|e| e.without_url())
            .with_context(|| {
                format!(
                    "Jellyfin could not deliver the {} download.",
                    d.quality.label()
                )
            })?;
        let partial = ranged_total.is_some();
        let offset = if partial { existing } else { 0 };
        let total = ranged_total
            .or_else(|| response.content_length())
            .or(d.expected_size());
        let validator = validator(&response);
        state.total.store(total.unwrap_or(0), Ordering::Relaxed);
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(partial)
            .truncate(!partial)
            .open(&part)?;
        preferences::save(&meta, &PartialFile { validator })?;
        let mut received = offset;
        state.received.store(received, Ordering::Relaxed);
        let mut buf = vec![0; 256 * 1024];
        while !state.pause.load(Ordering::Acquire) {
            let n = response
                .read(&mut buf)
                .context(crate::downloads::attempt::InterruptedTransfer)?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            received += n as u64;
            state.received.store(received, Ordering::Relaxed);
        }
        file.sync_all()?;
        drop(file);
        if state.pause.load(Ordering::Acquire) {
            return Ok(());
        }
        ensure!(
            expected_bytes(received, total, d.expected_size()),
            "Download is incomplete or its size differs from the selected file."
        );
        if d.quality != DownloadQuality::Original {
            validate_mp4(&part, received)?;
        }
        if let Some(index) = d.subtitle
            && d.subtitle_track().is_some_and(|track| {
                !track.bitmap_subtitle()
                    && (d.uses_sidecar()
                        || d.source
                            .media_streams
                            .iter()
                            .flatten()
                            .any(|s| s.kind == "Video" && s.is_dolby_vision()))
            })
        {
            let captions = self.captions(&d.item.id, &d.source.id, index)?;
            fs::write(dir.join("subtitles.vtt"), captions)?;
        }
        if let Some(art) = d.item.art(ArtKind::Poster)
            && let Ok(bytes) = self.artwork(&art)
            && !bytes.is_empty()
        {
            fs::write(dir.join("cover.jpg"), bytes)?;
        }
        if d.item.kind == "Audio"
            && let Ok(lines) = self.lyrics(&d.item.id)
            && !lines.is_empty()
        {
            preferences::save(&dir.join("lyrics.json"), &lines)?;
        }
        fs::rename(part, media.join("original"))?;
        Ok(())
    }
    pub fn sync_downloads(&self, downloads: &[Download]) -> Result<()> {
        let profile = self.profile_path()?;
        for d in downloads {
            self.ensure_origin(&d.item)?;
            let dir = d.progress_dir(&profile);
            let path = dir.join("pending.json");
            if !path.is_file() {
                continue;
            }
            let sync_lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(dir.join("sync.lock"))?;
            if sync_lock.try_lock().is_err() || !path.is_file() {
                continue;
            }
            let value: Progress = preferences::load(&path)?;
            self.post(&["UserItems", &d.item.id, "UserData"])
                .query(&[("userId", self.user_id()?)])
                .json(&json!({"PlaybackPositionTicks":value.ticks,"Played":value.played}))
                .send()
                .and_then(|r| r.error_for_status())
                .map_err(|e| e.without_url())?;
            let _lock = progress_lock(&dir)?;
            if path.is_file() && preferences::load::<Progress>(&path)? == value {
                preferences::save(&dir.join("progress.json"), &value)?;
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod download_tests {
    use super::*;

    #[test]
    fn download_renditions_reuse_offline_progress_without_reusing_transcode_sessions() -> Result<()>
    {
        let temp = tempfile::tempdir()?;
        let storage = preferences::StorageRoots {
            data: temp.path().join("profile"),
            cache: temp.path().join("cache"),
        };
        let server = Server::new(
            "http://127.0.0.1:1/jellyfin",
            ClientConfig {
                device_name: "Test".into(),
                installation_id: "test".into(),
                app_version: "0.1.0".into(),
                storage,
            },
        )?;
        let mut download: Download = serde_json::from_value(json!({
            "item": {"Id":"film","Name":"Film","Type":"Movie","RunTimeTicks":10_000_000},
            "source": {"Id":"selected-cut","Size":123_456},
            "audio":3, "format":"MKV", "queued":0
        }))?;
        assert_eq!(download.quality, DownloadQuality::Original);
        let original = download.clone();
        let legacy_preferences: preferences::Preferences = serde_json::from_value(json!({}))?;
        assert_eq!(
            legacy_preferences.download_transcode_codec,
            TranscodeCodec::H265
        );
        assert_eq!(legacy_preferences.transcode_codec, TranscodeCodec::H264);
        download.quality = DownloadQuality::P1080;
        let high = server.download_request(&download)?.build()?;
        let h264 = download.clone();
        download.codec = TranscodeCodec::H265;
        let hevc = server.download_request(&download)?.build()?;
        assert_eq!(
            download.local_source().media_streams.unwrap()[0]
                .codec
                .as_deref(),
            Some("hevc")
        );
        assert_eq!(h264.transcode_codec(), Some(TranscodeCodec::H264));
        assert_ne!(h264.storage_key(), download.storage_key());
        download.quality = DownloadQuality::P720;
        let medium = server.download_request(&download)?.build()?;
        let query = |r: &reqwest::blocking::Request| {
            r.url()
                .query_pairs()
                .into_owned()
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        assert_eq!(high.url().path(), "/jellyfin/Videos/film/stream.mp4");
        let (high, medium) = (query(&high), query(&medium));
        assert_eq!(high["mediaSourceId"], "selected-cut");
        assert_eq!(high["audioStreamIndex"], "3");
        assert_eq!(high["maxHeight"], "1080");
        assert_eq!(high["videoCodec"], "h264");
        assert_eq!(query(&hevc)["videoCodec"], "hevc");
        assert_eq!(medium["videoBitRate"], "2000000");
        assert_eq!(medium["maxHeight"], "720");
        assert_ne!(high["playSessionId"], medium["playSessionId"]);
        assert_eq!(original.expected_size(), Some(123_456));
        assert_eq!(download.expected_size(), None);
        assert_ne!(original.dir(temp.path()), download.dir(temp.path()));
        let mut compressed = download.clone();
        compressed.quality = DownloadQuality::SourceCompressed;
        assert!(server.download_request(&compressed).is_err());
        compressed.source.media_streams = Some(vec![Stream {
            kind: "Video".into(),
            index: Some(1),
            width: Some(3840),
            height: Some(1600),
            bitrate: Some(42_000_000),
            ..Default::default()
        }]);
        let request = server.download_request(&compressed)?.build()?;
        let params = query(&request);
        assert_eq!(
            (params["maxWidth"].as_str(), params["maxHeight"].as_str()),
            ("3840", "1600")
        );
        assert_eq!(params["videoStreamIndex"], "1");
        assert_eq!(params["videoCodec"], "hevc");
        assert_eq!(params["videoBitRate"], "16900000");
        assert_eq!(params["allowVideoStreamCopy"], "false");
        assert_ne!(compressed.storage_key(), original.storage_key());
        assert_ne!(compressed.storage_key(), download.storage_key());
        assert_eq!(
            compressed.progress_dir(temp.path()),
            original.progress_dir(temp.path())
        );
        compressed.source.media_streams.as_mut().unwrap()[0].bitrate = Some(20_000_000);
        assert!(server.download_request(&compressed).is_ok());
        compressed.codec = TranscodeCodec::H264;
        assert!(server.download_request(&compressed).is_err());
        download.progress(temp.path(), 5_000_000, false)?;
        assert_eq!(
            original.item_with_progress(temp.path())?.position(),
            5_000_000
        );
        Ok(())
    }

    #[test]
    fn original_download_obeys_permission_and_selected_edition_independently_of_direct_play() {
        let mut item: Item = serde_json::from_value(
            json!({"Id":"film","Name":"Film","Type":"Movie","CanDownload":true,"MediaSources":[
                {"Id":"first","SupportsDirectPlay":true},{"Id":"second","SupportsDirectPlay":false}
            ]}),
        )
        .unwrap();
        let choice = MediaChoice {
            source: Some("second".into()),
            ..Default::default()
        };
        assert_eq!(downloadable_source(&item, &choice).unwrap().id, "second");
        item.can_download = Some(false);
        assert!(downloadable_source(&item, &choice).is_err());
    }
    #[test]
    fn saved_copy_matches_account_edition_and_complete_file() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("east");
        let mut saved: Download = serde_json::from_value(serde_json::json!({
            "item": serde_json::json!({"Id":"same", "Name":"East title", "Type":"Movie"}),
            "source": {"Id": "cut", "Size": 4},
            "format": "MKV",
            "queued": 0,
        }))
        .unwrap();
        saved.restore_owner(&profile);
        let mut title = saved.item.clone();
        let dir = saved.dir(&profile);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("original"), [0; 3]).unwrap();
        let records = [saved];
        assert!(Download::saved_copy(&records, &profile, &title, SavedEdition::Any).is_none());
        fs::write(dir.join("original"), [0; 4]).unwrap();
        assert!(
            Download::saved_copy(&records, &profile, &title, SavedEdition::Require("cut"))
                .is_some()
        );
        assert!(
            Download::saved_copy(&records, &profile, &title, SavedEdition::Require("other"))
                .is_none()
        );
        assert!(
            Download::saved_copy(&records, &profile, &title, SavedEdition::Prefer("other"))
                .is_some()
        );
        title.origin = Some("west".into());
        assert!(Download::saved_copy(&records, &profile, &title, SavedEdition::Any).is_none());
    }
}
