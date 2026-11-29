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
    Report(PendingReport),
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
        self.sender.send(Delivery::Report(report)).is_ok()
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
    use super::*;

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
