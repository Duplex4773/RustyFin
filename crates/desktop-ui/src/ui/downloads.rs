use super::*;
use crate::jellyfin::offline::{Download, DownloadQuality, Transfer};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};

use rustyfin_core::downloads::{self, Coordinator, SyncRule};
#[derive(Default)]
pub(super) struct Downloads {
    pub records: Vec<Download>,
    pub profile: Option<PathBuf>,
    pub active: Option<(String, Arc<Transfer>)>,
    worker: Option<Task<()>>,
    pub rules: Vec<SyncRule>,
    rule_job: Option<Task<()>>,
    coordinator: Coordinator,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    sync: Option<Task<()>>,
    pub notice: String,
    pub playing: Option<Download>,
    pub queue: std::collections::VecDeque<Download>,
    available: HashMap<String, usize>,
    availability_job: Option<Task<()>>,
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
            self.downloads.available.get(&item.id).copied().unwrap_or(0)
        } else {
            0
        }
    }

    pub(super) fn can_play_title(&self, item: &Item) -> bool {
        !self.is_offline(Some(item)) || self.downloads_for(item) > 0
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
            self.downloads.profile = Some(path);
            self.downloads.available = ready_titles(
                &self.downloads.records,
                self.downloads.profile.as_deref().unwrap(),
            );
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
                s.navigate(Screen::Downloads, w, cx);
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
                s.navigate(Screen::Downloads, w, cx);
                result
            },
        );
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
        if self.downloads.active.is_some() {
            if matches!(self.state.screen, Screen::Downloads) {
                cx.notify();
            }
            return;
        }
        let Some(d) = downloads::next_transfer(&self.downloads.records, path).cloned() else {
            return;
        };
        let state = Arc::new(Transfer::default());
        self.downloads.active = Some((d.storage_key(), state.clone()));
        let target = d.clone();
        let work = cx
            .background_executor()
            .spawn(async move { server.transfer(&target, &state) });
        self.downloads.worker = Some(cx.spawn_in(w, async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |s, cx| {
                s.downloads.active = None;
                if let Err(e) = result {
                    if let Some(p) = &s.downloads.profile {
                        let _ = d.set_paused(p, true);
                    }
                    s.downloads.notice = format!("{} · {e:#}", d.item.name);
                } else if s.downloads.profile.as_ref().is_some_and(|p| d.ready(p))
                    && s.downloads.rules.iter().any(|r| {
                        r.cleanup_finished && d.item.series_id.as_deref() == Some(&r.series)
                    })
                {
                    s.downloads.coordinator.rules_changed();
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
        if self.downloads.availability_job.is_some() || self.downloads.records.is_empty() {
            return;
        }
        let records = self.downloads.records.clone();
        let observed = profile.clone();
        let work = cx
            .background_executor()
            .spawn(async move { ready_titles(&records, &observed) });
        self.downloads.availability_job = Some(cx.spawn_in(w, async move |view, cx| {
            let available = work.await;
            let _ = view.update(cx, |s, cx| {
                if s.downloads.profile.as_ref() == Some(&profile) {
                    s.downloads.availability_job = None;
                    if s.downloads.available != available {
                        s.downloads.available = available;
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
            crate::player::prepare_route(&mut request, crate::player::sdr_output(w), &prefs);
            self.stop();
            self.controls = Default::default();
            self.controls.choice = crate::jellyfin::MediaChoice {
                source: Some(request.source.id.clone()),
                audio: request.audio_index,
                subtitle: Some(request.subtitle_index.unwrap_or(-1)),
            };
            self.controls.lyrics = lyrics;
            self.controls.speed = 1.;
            self.controls.zoom = 1.;
            if request.route.native_profile().is_some() {
                self.controls.captions = super::captions::Captions::parse(&vtt);
            }
            request.allow_passthrough = self.prefs.playback.passthrough;
            request.subtitle_size = self.prefs.playback.subtitle_size;
            self.playing = Some(item);
            self.downloads.playing = Some(d);
            self.downloads.coordinator.started(Instant::now());
            self.start_player(request, w, cx)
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
    }
}

fn ready_titles(records: &[Download], profile: &std::path::Path) -> HashMap<String, usize> {
    use crate::jellyfin::offline::LocalIntegrity;
    let mut seen = HashSet::new();
    let mut counts = HashMap::new();
    for record in records {
        if record.removed(profile)
            || !matches!(record.integrity(profile), Ok(LocalIntegrity::Ready { .. }))
            || !seen.insert(&record.item.id)
        {
            continue;
        }
        let title = &record.item;
        for id in [
            Some(&title.id),
            title.series_id.as_ref(),
            title.season_id.as_ref(),
            title.album_id.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            *counts.entry(id.clone()).or_insert(0) += 1;
        }
    }
    counts
}
