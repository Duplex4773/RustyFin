use super::*;
use crate::jellyfin::formats::Formats;
use crate::jellyfin::offline::{Download, DownloadQuality, Transfer};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

pub(super) use rustyfin_core::downloads::activity::FileStatus as DownloadFile;
use rustyfin_core::downloads::{
    self, Coordinator, SeriesDownloadPlan, SyncRule,
    activity::{ActivityHistory, TransferRate},
    attempt::TransferOutcome,
    library::group_ready_downloads,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum DownloadCategory {
    #[default]
    All,
    Movies,
    Series,
}

impl DownloadCategory {
    pub(super) const ALL: [(Self, &'static str); 3] = [
        (Self::All, "All"),
        (Self::Movies, "Movies"),
        (Self::Series, "Shows"),
    ];
}

#[derive(Default, PartialEq)]
struct DownloadScan {
    titles: HashMap<String, usize>,
    files: HashMap<String, DownloadFile>,
    formats: HashMap<String, Formats>,
    posters: HashMap<String, PathBuf>,
}

const ACTIVITY_FILE: &str = "download-activity-cleared.json";

#[derive(Default)]
pub(super) struct Downloads {
    pub records: Vec<Download>,
    pub profile: Option<PathBuf>,
    pub active: Option<(String, Arc<Transfer>)>,
    worker: Option<Task<()>>,
    retry_after: Option<Instant>,
    pub rules: Vec<SyncRule>,
    rule_job: Option<Task<()>>,
    coordinator: Coordinator,
    pub(super) cancel: Arc<std::sync::atomic::AtomicBool>,
    sync: Option<Task<()>>,
    pub notice: String,
    pub playing: Option<Download>,
    pub queue: std::collections::VecDeque<Download>,
    scan: DownloadScan,
    availability_job: Option<Task<()>>,
    pub activity_open: bool,
    pub(super) cancel_confirmation: Option<(String, u64)>,
    cleared: ActivityHistory,
    rate: TransferRate,
}

impl Downloads {
    pub fn set_activity_open(&mut self, open: bool) {
        self.activity_open = open;
        if !open {
            self.cancel_confirmation = None;
        }
    }

    pub fn file(&self, key: &str) -> Option<DownloadFile> {
        self.scan.files.get(key).copied()
    }

    pub fn has_ready_titles(&self) -> bool {
        !self.scan.titles.is_empty()
    }

    pub fn saved_formats(&self, item: &Item) -> Option<Formats> {
        self.scan.formats.get(&item.id).cloned()
    }

    pub fn cover(&self, item: &Item) -> Option<&Path> {
        self.scan.posters.get(&item.id).map(PathBuf::as_path)
    }

    pub fn activity_cleared(&self, key: &str, download: &Download) -> bool {
        self.cleared.is_cleared(key, download)
    }

    pub fn rate_mb(&self) -> f64 {
        self.rate.bytes_per_second() / 1_000_000.
    }

    fn clear_completed(&mut self) -> Result<()> {
        let Some(profile) = &self.profile else {
            return Ok(());
        };
        let cleared = self.cleared.with_completed_cleared(
            &self.records,
            self.active.as_ref().map(|(key, _)| key.as_str()),
            |key, _| self.file(key),
        );
        preferences::save(&profile.join(ACTIVITY_FILE), &cleared)?;
        self.cleared = cleared;
        Ok(())
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some((_, state)) = &self.active {
            state.pause.store(true, Ordering::Release);
        }
    }
}
impl Library {
    pub(super) fn downloads_for(&self, item: &Item) -> usize {
        if self.owns_download_scope(item) {
            self.downloads
                .scan
                .titles
                .get(&item.id)
                .copied()
                .unwrap_or(0)
        } else {
            0
        }
    }

    pub(super) fn can_play_title(&self, item: &Item) -> bool {
        !self.is_offline(Some(item)) || self.downloads_for(item) > 0
    }

    pub(super) fn download_gallery(&self) -> (Vec<Item>, usize) {
        gallery_items(
            &self.downloads.records,
            &self.downloads.scan,
            self.state.download_category,
        )
    }

    pub(super) fn clear_completed_activity(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.downloads.clear_completed() {
            self.downloads.notice = format!("Could not clear completed activity. {e}");
        }
        cx.notify();
    }

    pub(super) fn choose_download_destination(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(profile) = self.downloads.profile.clone() else {
            return;
        };
        let current = self.prefs.download_destination.clone();
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose download folder".into()),
        });
        cx.spawn_in(w, async move |view, cx| {
            let destination = async {
                let Some(path) = selected.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                let profile = profile.clone();
                cx.background_executor()
                    .spawn(async move {
                        crate::jellyfin::offline::prepare_download_destination(&profile, &path)?;
                        Ok::<_, anyhow::Error>(Some(path))
                    })
                    .await
            }
            .await;
            let _ = view.update(cx, |s, cx| {
                if s.downloads.profile.as_ref() != Some(&profile)
                    || s.prefs.download_destination != current
                {
                    return;
                }
                match destination {
                    Ok(Some(path)) => {
                        s.update_settings(cx, |settings| {
                            settings.download_destination = Some(path)
                        });
                    }
                    Ok(None) => {}
                    Err(error) => {
                        s.message = format!("Could not use this download folder. {error:#}");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn open_downloads(&mut self) {
        self.downloads = Downloads::default();
        if let Some(server) = &self.server
            && let Ok(path) = server.profile_path()
        {
            match Download::list(&path) {
                Ok(rows) => self.downloads.records = rows,
                Err(e) => {
                    self.downloads.notice = format!("Could not read the download library. {e}")
                }
            }
            match downloads::load_rules(&path) {
                Ok(rules) => self.downloads.rules = rules,
                Err(e) => self.downloads.notice = e.to_string(),
            }
            self.downloads.cleared =
                preferences::load(&path.join(ACTIVITY_FILE)).unwrap_or_default();
            self.downloads.scan = scan_downloads(&self.downloads.records, &path);
            self.state.wall.picks.dirty = true;
            self.downloads.profile = Some(path);
        }
    }
    pub(super) fn enqueue_download(
        &mut self,
        item: Item,
        choice: MediaChoice,
        quality: DownloadQuality,
        codec: crate::jellyfin::TranscodeCodec,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.owns_download_scope(&item) {
            self.message = "Switch to this title’s Jellyfin profile to download it.".into();
            cx.notify();
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        self.retryable_work(
            w,
            cx,
            move || server.add_download_with_codec(&item, &choice, quality, codec),
            |s, record, w, cx| {
                s.update_download_record(record);
                s.show_download_activity();
                s.download_tick(w, cx);
                Ok(())
            },
        );
    }
    fn update_download_record(&mut self, record: Download) {
        let key = record.storage_key();
        if let Some(current) = self
            .downloads
            .records
            .iter_mut()
            .find(|d| d.storage_key() == key)
        {
            *current = record;
        } else {
            self.downloads.records.push(record);
        }
    }

    pub(super) fn set_download_pinned(
        &mut self,
        d: Download,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.downloads.profile.clone() else {
            return;
        };
        let pinned = !d.pinned();
        self.retryable_work(
            w,
            cx,
            move || d.set_pinned(&profile, pinned),
            |s, record, _, _| {
                s.update_download_record(record);
                s.downloads.coordinator.rules_changed();
                Ok(())
            },
        );
    }

    pub(super) fn remove_download(
        &mut self,
        download: Download,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.downloads.profile.clone() else {
            return;
        };
        self.retryable_work(
            w,
            cx,
            move || {
                download.remove_local(&profile).with_context(|| {
                    format!(
                        "Could not remove the download for “{}”.",
                        download.item.name
                    )
                })
            },
            |_, (), w, cx| {
                use gpui_component::{WindowExt as _, notification::Notification};
                w.push_notification(Notification::success("Download removed."), cx);
                Ok(())
            },
        );
    }

    pub(super) fn confirm_transfer_cancellation(
        &mut self,
        download: Download,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = download.storage_key();
        if self.downloads.cancel_confirmation.take() != Some((key.clone(), download.queued)) {
            return;
        }
        cx.notify();
        if self
            .downloads
            .active
            .as_ref()
            .is_some_and(|(active, _)| active == &key)
            || matches!(self.downloads.file(&key), Some(DownloadFile::Complete(_)))
        {
            return;
        }
        let Some(profile) = &self.downloads.profile else {
            return;
        };
        // Prevent the scheduler from starting a queued transfer while removal runs.
        if let Err(error) = download.set_paused(profile, true) {
            self.downloads.notice = format!("Could not cancel the download. {error}");
            return;
        }
        self.remove_download(download, w, cx);
    }

    pub(super) fn toggle_download(
        &mut self,
        d: &Download,
        paused: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = &self.downloads.profile else {
            return;
        };
        if let Err(e) = d.set_paused(path, paused) {
            self.downloads.notice = e.to_string();
            return;
        }
        if paused
            && let Some((id, transfer)) = &self.downloads.active
            && id == &d.storage_key()
        {
            transfer.pause.store(true, Ordering::Release);
        }
        self.downloads.notice.clear();
        self.download_tick(w, cx);
        cx.notify();
    }
    pub(super) fn rule(
        &mut self,
        series: &Item,
        limit: usize,
        specials: bool,
        cleanup_finished: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = &self.downloads.profile else {
            return;
        };
        match downloads::save_rule_with_cleanup(
            path,
            &self.downloads.rules,
            series,
            limit,
            specials,
            cleanup_finished,
        ) {
            Ok(rules) => {
                self.downloads.rules = rules;
                self.downloads.coordinator.rules_changed();
            }
            Err(e) => self.downloads.notice = e.to_string(),
        }
        cx.notify();
    }
    pub(super) fn queue_download_group(
        &mut self,
        parent: Item,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.owns_download_scope(&parent) {
            self.message = "Switch to this title’s Jellyfin profile to download it.".into();
            cx.notify();
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        let cancel = self.downloads.cancel.clone();
        self.work(
            w,
            cx,
            move || downloads::enqueue_group(&server, &parent, &cancel),
            |s, (records, result), w, cx| {
                s.downloads.records = records;
                s.show_download_activity();
                s.download_tick(w, cx);
                result
            },
        );
    }

    pub(super) fn enqueue_series_download(
        &mut self,
        series: &Item,
        plan: Arc<SeriesDownloadPlan>,
        quality: DownloadQuality,
        codec: crate::jellyfin::TranscodeCodec,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.owns_download_scope(series) {
            self.message = "Switch to this title’s Jellyfin profile to download it.".into();
            cx.notify();
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        let cancel = self.downloads.cancel.clone();
        self.retryable_work(
            w,
            cx,
            move || plan.enqueue(&server, quality, codec, &cancel),
            |s, (records, result), w, cx| {
                s.downloads.records = records;
                s.show_download_activity();
                s.download_tick(w, cx);
                result
            },
        );
    }

    fn show_download_activity(&mut self) {
        self.popup_menu = None;
        self.downloads.set_activity_open(true);
    }
    fn discover_downloads(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.downloads.rules.is_empty() || self.downloads.rule_job.is_some() {
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        let rules = self.downloads.rules.clone();
        let cancel = self.downloads.cancel.clone();
        if !self.downloads.coordinator.begin_rules(Instant::now()) {
            return;
        }
        let task = cx
            .background_executor()
            .spawn(async move { downloads::refresh_rules(&server, &rules, &cancel) });
        self.downloads.rule_job = Some(cx.spawn_in(w, async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |s, cx| {
                s.downloads.rule_job = None;
                match result {
                    Ok(records) => s.downloads.records = records,
                    Err(e) => s.downloads.notice = format!("Download rules will retry. {e}"),
                }
                cx.notify();
            });
        }));
    }
    pub(super) fn download_tick(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.refresh_download_availability(w, cx);
        if let Some((_, transfer)) = &self.downloads.active {
            self.downloads
                .rate
                .sample(Instant::now(), transfer.received.load(Ordering::Relaxed));
            if self.downloads.activity_open {
                cx.notify();
            }
        }
        if self.is_offline(None) {
            return;
        }
        self.discover_downloads(w, cx);
        let (Some(path), Some(server)) = (self.downloads.profile.as_ref(), self.server.clone())
        else {
            return;
        };
        let pending = self.downloads.coordinator.progress_to_sync(
            self.downloads.sync.is_some(),
            Instant::now(),
            &self.downloads.records,
            path,
        );
        if !pending.is_empty() {
            let client = server.clone();
            let work = cx
                .background_executor()
                .spawn(async move { client.sync_downloads(&pending) });
            self.downloads.sync = Some(cx.spawn_in(w, async move |view, cx| {
                let synced = work.await;
                let _ = view.update(cx, |s, cx| {
                    s.downloads.sync = None;
                    if synced.is_ok() && s.downloads.rules.iter().any(|r| r.cleanup_finished) {
                        s.downloads.coordinator.rules_changed();
                    }
                    if synced.is_err() {
                        s.downloads.notice = "Watch progress is saved locally. Sync will retry when Jellyfin is available.".into();
                    }
                    cx.notify();
                });
            }));
        }
        if self.downloads.active.is_some()
            || self
                .downloads
                .retry_after
                .is_some_and(|t| Instant::now() < t)
        {
            return;
        }
        let Some(d) = downloads::next_transfer(&self.downloads.records, path).cloned() else {
            return;
        };
        if self
            .downloads
            .cancel_confirmation
            .as_ref()
            .is_some_and(|(key, _)| *key == d.storage_key())
        {
            self.downloads.cancel_confirmation = None;
        }
        if self.downloads.retry_after.take().is_some() {
            self.downloads.notice.clear();
        }
        let state = Arc::new(Transfer::default());
        self.downloads.rate = TransferRate::default();
        self.downloads.active = Some((d.storage_key(), state.clone()));
        let owner = path.clone();
        let profile = owner.clone();
        let target = d.clone();
        let transfer = state.clone();
        let work = cx.background_executor().spawn(async move {
            downloads::attempt::transfer_attempt(&server, &target, &profile, &transfer)
        });
        self.downloads.worker = Some(cx.spawn_in(w, async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |s, cx| {
                if s.downloads.profile.as_ref() != Some(&owner)
                    || !s
                        .downloads
                        .active
                        .as_ref()
                        .is_some_and(|(_, current)| Arc::ptr_eq(current, &state))
                {
                    return;
                }
                s.downloads.active = None;
                s.downloads.rate = TransferRate::default();
                match result {
                    Ok(TransferOutcome::Retry { after, error }) => {
                        s.downloads.retry_after = Some(Instant::now() + after);
                        s.downloads.notice = format!("{} will retry. {error:#}", d.item.name);
                    }
                    Ok(TransferOutcome::Failed(error)) | Err(error) => {
                        s.downloads.notice = format!("{} · {error:#}", d.item.name);
                    }
                    Ok(TransferOutcome::Complete) => {
                        if s.downloads.rules.iter().any(|r| {
                            r.cleanup_finished && d.item.series_id.as_deref() == Some(&r.series)
                        }) {
                            s.downloads.coordinator.rules_changed();
                        }
                    }
                    Ok(TransferOutcome::Paused) => {}
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn refresh_download_availability(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(profile) = self.downloads.profile.clone() else {
            return;
        };
        if self.downloads.availability_job.is_some()
            || (self.downloads.records.is_empty() && self.downloads.scan.files.is_empty())
        {
            return;
        }
        let records = self.downloads.records.clone();
        let observed = profile.clone();
        let work = cx
            .background_executor()
            .spawn(async move { scan_downloads(&records, &observed) });
        self.downloads.availability_job = Some(cx.spawn_in(w, async move |view, cx| {
            let available = work.await;
            let _ = view.update(cx, |s, cx| {
                if s.downloads.profile.as_ref() == Some(&profile) {
                    s.downloads.availability_job = None;
                    if s.downloads.scan != available {
                        s.downloads.scan = available;
                        s.state.wall.picks.dirty = true;
                        if matches!(s.state.screen, Screen::Downloads) {
                            s.state.wall.invalidate();
                        }
                        cx.notify();
                    }
                }
            });
        }));
    }
    pub(super) fn play_download(&mut self, d: Download, w: &mut Window, cx: &mut Context<Self>) {
        self.open_download_playback(d, None, w, cx);
    }

    pub(super) fn open_download_playback(
        &mut self,
        d: Download,
        resume: Option<(
            rustyfin_core::session::ResumeState,
            rustyfin_core::session::ResumeCheckpoint,
        )>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = &self.downloads.profile else {
            return;
        };
        let result = d.local(profile);
        let lyrics = preferences::load(&d.dir(profile).join("lyrics.json")).unwrap_or_default();
        let result = result.and_then(|(item, original, vtt)| {
            let adjustments = if resume.is_some() {
                self.controls.adjustments
            } else {
                Default::default()
            };
            let mut request = PlayRequest::try_from(original)?;
            if let Some((position, checkpoint)) = resume {
                request.restore_position(position);
                request.resume_checkpoint = checkpoint;
            } else {
                request.rewind_resume(self.prefs.playback.resume_rewind);
            }
            let mut prefs = self.prefs.clone();
            if request
                .subtitle_track
                .as_ref()
                .is_some_and(|t| t.bitmap_subtitle() && !t.is_external)
            {
                prefs.video.windows_dolby = false;
            }
            crate::player::prepare_route(&mut request, crate::player::playback_output(w), &prefs);
            self.stop();
            self.controls = Default::default();
            self.controls.choice = crate::jellyfin::MediaChoice {
                source: Some(request.source.id.clone()),
                audio: request.audio_index,
                subtitle: Some(request.subtitle_index.unwrap_or(-1)),
            };
            self.controls.lyrics = lyrics;
            self.controls.adjustments = adjustments;
            if request.route.native_profile().is_some() {
                self.controls.captions = super::captions::Captions::parse(&vtt);
            }
            request.allow_passthrough = self.prefs.playback.passthrough;
            request.subtitle_size = self.prefs.playback.subtitle_size;
            self.playing = Some(item);
            self.downloads.playing = Some(d);
            self.downloads.coordinator.started(Instant::now());
            self.start_player(request, w, cx)?;
            if let Some(player) = &self.player {
                player.apply_adjustments(adjustments);
            }
            Ok(())
        });
        if let Err(e) = result {
            self.message = format!("{e:#}");
        }
        cx.notify();
    }
    pub(super) fn queue_offline_group(
        &mut self,
        from: &Download,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = &self.downloads.profile else {
            return;
        };
        let mut queue = downloads::offline_group(&self.downloads.records, from, profile);
        if let Some(first) = queue.pop_front() {
            self.play_download(first, w, cx);
            self.downloads.queue = queue;
        }
    }
    pub(super) fn refresh_download_rules_for(&mut self, item: &Item) {
        if item.series_id.as_ref().is_some_and(|series| {
            self.downloads
                .rules
                .iter()
                .any(|rule| &rule.series == series && rule.cleanup_finished)
        }) {
            self.downloads.coordinator.rules_changed();
        }
    }

    pub(super) fn checkpoint_download(&mut self, ticks: u64, ended: bool, force: bool) {
        if let (Some(d), Some(profile)) = (&self.downloads.playing, &self.downloads.profile)
            && let Err(e) = self.downloads.coordinator.checkpoint(
                d,
                profile,
                ticks,
                ended,
                force,
                Instant::now(),
            )
        {
            self.downloads.notice = format!("Could not save offline progress. {e}");
        }
        if force
            && self.downloads.playing.is_some()
            && matches!(self.state.screen, Screen::Downloads)
        {
            self.state.wall.refresh_resume();
        }
    }
}

// Called once per gallery load on the background executor. Read the same
// rendition-independent journal as playback, including unsynchronised seeks.
pub(super) fn continue_offline(
    records: Vec<Download>,
    category: DownloadCategory,
    profile: &Path,
) -> Option<Download> {
    records
        .into_iter()
        .filter(|d| match category {
            DownloadCategory::Movies => d.item.kind == "Movie",
            DownloadCategory::Series => d.item.kind == "Episode",
            DownloadCategory::All => matches!(d.item.kind.as_str(), "Movie" | "Episode"),
        })
        .filter_map(|mut d| {
            if !d.playable_on_disk(profile) {
                return None;
            }
            d.item = d.item_with_progress(profile).ok()?;
            let position = d.item.position();
            if position == 0
                || d.item
                    .run_time_ticks
                    .is_some_and(|n| n > 0 && position >= n)
                || d.item.user_data.as_ref().and_then(|data| data.played) == Some(true)
            {
                return None;
            }
            let date = d
                .item
                .user_data
                .as_ref()
                .and_then(|data| data.last_played_date.clone());
            Some(((d.has_pending_progress(profile), date, d.queued), d))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, download)| download)
}

pub(super) fn copy_formats(record: &Download) -> Formats {
    // A transcoded file cannot inherit the original's technical badges.
    if record.quality != DownloadQuality::Original {
        return Formats::from_streams(&[], false);
    }
    match record.source.media_streams.as_deref() {
        Some(streams) if !streams.is_empty() => {
            Formats::from_streams(streams, record.item.kind == "Audio")
        }
        _ => record.item.file_formats(Some(&record.source.id)),
    }
}

fn scan_downloads(records: &[Download], profile: &Path) -> DownloadScan {
    let mut scan = DownloadScan::default();
    let mut seen = HashSet::new();
    for record in records {
        let Some(file) = record.file_status(profile) else {
            continue;
        };
        scan.files.insert(record.storage_key(), file);
        if !matches!(file, DownloadFile::Complete(_)) {
            continue;
        }
        // Each saved rendition contributes to the group, but count a title only once.
        let group = record.item.series_id.as_ref().unwrap_or(&record.item.id);
        scan.formats
            .entry(group.clone())
            .or_default()
            .merge_episode(&record.item, copy_formats(record));
        if !seen.insert(&record.item.id) {
            continue;
        }
        let title = &record.item;
        let cover = record.dir(profile).join("cover.jpg");
        let has_cover = cover.is_file();
        for id in [
            Some(&title.id),
            title.series_id.as_ref(),
            title.season_id.as_ref(),
            title.album_id.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            *scan.titles.entry(id.clone()).or_insert(0) += 1;
            if has_cover {
                scan.posters
                    .entry(id.clone())
                    .or_insert_with(|| cover.clone());
            }
        }
    }
    scan
}

fn gallery_items(
    records: &[Download],
    scan: &DownloadScan,
    category: DownloadCategory,
) -> (Vec<Item>, usize) {
    let complete = records.iter().filter(|download| {
        matches!(
            scan.files.get(&download.storage_key()),
            Some(DownloadFile::Complete(_))
        )
    });
    let mut files = 0;
    let titles = group_ready_downloads(complete)
        .into_iter()
        .filter(|group| match category {
            DownloadCategory::All => true,
            DownloadCategory::Movies => group.is_movie(),
            DownloadCategory::Series => group.is_show(),
        })
        .map(|group| {
            files += group.copies.len();
            group.title
        })
        .collect();
    (titles, files)
}

#[cfg(test)]
mod tests {
    use super::{
        ACTIVITY_FILE, Download, DownloadCategory, Downloads, TransferRate, gallery_items,
        scan_downloads,
    };
    use std::{
        fs,
        time::{Duration, Instant},
    };

    fn record(id: &str, kind: &str, series: Option<&str>) -> Download {
        serde_json::from_value(serde_json::json!({
            "item": {
                "Id": id, "Name": id, "Type": kind,
                "SeriesId": series, "SeriesName": series.map(|_| "A saved show"),
                "SeriesPrimaryImageTag": series.map(|_| "cover-tag"),
            },
            "source": { "Id": id, "Size": 4 },
            "format": "MKV",
            "queued": 1,
        }))
        .unwrap()
    }

    #[test]
    fn offline_spotlight_requires_a_ready_unfinished_copy_in_the_chosen_category() {
        use super::continue_offline;
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let movie = record("film", "Movie", None);
        let episode = record("episode", "Episode", Some("series"));
        let picks =
            |category| continue_offline(vec![movie.clone(), episode.clone()], category, profile);
        movie.progress(profile, 80_000_000, false).unwrap();
        assert!(picks(DownloadCategory::All).is_none());
        fs::write(movie.dir(profile).join("original"), [0; 4]).unwrap();
        assert_eq!(
            picks(DownloadCategory::Movies).unwrap().item.position(),
            80_000_000
        );
        assert!(picks(DownloadCategory::Series).is_none());
        episode.progress(profile, 0, false).unwrap();
        fs::write(episode.dir(profile).join("original"), [0; 4]).unwrap();
        assert!(picks(DownloadCategory::Series).is_none());
        episode.progress(profile, 20_000_000, false).unwrap();
        assert_eq!(picks(DownloadCategory::Series).unwrap().item.id, "episode");
        movie.progress(profile, 0, true).unwrap();
        fs::write(episode.dir(profile).join("original"), [0; 3]).unwrap();
        assert!(picks(DownloadCategory::All).is_none());
    }

    #[test]
    fn saved_series_badges_only_describe_complete_local_files() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let mut records = [
            record("one", "Episode", Some("series")),
            record("two", "Episode", Some("series")),
        ];
        for (download, (height, number)) in records.iter_mut().zip([(2160, 1), (1080, 2)]) {
            download.item.parent_index_number = Some(1);
            download.item.index_number = Some(number);
            download.source.media_streams = Some(
                serde_json::from_value(serde_json::json!([{
                    "Type":"Video", "Codec":"hevc", "Height":height, "VideoRange":"HDR10"
                }]))
                .unwrap(),
            );
            fs::create_dir_all(download.dir(profile)).unwrap();
        }
        fs::write(records[0].dir(profile).join("original"), [0; 4]).unwrap();
        let scan = scan_downloads(&records, profile);
        assert_eq!(
            scan.formats["series"].labels().collect::<Vec<_>>(),
            ["4K", "HDR10", "HEVC"]
        );
        fs::write(records[1].dir(profile).join("original"), [0; 4]).unwrap();
        let scan = scan_downloads(&records, profile);
        let series = &scan.formats["series"];
        assert!(series.mixed());
        assert_eq!(series.episode_formats().count(), 2);
        assert!(series.episode_formats().any(
            |(f, n)| f.resolution.as_deref() == Some("1080p") && n.iter().copied().eq([(1, 2)])
        ));
    }

    #[test]
    fn gallery_groups_playable_episodes_and_keeps_queued_titles_out() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let records = vec![
            record("one", "Episode", Some("show")),
            record("two", "Episode", Some("show")),
            record("Movie", "Movie", None),
            record("Queued movie", "Movie", None),
            record("Truncated movie", "Movie", None),
        ];
        for download in &records[..3] {
            let path = download.dir(profile);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("original"), [0; 4]).unwrap();
        }
        let path = records[4].dir(profile);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("original"), [0; 3]).unwrap();
        let scan = scan_downloads(&records, profile);
        let (titles, files) = gallery_items(&records, &scan, DownloadCategory::All);
        assert_eq!(files, 3);
        assert_eq!(
            titles.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["show", "Movie"]
        );
        assert_eq!(titles[0].kind, "Series");
        assert_eq!(
            titles[0].image_tags.as_ref().unwrap()["Primary"],
            "cover-tag"
        );
        assert_eq!(scan.titles["show"], 2);
        assert_eq!(
            gallery_items(&records, &scan, DownloadCategory::Movies).0[0].id,
            "Movie"
        );
        assert_eq!(
            gallery_items(&records, &scan, DownloadCategory::Series).0[0].id,
            "show"
        );
    }

    #[test]
    fn clearing_activity_survives_reopen_and_preserves_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path();
        let movie = record("Movie", "Movie", None);
        let queued = record("Queued", "Movie", None);
        let path = movie.dir(profile);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("original"), [0; 4]).unwrap();
        let mut state = Downloads::default();
        state.records = vec![movie.clone(), queued.clone()];
        state.profile = Some(profile.to_path_buf());
        state.scan = scan_downloads(&state.records, profile);
        state.clear_completed().unwrap();
        state.cleared = crate::preferences::load(&profile.join(ACTIVITY_FILE)).unwrap();
        assert!(state.activity_cleared(&movie.storage_key(), &movie));
        assert!(!state.activity_cleared(&queued.storage_key(), &queued));
        assert!(state.scan == scan_downloads(&state.records, profile));
        assert_eq!(fs::read(path.join("original")).unwrap(), [0; 4]);
        let mut replacement = movie.clone();
        replacement.queued += 1;
        assert!(!state.activity_cleared(&replacement.storage_key(), &replacement));
    }

    #[test]
    fn transfer_rate_uses_new_bytes_after_resuming() {
        let t = Instant::now();
        let mut rate = TransferRate::default();
        rate.sample(t, 0);
        rate.sample(t + Duration::from_secs(1), 50_000_000);
        assert_eq!(rate.bytes_per_second(), 0.);
        rate.sample(t + Duration::from_secs(3), 56_000_000);
        assert_eq!(rate.bytes_per_second(), 3_000_000.);
        rate.sample(t + Duration::from_secs(4), 56_000_000);
        assert_eq!(rate.bytes_per_second(), 0.);
    }
}
