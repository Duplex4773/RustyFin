use super::{BridgeError, MediaChoice, OriginalPlayback, Session, action, failure};
use crate::{OnlinePlayback, stream_policy};
use anyhow::{Result, bail};
use rustyfin_core::jellyfin::{PlaybackPolicy, PlaybackRequest, PlaybackSelection, SdrPlayback};
use rustyfin_core::session::SessionReports;
use rustyfin_mpv::Status;
use std::{
    num::NonZeroU32,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const BITRATE_STEPS: [u32; 8] = [
    20_000_000, 12_000_000, 8_000_000, 5_000_000, 3_000_000, 2_000_000, 1_000_000, 500_000,
];

pub(super) struct PendingStream {
    result: mpsc::Receiver<Result<SdrPlayback>>,
    failure: &'static str,
}

pub(super) struct PreviousStream {
    request: OriginalPlayback,
    policy: Option<PlaybackPolicy>,
    position: f64,
    failure: &'static str,
}

#[derive(uniffi::Record)]
pub struct StreamQuality {
    pub format: String,
    pub bitrate: Option<u64>,
    pub server_sdr: bool,
    pub adaptive: bool,
}

impl Session {
    fn stream_choice(&self) -> MediaChoice {
        MediaChoice {
            source: Some(self.request.source.id.clone()),
            audio: self.request.audio_index,
            subtitle: Some(self.request.subtitle_index.unwrap_or(-1)),
        }
    }

    fn negotiate_stream(
        &mut self,
        choice: MediaChoice,
        policy: PlaybackPolicy,
        message: &'static str,
    ) -> Result<(), BridgeError> {
        let online = self
            .online
            .as_ref()
            .cloned()
            .ok_or_else(|| failure(message))?;
        let position = self.position;
        let (send, result) = mpsc::channel();
        action(
            thread::Builder::new()
                .name("rustyfin-stream".into())
                .spawn(move || {
                    let _ = send.send(prepare(&online, position, choice, policy));
                })
                .map_err(Into::into),
            message,
        )?;
        self.pending_stream = Some(PendingStream {
            result,
            failure: message,
        });
        Ok(())
    }

    pub(super) fn switch_sdr_tracks(
        &mut self,
        policy: PlaybackPolicy,
        update: impl FnOnce(&mut MediaChoice),
    ) -> Result<(), BridgeError> {
        self.active_player()?;
        if self.pending_stream.is_some() || self.previous_stream.is_some() {
            return Err(failure(
                "Wait for the new stream to open before switching tracks.",
            ));
        }
        let mut choice = self.stream_choice();
        update(&mut choice);
        if choice == self.stream_choice() {
            return Ok(());
        }
        self.negotiate_stream(
            choice,
            policy,
            "Could not switch tracks. Continuing the current stream.",
        )
    }

    pub(super) fn observe_remote_quality(&mut self, frame: &Status, now: Instant) {
        if frame.seeking {
            self.remote_quality.after_seek(now);
        }
        if self.online.is_none()
            || !self.request.remote_connection
            || (!self.request.can_request_server_sdr() && self.stream_policy.is_none())
            || self.pending_stream.is_some()
            || self.previous_stream.is_some()
            || !self.rendered
            || self.paused()
            || frame.seeking
            || now.saturating_duration_since(self.surface_opened_at) < Duration::from_secs(4)
            || self.duration - self.position < 5.0
        {
            self.remote_quality.reset_samples();
            return;
        }
        let caps = self
            .stream_policy
            .and_then(PlaybackPolicy::bitrate_limit)
            .into_iter()
            .chain(self.request.remote_bitrate_limit)
            .map(|limit| u64::from(limit.get()));
        let Some(baseline) = self
            .request
            .source
            .estimated_bitrate()
            .into_iter()
            .chain(caps)
            .min()
        else {
            return;
        };
        let limit = BITRATE_STEPS
            .iter()
            .copied()
            .find(|&step| u64::from(step) <= baseline.saturating_mul(3) / 4)
            .and_then(NonZeroU32::new);
        if let Some(limit) = limit
            && self.remote_quality.observe(now, frame.buffering)
            && let Err(error) = self.negotiate_stream(
                self.stream_choice(),
                PlaybackPolicy::AdaptRemote(limit),
                "Could not lower remote quality. Continuing the current stream.",
            )
        {
            self.track_warning = Some(error.to_string());
        }
    }

    pub(super) fn apply_pending_stream(&mut self) -> Result<(), BridgeError> {
        let (Some(surface), Some(pending)) = (self.surfaces, &self.pending_stream) else {
            return Ok(());
        };
        let result = match pending.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            result => result,
        };
        let failure = pending.failure;
        self.pending_stream = None;
        let Ok(Ok(stream)) = result else {
            self.track_warning = Some(failure.into());
            return Ok(());
        };

        // Capture the latest playhead after the HTTP request. The existing report owner
        // stays active until the replacement presents a frame.
        self.detach_video(false);
        let policy = stream_policy(&stream);
        let mut request = stream.into_renderer_input();
        request.resume = self.position;
        self.previous_stream = Some(PreviousStream {
            request: std::mem::replace(&mut self.request, request),
            policy: self.stream_policy.replace(policy),
            position: self.position,
            failure,
        });
        if self.attach_video(surface, self.surface_size).is_err() {
            self.restore_stream(surface)?;
        }
        Ok(())
    }

    pub(super) fn restore_stream(
        &mut self,
        surface: (u64, Option<u64>),
    ) -> Result<(), BridgeError> {
        let previous = self
            .previous_stream
            .take()
            .expect("stream replacement in flight");
        self.detach_video(false);
        self.request = previous.request;
        self.stream_policy = previous.policy;
        self.position = previous.position;
        self.track_warning = Some(previous.failure.into());
        self.attach_video(surface, self.surface_size)
    }

    pub(super) fn confirm_stream(&mut self) {
        if let Some(previous) = self.previous_stream.take() {
            let stop = self.reports.finish(previous.position, self.paused());
            self.send(stop);
            self.reports = SessionReports::new(self.request.reporter.clone());
            if self.request.audio_index != previous.request.audio_index
                || self.request.subtitle_index != previous.request.subtitle_index
            {
                let choice = self.stream_choice();
                if let Err(error) = self.save_tracks(|saved| *saved = choice) {
                    self.track_warning = Some(error.to_string());
                }
            }
        }
    }

    pub(super) fn confirmed_stream(&self) -> (&OriginalPlayback, Option<PlaybackPolicy>) {
        self.previous_stream
            .as_ref()
            .map_or((&self.request, self.stream_policy), |previous| {
                (&previous.request, previous.policy)
            })
    }

    pub(super) fn quality(&self) -> StreamQuality {
        let (request, policy) = self.confirmed_stream();
        StreamQuality {
            format: request.format.clone(),
            bitrate: policy.map_or(request.source.bitrate, |policy| {
                policy.bitrate_limit().map(|cap| u64::from(cap.get()))
            }),
            server_sdr: policy.is_some(),
            adaptive: matches!(policy, Some(PlaybackPolicy::AdaptRemote(_))),
        }
    }
}

fn prepare(
    online: &OnlinePlayback,
    position: f64,
    choice: MediaChoice,
    policy: PlaybackPolicy,
) -> Result<SdrPlayback> {
    let prepared = online.prepare(Some(position), PlaybackSelection::Explicit(choice), policy)?;
    match prepared.request {
        PlaybackRequest::ServerSdr(stream) => Ok(stream),
        PlaybackRequest::Original(_) => bail!("Jellyfin did not return an SDR stream."),
    }
}
