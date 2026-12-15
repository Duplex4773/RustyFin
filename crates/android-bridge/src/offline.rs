use super::{BridgeError, Client, Prepared, Selection, Title, TitleKey, action};
use anyhow::Result;
use rustyfin_core::{
    downloads::{
        self, SyncRule,
        activity::{ActivityHistory, FileStatus, TransferRate},
        attempt::TransferOutcome,
        library::group_ready_downloads,
    },
    jellyfin::{
        MediaChoice, Server, TranscodeCodec,
        offline::{Download, DownloadQuality, SavedEdition, Transfer},
    },
    preferences,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(Clone)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) struct LocalMedia {
    pub download: Download,
    pub profile: PathBuf,
    pub owner: Server,
}

#[derive(uniffi::Record)]
pub struct DownloadKey {
    pub origin: String,
    pub source: String,
    pub storage_key: String,
}

fn download_key(download: &Download) -> DownloadKey {
    DownloadKey {
        origin: download.item.origin.clone().unwrap_or_default(),
        source: download.source.id.clone(),
        storage_key: download.storage_key(),
    }
}

#[derive(uniffi::Record)]
pub struct SavedDownload {
    pub key: DownloadKey,
    pub title: Title,
    pub ready: bool,
    pub damaged: bool,
    pub destination_available: bool,
    pub show_in_activity: bool,
    pub paused: bool,
    pub automatic: bool,
    pub pinned: bool,
    pub resume_seconds: f64,
    pub quality: String,
    pub format: super::presentation::VideoFormat,
    pub codec: Option<DownloadCodec>,
    pub edition: Option<String>,
    pub series_id: Option<String>,
    pub series_name: Option<String>,
    pub season_id: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

#[derive(uniffi::Record)]
pub struct SavedDownloadGroup {
    pub id: String,
    pub name: String,
    pub movie: bool,
    pub show: bool,
    pub episode_count: Option<u32>,
    pub copies: Vec<DownloadKey>,
}

#[derive(uniffi::Record)]
pub struct DownloadLibrarySnapshot {
    pub downloads: Vec<SavedDownload>,
    pub groups: Vec<SavedDownloadGroup>,
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum DownloadCodec {
    H264,
    H265,
}

#[derive(Clone, Default, uniffi::Record)]
pub struct SeriesDownloads {
    pub limit: u32,
    pub specials: bool,
    pub cleanup_finished: bool,
}

impl SeriesDownloads {
    pub(crate) fn load(profile: &Path, id: &str) -> Result<Self> {
        Ok(downloads::load_rules(profile)?
            .into_iter()
            .find(|rule| rule.series == id)
            .map(|rule| Self {
                limit: rule.limit as u32,
                specials: rule.specials,
                cleanup_finished: rule.cleanup_finished,
            })
            .unwrap_or_default())
    }
}

impl From<TranscodeCodec> for DownloadCodec {
    fn from(codec: TranscodeCodec) -> Self {
        match codec {
            TranscodeCodec::H264 => Self::H264,
            TranscodeCodec::H265 => Self::H265,
        }
    }
}

impl From<DownloadCodec> for TranscodeCodec {
    fn from(codec: DownloadCodec) -> Self {
        match codec {
            DownloadCodec::H264 => Self::H264,
            DownloadCodec::H265 => Self::H265,
        }
    }
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum DownloadRendition {
    Original,
    SourceCompressed,
    P1080,
    P720,
}

impl From<DownloadQuality> for DownloadRendition {
    fn from(quality: DownloadQuality) -> Self {
        match quality {
            DownloadQuality::Original => Self::Original,
            DownloadQuality::SourceCompressed => Self::SourceCompressed,
            DownloadQuality::P1080 => Self::P1080,
            DownloadQuality::P720 => Self::P720,
        }
    }
}

impl From<DownloadRendition> for DownloadQuality {
    fn from(rendition: DownloadRendition) -> Self {
        match rendition {
            DownloadRendition::Original => Self::Original,
            DownloadRendition::SourceCompressed => Self::SourceCompressed,
            DownloadRendition::P1080 => Self::P1080,
            DownloadRendition::P720 => Self::P720,
        }
    }
}

#[derive(uniffi::Record)]
pub struct DownloadOption {
    pub rendition: DownloadRendition,
    pub label: String,
    pub estimated_bytes: Option<u64>,
}

#[derive(uniffi::Object)]
pub struct DownloadTransfer {
    server: Server,
    profile: PathBuf,
    download: Download,
    state: Transfer,
    rate: Mutex<TransferRate>,
}

#[derive(uniffi::Record)]
pub struct DownloadProgress {
    pub received: u64,
    pub total: Option<u64>,
    pub bytes_per_second: u64,
}

#[derive(uniffi::Enum)]
pub enum DownloadRunOutcome {
    Complete,
    Paused,
    Failed,
    Retry { milliseconds: u64 },
}

#[uniffi::export]
impl DownloadTransfer {
    pub fn key(&self) -> DownloadKey {
        download_key(&self.download)
    }

    pub fn pause_transfer(&self) {
        self.state.pause.store(true, Ordering::Release);
    }

    // The same saved copy can be paused from either verified address.
    pub fn pause_if_requested(&self) {
        if self.download.paused(&self.profile) {
            self.pause_transfer();
        }
    }

    pub fn progress(&self) -> DownloadProgress {
        let total = self.state.total.load(Ordering::Relaxed);
        let received = self.state.received.load(Ordering::Relaxed);
        let mut rate = self.rate.lock().unwrap();
        rate.sample(Instant::now(), received);
        DownloadProgress {
            received,
            total: (total > 0).then_some(total),
            bytes_per_second: rate.bytes_per_second() as u64,
        }
    }

    pub fn run(&self) -> Result<DownloadRunOutcome, BridgeError> {
        let outcome = action(
            downloads::attempt::transfer_attempt(
                &self.server,
                &self.download,
                &self.profile,
                &self.state,
            ),
            "Could not download this rendition.",
        )?;
        Ok(match outcome {
            TransferOutcome::Complete => DownloadRunOutcome::Complete,
            TransferOutcome::Paused => DownloadRunOutcome::Paused,
            TransferOutcome::Failed(_) => DownloadRunOutcome::Failed,
            TransferOutcome::Retry { after, .. } => DownloadRunOutcome::Retry {
                milliseconds: after.as_millis() as u64,
            },
        })
    }
}

fn find(profile: &Path, matches: impl Fn(&Download) -> bool) -> Result<Download> {
    Download::list(profile)?
        .into_iter()
        .find(|d| matches(d) && !d.removed(profile))
        .ok_or_else(|| anyhow::anyhow!("Download unavailable"))
}

fn find_copy(profile: &Path, key: &DownloadKey) -> Result<Download> {
    find(profile, |d| {
        d.storage_key() == key.storage_key && d.source.id == key.source
    })
}

pub(super) fn saved_copy<'a>(
    records: &'a [Download], profile: &Path, key: &TitleKey, preferred: Option<&str>,
) -> Option<&'a Download> {
    let item = super::catalog_cache::title(profile, key, None).or_else(|| {
        let mut owned = records.iter().filter(|copy| copy.item.origin.as_ref() == Some(&key.origin));
        if let Some(copy) = owned.clone().find(|copy| copy.item.id == key.id) {
            return Some(copy.item.clone());
        }
        let (descendant, kind) = owned.find_map(|copy| {
            let item = &copy.item;
            if item.series_id.as_ref() == Some(&key.id) { Some((item, "Series")) }
            else if item.season_id.as_ref() == Some(&key.id) { Some((item, "Season")) }
            else { None }
        })?;
        let mut item = descendant.clone();
        item.id = key.id.clone();
        item.kind = kind.into();
        Some(item)
    })?;
    Download::saved_copy(records, profile, &item, preferred.map_or(SavedEdition::Any, SavedEdition::Prefer))
}

const DISMISSED_ACTIVITY: &str = "android-dismissed-downloads.json";

fn download_files(profile: &Path, item_id: Option<&str>) -> Result<Vec<(Download, FileStatus)>> {
    Ok(Download::list(profile)?
        .into_iter()
        .filter(|download| item_id.is_none_or(|id| download.item.id == id))
        .filter_map(|download| {
            let status = download.file_status(profile)?;
            (item_id.is_none() || matches!(status, FileStatus::Complete(_)))
                .then_some((download, status))
        })
        .collect())
}

impl Client {
    fn download_owner(&self, origin: &str) -> Result<(Server, PathBuf), BridgeError> {
        let server = self.owner(Some(origin))?;
        let profile = action(
            server.profile_path(),
            "Could not open the downloads directory.",
        )?;
        Ok((server, profile))
    }

    pub(crate) fn download_rows(
        &self,
        profile: &Path,
        item_id: Option<&str>,
    ) -> Result<Vec<SavedDownload>> {
        self.rows_from_files(profile, download_files(profile, item_id)?)
    }

    fn rows_from_files(
        &self,
        profile: &Path,
        files: Vec<(Download, FileStatus)>,
    ) -> Result<Vec<SavedDownload>> {
        let history: ActivityHistory =
            preferences::load(&profile.join(DISMISSED_ACTIVITY)).unwrap_or_default();
        files
            .into_iter()
            .map(|(download, status)| {
                let ready = matches!(status, FileStatus::Complete(_));
                let item = download.item_with_progress(profile)?;
                let key = download_key(&download);
                Ok(SavedDownload {
                    show_in_activity: !ready || !history.is_cleared(&key.storage_key, &download),
                    key,
                    resume_seconds: rustyfin_core::timeline::seconds_from_ticks(item.position()),
                    series_id: item.series_id.clone(),
                    series_name: item.series_name.clone(),
                    season_id: item.season_id.clone(),
                    season: item.parent_index_number,
                    episode: item.index_number,
                    title: self.title(item),
                    ready,
                    damaged: status == FileStatus::Incomplete,
                    destination_available: status != FileStatus::FolderUnavailable,
                    paused: status == FileStatus::Paused,
                    automatic: download.automatic(),
                    pinned: download.pinned(),
                    quality: download.quality.label().into(),
                    format: super::presentation::saved_format(&download),
                    codec: download.transcode_codec().map(Into::into),
                    edition: download.source.name,
                })
            })
            .collect()
    }
}

#[uniffi::export]
impl Client {
    pub fn saved_downloads(&self, origin: String) -> Result<Vec<SavedDownload>, BridgeError> {
        let (_, profile) = self.download_owner(&origin)?;
        action(
            self.download_rows(&profile, None),
            "Could not read saved downloads.",
        )
    }

    pub fn download_library(&self, origin: String) -> Result<DownloadLibrarySnapshot, BridgeError> {
        let (_, profile) = self.download_owner(&origin)?;
        action(
            (|| {
                let files = download_files(&profile, None)?;
                let groups =
                    group_ready_downloads(files.iter().filter_map(|(download, status)| {
                        matches!(status, FileStatus::Complete(_)).then_some(download)
                    }))
                    .into_iter()
                    .map(|group| {
                        let series = group.title.kind == "Series";
                        SavedDownloadGroup {
                            id: preferences::item_key(&format!(
                                "{}\0{}\0{}",
                                group.title.origin.as_deref().unwrap_or_default(),
                                group.title.kind,
                                group.title.id,
                            )),
                            name: group.title.name.clone(),
                            movie: group.is_movie(),
                            show: group.is_show(),
                            episode_count: series.then(|| group.title_count() as u32),
                            copies: group.copies.into_iter().map(download_key).collect(),
                        }
                    })
                    .collect();
                Ok(DownloadLibrarySnapshot {
                    downloads: self.rows_from_files(&profile, files)?,
                    groups,
                })
            })(),
            "Could not read the downloaded library.",
        )
    }

    pub fn clear_download_activity(
        &self, origin: String, active: Option<DownloadKey>,
    ) -> Result<(), BridgeError> {
        let (_, profile) = self.download_owner(&origin)?;
        action(
            (|| {
                let path = profile.join(DISMISSED_ACTIVITY);
                let history: ActivityHistory = preferences::load(&path).unwrap_or_default();
                let records = Download::list(&profile)?;
                // The worker may be using a verified alias of the selected address.
                let active = active.and_then(|key| {
                    let (_, active_profile) = self.download_owner(&key.origin).ok()?;
                    let active_record = find_copy(&active_profile, &key).ok()?;
                    records.iter().find(|copy| copy.storage_key() == key.storage_key
                        && copy.dir(&profile) == active_record.dir(&active_profile))?;
                    Some(key.storage_key)
                });
                let history = history.with_completed_cleared(&records, active.as_deref(), |_, d| {
                    d.file_status(&profile)
                });
                preferences::save(&path, &history)
            })(),
            "Could not clear download activity.",
        )
    }

    pub fn remove_download(&self, key: DownloadKey) -> Result<(), BridgeError> {
        let (_, profile) = self.download_owner(&key.origin)?;
        action(
            find_copy(&profile, &key).and_then(|d| d.remove_local(&profile)),
            "Could not remove this download. Close playback and check the storage location.",
        )
    }

    pub fn downloaded_artwork(&self, key: DownloadKey) -> Option<Vec<u8>> {
        let (_, profile) = self.download_owner(&key.origin).ok()?;
        let download = find_copy(&profile, &key).ok()?;
        fs::read(download.dir(&profile).join("cover.jpg")).ok()
    }

    pub fn download_options(
        &self,
        key: TitleKey,
        selection: Selection,
    ) -> Result<Vec<DownloadOption>, BridgeError> {
        let (server, profile) = self.download_owner(&key.origin)?;
        action(
            (|| {
                let item = server.item(&key.id)?;
                let codec =
                    super::destinations::load_preferences(&profile)?.download_transcode_codec;
                let choice: MediaChoice = selection.into();
                let Some(source) = item.detail_source(choice.source.as_deref()) else {
                    return Ok(Vec::new());
                };
                Ok(DownloadQuality::ALL
                    .into_iter()
                    .filter(|quality| quality.is_available_for(&item, &choice))
                    .map(|quality| DownloadOption {
                        rendition: quality.into(),
                        label: quality.label().into(),
                        estimated_bytes: quality.estimate_bytes_with_codec(&item, source, codec),
                    })
                    .collect())
            })(),
            "Could not check available download qualities.",
        )
    }

    pub fn queue_download(
        &self,
        key: TitleKey,
        selection: Selection,
        rendition: DownloadRendition,
    ) -> Result<(), BridgeError> {
        let (server, profile) = self.download_owner(&key.origin)?;
        action(
            (|| {
                let item = server.item(&key.id)?;
                if matches!(item.kind.as_str(), "Series" | "Season") {
                    anyhow::ensure!(matches!(rendition, DownloadRendition::Original));
                    downloads::enqueue_group(&server, &item, &AtomicBool::new(false))?.1?;
                } else {
                    let codec =
                        super::destinations::load_preferences(&profile)?.download_transcode_codec;
                    server.add_download_with_codec(
                        &item,
                        &selection.into(),
                        rendition.into(),
                        codec,
                    )?;
                }
                Ok(())
            })(),
            "Could not queue the download.",
        )
    }

    pub fn set_download_paused(&self, key: DownloadKey, paused: bool) -> Result<(), BridgeError> {
        let (_, profile) = self.download_owner(&key.origin)?;
        action(
            find_copy(&profile, &key).and_then(|d| d.set_paused(&profile, paused)),
            "Could not change the download state.",
        )
    }

    pub fn set_download_pinned(&self, key: DownloadKey, pinned: bool) -> Result<(), BridgeError> {
        let (_, profile) = self.download_owner(&key.origin)?;
        action(
            find_copy(&profile, &key)
                .and_then(|d| d.set_pinned(&profile, pinned))
                .map(|_| ()),
            "Could not change Keep offline.",
        )
    }

    pub fn set_series_sync(
        &self,
        key: TitleKey,
        settings: SeriesDownloads,
    ) -> Result<(), BridgeError> {
        let (server, profile) = self.download_owner(&key.origin)?;
        action(
            (|| {
                let item = server.item(&key.id)?;
                anyhow::ensure!(item.kind == "Series");
                let rules: Vec<SyncRule> = preferences::load(&profile.join("sync-rules.json"))?;
                downloads::save_rule_with_cleanup(
                    &profile,
                    &rules,
                    &item,
                    settings.limit as usize,
                    settings.specials,
                    settings.cleanup_finished,
                )?;
                self.refresh_download_rules(&key.origin);
                Ok(())
            })(),
            "Could not update the series download rule.",
        )
    }

    pub fn next_download(
        &self,
        origin: String,
    ) -> Result<Option<Arc<DownloadTransfer>>, BridgeError> {
        let (server, profile) = self.download_owner(&origin)?;
        let records = action(
            Download::list(&profile),
            "Could not read the download queue.",
        )?;
        let next = downloads::next_transfer(&records, &profile).cloned();
        Ok(next.map(|download| {
            Arc::new(DownloadTransfer {
                server,
                profile,
                download,
                state: Transfer::default(),
                rate: Mutex::default(),
            })
        }))
    }

    pub fn maintain_downloads(&self, origin: String, sync_now: bool) -> Result<(), BridgeError> {
        let (server, profile) = self.download_owner(&origin)?;
        let sync = self
            .downloads
            .lock()
            .unwrap()
            .entry(origin.clone())
            .or_default()
            .begin_sync(Instant::now())
            || sync_now;
        let synced = if sync {
            action(
                (|| {
                    let pending = downloads::pending(&Download::list(&profile)?, &profile);
                    server.sync_downloads(&pending)?;
                    Ok(!pending.is_empty())
                })(),
                "Could not sync offline progress with its Jellyfin account.",
            )?
        } else {
            false
        };
        if synced {
            self.refresh_download_rules(&origin);
        }
        let refresh = (!sync_now || synced)
            && self
                .downloads
                .lock()
                .unwrap()
                .entry(origin)
                .or_default()
                .begin_rules(Instant::now());
        if refresh {
            action(
                (|| {
                    let rules = downloads::load_rules(&profile)?;
                    downloads::refresh_rules(&server, &rules, &AtomicBool::new(false))?;
                    Ok(())
                })(),
                "Could not refresh series downloads.",
            )?;
        }
        Ok(())
    }

    pub fn download_finished(&self, origin: String) -> Result<(), BridgeError> {
        self.refresh_download_rules(&origin);
        self.maintain_downloads(origin, false)
    }

    pub fn prepare_download(&self, key: DownloadKey) -> Result<Arc<Prepared>, BridgeError> {
        let (owner, profile) = self.download_owner(&key.origin)?;
        let download = action(find_copy(&profile, &key), "Could not find this download.")?;
        prepare_local(download, owner, profile, false)
    }

    pub fn prepare_next_download(&self, key: TitleKey) -> Result<Arc<Prepared>, BridgeError> {
        let (owner, profile) = self.download_owner(&key.origin)?;
        let records = action(Download::list(&profile), "Could not read saved downloads.")?;
        let download = saved_copy(&records, &profile, &key, None)
            .ok_or_else(|| super::failure("Could not find the next downloaded episode."))?;
        prepare_local(download.clone(), owner, profile, true)
    }
}

impl Client {
    fn refresh_download_rules(&self, origin: &str) {
        self.downloads
            .lock()
            .unwrap()
            .entry(origin.into())
            .or_default()
            .rules_changed();
    }

    pub(crate) fn downloaded_episodes(&self, key: &TitleKey) -> Result<Vec<Title>, BridgeError> {
        let (_, profile) = self.download_owner(&key.origin)?;
        action(
            (|| {
                let records = Download::list(&profile)?;
                let playing = records
                    .iter()
                    .find(|d| d.item.id == key.id && d.ready(&profile))
                    .ok_or_else(|| anyhow::anyhow!("Download unavailable"))?;
                Ok(downloads::offline_group(&records, playing, &profile)
                    .into_iter()
                    .map(|d| Title::from(d.item))
                    .collect())
            })(),
            "Could not load downloaded episodes.",
        )
    }
}

pub(super) fn prepare_local(
    download: Download,
    owner: Server,
    profile: PathBuf,
    from_beginning: bool,
) -> Result<Arc<Prepared>, BridgeError> {
    action(
        (|| {
            anyhow::ensure!(download.playable_on_disk(&profile));
            let (item, mut request, _) = download.local(&profile)?;
            if from_beginning {
                request.resume = 0.0;
            }
            let (previous, next) = if item.kind == "Episode" {
                let group =
                    downloads::offline_group(&Download::list(&profile)?, &download, &profile);
                let at = group.iter().position(|d| d.item.id == item.id);
                let previous = at
                    .and_then(|at| at.checked_sub(1))
                    .and_then(|at| group.get(at));
                let next = at.and_then(|at| group.get(at + 1));
                (
                    previous.map(|d| Title::from(d.item.clone())),
                    next.map(|d| Title::from(d.item.clone())),
                )
            } else {
                (None, None)
            };
            let chapters = item.chapters.clone().unwrap_or_default();
            Ok(Arc::new(Prepared {
                request,
                online: None,
                transcode: None,
                playback_defaults: super::destinations::load_preferences(&profile)?.into(),
                title: item.into(),
                chapters,
                previous,
                segments: vec![],
                next,
                offline: Some(LocalMedia {
                    download,
                    profile,
                    owner,
                }),
                preference: None,
                warning: None,
            }))
        })(),
        "Could not open the downloaded file.",
    )
}

#[cfg(target_os = "android")]
pub(crate) fn checkpoint(
    coordinator: &mut downloads::Coordinator,
    local: &LocalMedia,
    position: f64,
    ended: bool,
    force: bool,
) -> Result<()> {
    coordinator.checkpoint(
        &local.download,
        &local.profile,
        rustyfin_core::timeline::ticks_from_seconds(position),
        ended,
        force,
        Instant::now(),
    )
}
