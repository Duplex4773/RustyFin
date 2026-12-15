//! Playback decisions for one title. Retain the rules across track and renderer changes.
use crate::jellyfin::{PlaybackEvent, PlaybackReporter, Segment};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
/// Keep one instance per logical title, including while its renderer is reattached.
pub struct SessionRules {
    watching_credits: bool,
    skipped: Option<u64>,
    outro_deadline: Option<(u64, f64)>,
    ended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndAction {
    Stop,
    Advance,
}

impl SessionRules {
    pub fn watch_credits(&mut self) {
        self.watching_credits = true;
    }
    pub fn watching_credits(&self) -> bool {
        self.watching_credits
    }
    pub fn offer_next_during_credits(
        &self,
        is_episode: bool,
        sleep_at_end: bool,
        position: f64,
        duration: f64,
        segments: &[Segment],
    ) -> bool {
        !self.ended
            && !self.watching_credits
            && is_episode
            && !sleep_at_end
            && in_credits(position, duration, segments)
    }
    pub fn mark_skipped(&mut self, start_ticks: u64) {
        self.skipped = Some(start_ticks);
    }
    pub fn outro_deadline(&self) -> Option<(u64, f64)> {
        self.outro_deadline
    }

    /// Consume completion for either an explicit next-title action or natural EOF.
    pub fn claim_end(&mut self) -> bool {
        !std::mem::replace(&mut self.ended, true)
    }
    pub fn on_end(&mut self, autoplay: bool, queued: bool, sleep: bool) -> Option<EndAction> {
        self.claim_end()
            .then_some(if !sleep && (autoplay || queued) {
                EndAction::Advance
            } else {
                EndAction::Stop
            })
    }
}

/// Position and pause state to carry across renderer or track changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResumeState {
    pub position: f64,
    pub paused: bool,
}

impl ResumeState {
    pub fn capture(seekable: bool, position: f64, paused: bool) -> Self {
        let position = if seekable && position.is_finite() {
            position.max(0.)
        } else {
            0.
        };
        Self { position, paused }
    }
}

/// A requested replacement keeps the previous playback report open until
/// the host confirms the new presentation or reopens the previous request.
pub struct StreamReplacement<T> {
    previous: T,
    reports: SessionReports,
    reported_position: f64,
    paused: bool,
    opened_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamReadiness {
    Opening,
    Presented,
    Failed,
}

impl<T> StreamReplacement<T> {
    pub fn new(
        previous: T,
        reports: SessionReports,
        resume: ResumeState,
        checkpoint: ResumeCheckpoint,
        opened_at: Instant,
    ) -> Self {
        Self {
            previous,
            reports,
            reported_position: checkpoint.position(resume.position),
            paused: resume.paused,
            opened_at,
        }
    }

    /// The caller supplies a presented frame for video or a ready audio output.
    pub fn readiness(&self, now: Instant, presented: bool, ended: bool) -> StreamReadiness {
        if presented {
            StreamReadiness::Presented
        } else if ended || now.saturating_duration_since(self.opened_at) >= Duration::from_secs(40)
        {
            StreamReadiness::Failed
        } else {
            StreamReadiness::Opening
        }
    }

    /// Submit this stop before observing reports from a confirmed replacement.
    /// Also use this if the viewer exits while the replacement is opening.
    pub fn finish_previous(mut self) -> Option<PendingReport> {
        self.reports.finish(self.reported_position, self.paused)
    }

    /// Reopen the previous request and return ownership of its still-active report.
    pub fn rollback(self) -> (T, SessionReports) {
        (self.previous, self.reports)
    }
}

pub fn sleep_due(at_end: bool, deadline: Option<Instant>, now: Instant) -> bool {
    at_end || deadline.is_some_and(|end| now >= end)
}

pub enum QueueAdvance<T, Local> {
    Stop,
    Online(T),
    Offline(Local),
    LookUpEpisode,
}

/// An explicit empty queue and an exhausted offline queue both end playback.
pub fn advance_queue<T, Local>(
    sleeping: bool,
    offline: bool,
    local: &mut std::collections::VecDeque<Local>,
    explicit: &mut Option<std::collections::VecDeque<T>>,
    successor: &mut Option<T>,
    look_up_episode: bool,
) -> QueueAdvance<T, Local> {
    if sleeping {
        local.clear();
        return QueueAdvance::Stop;
    }
    if offline {
        return local
            .pop_front()
            .map_or(QueueAdvance::Stop, QueueAdvance::Offline);
    }
    if let Some(queue) = explicit {
        return queue
            .pop_front()
            .map_or(QueueAdvance::Stop, QueueAdvance::Online);
    }
    match successor.take() {
        Some(next) => QueueAdvance::Online(next),
        None if look_up_episode => QueueAdvance::LookUpEpisode,
        None => QueueAdvance::Stop,
    }
}

/// Validate command inputs before passing them to either renderer.
pub fn seek_offset(seconds: f64) -> anyhow::Result<f64> {
    anyhow::ensure!(seconds.is_finite(), "Enter a finite seek position.");
    Ok(seconds)
}

pub fn seek_position(seconds: f64) -> anyhow::Result<f64> {
    Ok(seek_offset(seconds)?.max(0.))
}

pub fn playback_speed(rate: f64) -> anyhow::Result<f64> {
    anyhow::ensure!(
        rate.is_finite() && rate > 0.,
        "Enter a positive playback rate."
    );
    Ok(rate)
}

pub fn playback_volume(volume: f64) -> anyhow::Result<f64> {
    anyhow::ensure!(volume.is_finite(), "Enter a finite volume.");
    Ok(volume.clamp(0., 1.))
}

/// Live adjustments that can follow a session across renderers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackAdjustments {
    pub speed: f64,
    pub zoom: f64,
    pub audio_delay_ms: i32,
    pub subtitle_delay_ms: i32,
    pub subtitles: SubtitleAdjustment,
}

impl Default for PlaybackAdjustments {
    fn default() -> Self {
        Self {
            speed: 1.,
            zoom: 1.,
            audio_delay_ms: 0,
            subtitle_delay_ms: 0,
            subtitles: SubtitleAdjustment::default(),
        }
    }
}

impl PlaybackAdjustments {
    pub fn audio_delay_seconds(self) -> f64 {
        delay_seconds(self.audio_delay_ms)
    }

    pub fn subtitle_delay_seconds(self) -> f64 {
        delay_seconds(self.subtitle_delay_ms)
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        playback_speed(self.speed)?;
        playback_zoom(self.zoom)?;
        self.subtitles.validate()
    }
}

pub fn delay_seconds(milliseconds: i32) -> f64 {
    f64::from(milliseconds) / 1000.
}

pub fn playback_zoom(zoom: f64) -> anyhow::Result<f64> {
    anyhow::ensure!(
        zoom.is_finite() && zoom > 0.,
        "Enter a positive video zoom."
    );
    Ok(zoom)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubtitleAdjustment {
    pub size: u16,
    pub opacity: Option<u8>,
}

impl Default for SubtitleAdjustment {
    fn default() -> Self {
        Self {
            size: 100,
            opacity: None,
        }
    }
}

impl SubtitleAdjustment {
    pub fn size_step(self, delta: i16) -> Self {
        Self {
            size: (i32::from(self.size) + i32::from(delta)).clamp(50, 200) as u16,
            ..self
        }
    }

    pub fn opacity_step(self, delta: i16) -> Self {
        Self {
            opacity: Some(
                (i32::from(self.opacity.unwrap_or(0)) + i32::from(delta)).clamp(0, 100) as u8,
            ),
            ..self
        }
    }

    pub fn validate(self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (50..=200).contains(&self.size) && self.opacity.is_none_or(|value| value <= 100),
            "Subtitle style is out of range."
        );
        Ok(())
    }
}

pub struct PendingReport {
    owner: PlaybackReporter,
    event: PlaybackEvent,
    seconds: f64,
    paused: bool,
}
impl PendingReport {
    /// Deliver on a worker in emission order. The prepared media owns the reporting destination.
    pub fn deliver(self) -> anyhow::Result<()> {
        self.owner.report(self.event, self.seconds, self.paused)
    }
}

enum Delivery {
    Report(Box<PendingReport>),
    Barrier(Box<dyn FnOnce() + Send>),
}

/// Deliver reports in emission order, including across consecutive titles.
pub struct ReportQueue {
    sender: mpsc::Sender<Delivery>,
    worker: thread::JoinHandle<bool>,
}

impl ReportQueue {
    pub fn new(on_failure: impl Fn() + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut delivered = true;
            for message in receiver {
                match message {
                    Delivery::Report(report) => {
                        if report.deliver().is_err() {
                            delivered = false;
                            on_failure();
                        }
                    }
                    Delivery::Barrier(done) => done(),
                }
            }
            delivered
        });
        Self { sender, worker }
    }

    pub fn submit(&self, report: PendingReport) -> bool {
        self.sender.send(Delivery::Report(Box::new(report))).is_ok()
    }

    /// Run a completion callback on the delivery worker after all earlier reports.
    pub fn after_pending(&self, done: impl FnOnce() + Send + 'static) -> bool {
        self.sender.send(Delivery::Barrier(Box::new(done))).is_ok()
    }

    /// Wait for the worker to finish. Call from a host background thread.
    pub fn finish(self) -> bool {
        drop(self.sender);
        self.worker.join().unwrap_or(false)
    }
}

/// Per-profile rewind applied when opening a saved video position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ResumeRewind {
    #[default]
    Off,
    FiveSeconds,
    TenSeconds,
    FifteenSeconds,
}

impl ResumeRewind {
    pub const CHOICES: [Self; 4] = [
        Self::Off,
        Self::FiveSeconds,
        Self::TenSeconds,
        Self::FifteenSeconds,
    ];

    pub fn seconds(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::FiveSeconds => 5,
            Self::TenSeconds => 10,
            Self::FifteenSeconds => 15,
        }
    }

    pub fn start(self, saved: f64) -> (f64, ResumeCheckpoint) {
        if self == Self::Off || !saved.is_finite() || saved <= 0. {
            return (saved, ResumeCheckpoint::default());
        }
        (
            (saved - f64::from(self.seconds())).max(0.),
            ResumeCheckpoint { saved: Some(saved) },
        )
    }
}

/// Protect the saved position while the viewer replays the recap.
#[derive(Clone, Copy, Default)]
pub struct ResumeCheckpoint {
    saved: Option<f64>,
}

impl ResumeCheckpoint {
    pub fn position(self, current: f64) -> f64 {
        self.saved.map_or(current, |saved| current.max(saved))
    }

    pub fn observe(&mut self, current: f64) {
        if self.saved.is_some_and(|saved| current >= saved) {
            self.saved = None;
        }
    }
}

/// Ordered report decisions for one prepared Jellyfin playback session.
pub struct SessionReports {
    owner: Option<PlaybackReporter>,
    last: Option<(Instant, bool)>,
    finished: bool,
}
impl SessionReports {
    pub fn new(owner: Option<PlaybackReporter>) -> Self {
        Self {
            owner,
            last: None,
            finished: false,
        }
    }

    pub fn observe(
        &mut self,
        ready: bool,
        position: f64,
        paused: bool,
        now: Instant,
    ) -> Option<PendingReport> {
        if !ready || self.finished {
            return None;
        }
        let owner = self.owner.as_ref()?;
        let event = match self.last {
            None => PlaybackEvent::Started,
            Some((last, was_paused))
                if was_paused != paused
                    || now.saturating_duration_since(last) >= Duration::from_secs(10) =>
            {
                PlaybackEvent::Progress
            }
            Some(_) => return None,
        };
        self.last = Some((now, paused));
        Some(PendingReport {
            owner: owner.clone(),
            event,
            seconds: position,
            paused,
        })
    }

    pub fn finish(&mut self, position: f64, paused: bool) -> Option<PendingReport> {
        self.finished = true;
        self.last.take()?;
        Some(PendingReport {
            owner: self.owner.take()?,
            event: PlaybackEvent::Stopped,
            seconds: position,
            paused,
        })
    }
}
impl SessionRules {
    pub fn auto_skip_target(
        &mut self,
        segments: &[Segment],
        position: f64,
        offer_choice: bool,
    ) -> Option<f64> {
        let Some(segment) = segments
            .iter()
            .find(|s| matches!(s.kind.as_str(), "Intro" | "Outro") && s.active(position))
        else {
            self.skipped = None;
            self.outro_deadline = None;
            return None;
        };
        if self.skipped == Some(segment.start_ticks) {
            return None;
        }
        if segment.kind == "Outro" {
            if self.watching_credits {
                return None;
            }
            if offer_choice {
                // Count playback time, so pausing also pauses the credits decision.
                let (marker, until) = self
                    .outro_deadline
                    .get_or_insert((segment.start_ticks, position + 10.));
                if *marker != segment.start_ticks || position + 10. < *until {
                    *marker = segment.start_ticks;
                    *until = position + 10.;
                }
                if position < *until {
                    return None;
                }
            }
        }
        self.skipped = Some(segment.start_ticks);
        self.outro_deadline = None;
        Some(crate::timeline::seconds_from_ticks(segment.end_ticks))
    }
}

pub fn in_credits(position: f64, duration: f64, segments: &[Segment]) -> bool {
    duration > 0.
        && position > 0.
        && (segments
            .iter()
            .any(|s| s.kind == "Outro" && s.active(position))
            || duration - position <= 15_f64.min(duration * 0.1))
}

#[cfg(test)]
mod tests {
    #[test]
    fn live_adjustments_keep_exact_timing_and_track_defaults() {
        let mut adjustments = super::PlaybackAdjustments {
            audio_delay_ms: -50,
            subtitle_delay_ms: 100,
            ..Default::default()
        };
        assert!(adjustments.validate().is_ok());
        assert_eq!(adjustments.audio_delay_seconds(), -0.05);
        assert_eq!(adjustments.subtitle_delay_seconds(), 0.1);
        assert_eq!(adjustments.subtitles.opacity_step(-10).opacity, Some(0));
        assert_eq!(adjustments.subtitles.size_step(200).size, 200);
        adjustments.zoom = f64::NAN;
        assert!(adjustments.validate().is_err());
    }

    use super::*;

    #[test]
    fn resume_rewind_protects_the_checkpoint_until_playback_catches_up() {
        let (start, mut checkpoint) = ResumeRewind::TenSeconds.start(42.);
        assert_eq!(start, 32.);
        for position in [0., 32., 35., 41.] {
            checkpoint.observe(position);
            assert_eq!(checkpoint.position(position), 42.);
        }
        checkpoint.observe(42.1);
        assert_eq!(checkpoint.position(42.1), 42.1);
        assert_eq!(checkpoint.position(20.), 20.);
        let (start, checkpoint) = ResumeRewind::FifteenSeconds.start(3.);
        assert_eq!(start, 0.);
        assert_eq!(checkpoint.position(0.), 3.);
        assert_eq!(ResumeRewind::Off.start(42.).0, 42.);
        assert_eq!(ResumeRewind::FiveSeconds.start(0.).0, 0.);
    }

    #[test]
    fn sleep_and_explicit_queue_take_precedence_over_the_automatic_episode() {
        use std::collections::VecDeque;
        let mut local = VecDeque::from([2]);
        let mut explicit = Some(VecDeque::new());
        let mut successor = Some(3);
        assert!(matches!(
            advance_queue(
                false,
                false,
                &mut local,
                &mut explicit,
                &mut successor,
                true
            ),
            QueueAdvance::Stop
        ));
        assert_eq!(successor, Some(3));
        assert!(matches!(
            advance_queue(false, true, &mut local, &mut explicit, &mut successor, true),
            QueueAdvance::Offline(2)
        ));
        assert!(matches!(
            advance_queue(true, false, &mut local, &mut None, &mut successor, true),
            QueueAdvance::Stop
        ));
        assert_eq!(successor, Some(3));
    }

    #[test]
    fn replacement_keeps_pause_and_clears_unseekable_positions() {
        assert_eq!(
            ResumeState::capture(true, 41.7, true),
            ResumeState {
                position: 41.7,
                paused: true
            }
        );
        assert_eq!(
            ResumeState::capture(false, 41.7, true),
            ResumeState {
                position: 0.,
                paused: true
            }
        );
        assert!(seek_offset(f64::INFINITY).is_err());
        assert_eq!(seek_position(-10.).unwrap(), 0.);
    }

    fn marker(kind: &str, start: u64, end: u64) -> Segment {
        Segment {
            kind: kind.into(),
            start_ticks: start * 10_000_000,
            end_ticks: end * 10_000_000,
        }
    }

    #[test]
    fn credits_use_markers_and_a_short_tail_for_unmarked_episodes() {
        let markers = [marker("Outro", 100, 110)];
        assert!(in_credits(102., 300., &markers));
        assert!(!in_credits(111., 300., &markers)); // Post-credits scene.
        assert!(in_credits(289., 300., &[]));
        assert!(!in_credits(5., 10., &[]));
        assert!(!in_credits(0., 0., &[]));
    }

    #[test]
    fn credit_choice_preserves_auto_skip_and_watch_credits_overrides_it() {
        let mut controls = SessionRules::default();
        let segments = vec![marker("Intro", 5, 15), marker("Outro", 100, 140)];
        assert_eq!(controls.auto_skip_target(&segments, 6., true), Some(15.));
        assert_eq!(controls.auto_skip_target(&segments, 7., true), None);
        assert_eq!(controls.auto_skip_target(&segments, 101., true), None);
        assert_eq!(controls.auto_skip_target(&segments, 101., true), None);
        assert_eq!(controls.auto_skip_target(&segments, 110., true), None);
        assert_eq!(controls.auto_skip_target(&segments, 111., true), Some(140.));
        controls.auto_skip_target(&segments, 50., true);
        controls.watch_credits();
        assert_eq!(controls.auto_skip_target(&segments, 120., false), None);
        controls.watching_credits = false;
        assert_eq!(
            controls.auto_skip_target(&segments, 120., false),
            Some(140.)
        );
    }
}
