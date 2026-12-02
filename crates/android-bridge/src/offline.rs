use super::{BridgeError, Client, Prepared, Selection, Title, TitleKey, action};
use anyhow::Result;
use rustyfin_core::{
    downloads::{self, SyncRule},
    jellyfin::{
        MediaChoice, Server,
        offline::{Download, DownloadQuality, Transfer},
    },
    preferences,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(Clone)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) struct LocalMedia {
    pub download: Download,
    pub profile: PathBuf,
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
    pub paused: bool,
    pub resume_seconds: f64,
    pub quality: String,
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum DownloadRendition {
    Original,
    P1080,
    P720,
}

impl From<DownloadQuality> for DownloadRendition {
    fn from(quality: DownloadQuality) -> Self {
        match quality {
            DownloadQuality::Original => Self::Original,
            DownloadQuality::P1080 => Self::P1080,
            DownloadQuality::P720 => Self::P720,
        }
    }
}

impl From<DownloadRendition> for DownloadQuality {
    fn from(rendition: DownloadRendition) -> Self {
        match rendition {
            DownloadRendition::Original => Self::Original,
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
    download: Download,
    state: Transfer,
}

#[uniffi::export]
impl DownloadTransfer {
    pub fn key(&self) -> DownloadKey {
        download_key(&self.download)
    }

    pub fn pause_transfer(&self) {
        self.state.pause.store(true, Ordering::Release);
    }

    pub fn run(&self) -> Result<(), BridgeError> {
        action(
            (|| {
                let profile = self.server.profile_path()?;
                if !self.state.pause.load(Ordering::Acquire) && !self.download.paused(&profile) {
                    self.server.transfer(&self.download, &self.state)?;
                }
                Ok(())
            })(),
            "Could not download this rendition.",
        )
    }
}

fn find(profile: &Path, matches: impl Fn(&Download) -> bool) -> Result<Download> {
    Download::list(profile)?
        .into_iter()
        .find(|d| matches(d) && !d.removed(profile))
        .ok_or_else(|| anyhow::anyhow!("Download unavailable"))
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
}

#[uniffi::export]
impl Client {
    pub fn saved_downloads(&self, origin: String) -> Result<Vec<SavedDownload>, BridgeError> {
        let (_, profile) = self.download_owner(&origin)?;
        action(
            (|| {
                Download::list(&profile)?
                    .into_iter()
                    .filter(|d| !d.removed(&profile))
                    .map(|d| {
                        let item = d.item_with_progress(&profile)?;
                        Ok(SavedDownload {
                            key: download_key(&d),
                            resume_seconds: item.position() as f64 / 10_000_000.0,
                            title: item.into(),
                            ready: d.ready(&profile),
                            paused: d.paused(&profile),
                            quality: d.quality.label().into(),
                        })
                    })
                    .collect()
            })(),
            "Could not read saved downloads.",
        )
    }

    pub fn download_options(
        &self,
        key: TitleKey,
        selection: Selection,
    ) -> Result<Vec<DownloadOption>, BridgeError> {
        let server = self.owner(Some(&key.origin))?;
        action(
            (|| {
                let item = server.item(&key.id)?;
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
                        estimated_bytes: quality.estimate_bytes(&item, source),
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
        let (server, _) = self.download_owner(&key.origin)?;
        action(
            (|| {
                let item = server.item(&key.id)?;
                if matches!(item.kind.as_str(), "Series" | "Season") {
                    anyhow::ensure!(matches!(rendition, DownloadRendition::Original));
                    downloads::enqueue_group(&server, &item, &AtomicBool::new(false))?.1?;
                } else {
                    server.add_download_with_quality(&item, &selection.into(), rendition.into())?;
                }
                Ok(())
            })(),
            "Could not queue the download.",
        )
    }

    pub fn set_download_paused(&self, key: DownloadKey, paused: bool) -> Result<(), BridgeError> {
        let (_, profile) = self.download_owner(&key.origin)?;
        action(
            find(&profile, |d| {
                d.storage_key() == key.storage_key && d.source.id == key.source
            })
            .and_then(|d| d.set_paused(&profile, paused)),
            "Could not change the download state.",
        )
    }

    pub fn set_series_sync(&self, key: TitleKey, limit: u32) -> Result<(), BridgeError> {
        let (server, profile) = self.download_owner(&key.origin)?;
        action(
            (|| {
                let item = server.item(&key.id)?;
                anyhow::ensure!(item.kind == "Series");
                let rules: Vec<SyncRule> = preferences::load(&profile.join("sync-rules.json"))?;
                downloads::save_rule(&profile, &rules, &item, limit as usize, false)?;
                self.downloads
                    .lock()
                    .unwrap()
                    .entry(key.origin)
                    .or_default()
                    .rules_changed();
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
        Ok(
            downloads::next_transfer(&records, &profile).map(|download| {
                Arc::new(DownloadTransfer {
                    server,
                    download: download.clone(),
                    state: Transfer::default(),
                })
            }),
        )
    }

    pub fn maintain_downloads(&self, origin: String, sync_now: bool) -> Result<(), BridgeError> {
        let (server, profile) = self.download_owner(&origin)?;
        let (refresh, sync) = {
            let mut all = self.downloads.lock().unwrap();
            let scheduler = all.entry(origin).or_default();
            let now = Instant::now();
            (
                !sync_now && scheduler.begin_rules(now),
                scheduler.begin_sync(now) || sync_now,
            )
        };
        let synced = sync.then(|| {
            action(
                (|| {
                    let pending = downloads::pending(&Download::list(&profile)?, &profile);
                    server.sync_downloads(&pending)
                })(),
                "Could not sync offline progress with its Jellyfin account.",
            )
        });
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
        synced.transpose().map(|_| ())
    }

    pub fn prepare_download(&self, key: DownloadKey) -> Result<Arc<Prepared>, BridgeError> {
        let (_, profile) = self.download_owner(&key.origin)?;
        let download = action(
            find(&profile, |d| {
                d.storage_key() == key.storage_key && d.source.id == key.source
            }),
            "Could not find this download.",
        )?;
        prepare_local(download, profile, false)
    }

    pub fn prepare_next_download(&self, key: TitleKey) -> Result<Arc<Prepared>, BridgeError> {
        let (_, profile) = self.download_owner(&key.origin)?;
        let download = action(
            find(&profile, |d| d.item.id == key.id && d.ready(&profile)),
            "Could not find the next downloaded episode.",
        )?;
        prepare_local(download, profile, true)
    }
}

impl Client {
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

fn prepare_local(
    download: Download,
    profile: PathBuf,
    from_beginning: bool,
) -> Result<Arc<Prepared>, BridgeError> {
    action(
        (|| {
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
                stream_policy: None,
                playback_defaults: super::destinations::load_preferences(&profile)?.into(),
                title: item.into(),
                chapters,
                previous,
                segments: vec![],
                next,
                offline: Some(LocalMedia { download, profile }),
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
