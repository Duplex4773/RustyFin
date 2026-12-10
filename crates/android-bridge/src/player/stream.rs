use super::{BridgeError, MediaChoice, OriginalPlayback, PictureFraming, Session, action, failure};
use crate::{OnlinePlayback, StreamTranscode, TranscodeReason};
use anyhow::{Result, bail};
use rustyfin_core::buffering::{BITRATE_LIMITS, RemoteQualitySample};
use rustyfin_core::jellyfin::{PlaybackPolicy, PlaybackRequest, PlaybackSelection};
use rustyfin_core::playback_info::{Delivery, OutputColor, PlaybackSummary, Transfer, VideoFormat};
use rustyfin_core::session::{ResumeState, SessionReports, StreamReadiness, StreamReplacement};
use rustyfin_mpv::Status;
use std::{
    num::NonZeroU32,
    sync::{Arc, mpsc},
    thread,
    time::Instant,
};

#[derive(Clone, Copy, Default, PartialEq, Eq, uniffi::Enum)]
pub enum StreamPreference {
    #[default]
    Automatic,
    Original,
    Capped {
        bits_per_second: u32,
    },
}

#[derive(Clone, Copy)]
enum StreamChange {
    Manual(StreamPreference),
    Adaptive,
    Tracks,
    DecoderRetry,
}

impl StreamChange {
    fn failure(self) -> &'static str {
        match self {
            Self::Manual(StreamPreference::Original) => {
                "Original quality is unavailable for this connection or edition."
            }
            Self::Manual(_) => "Could not change quality. Continuing the current stream.",
            Self::Adaptive => "Could not lower remote quality. Continuing the current stream.",
            Self::Tracks => "Could not switch tracks. Continuing the current stream.",
            Self::DecoderRetry => "Jellyfin could not open a compatible video stream.",
        }
    }

    fn is_recovery(self) -> bool {
        matches!(self, Self::DecoderRetry)
    }
}

pub(super) struct PendingStream {
    result: mpsc::Receiver<Result<PlaybackRequest>>,
    change: StreamChange,
}

#[derive(Clone)]
struct PreviousStream {
    request: OriginalPlayback,
    transcode: Option<StreamTranscode>,
    resume: ResumeState,
    crop: Option<(String, PictureFraming, f64)>,
}

pub(super) struct OpeningStream {
    previous: Arc<PreviousStream>,
    replacement: StreamReplacement<Arc<PreviousStream>>,
    change: StreamChange,
}

impl OpeningStream {
    pub(super) fn finish_previous(self) -> Option<rustyfin_core::session::PendingReport> {
        self.replacement.finish_previous()
    }

    pub(super) fn failed(&self, result: &Result<Status>, audio_only: bool) -> bool {
        let presented = result.as_ref().is_ok_and(|frame| {
            frame.ready && !frame.ended && (audio_only || (frame.video_presented && !frame.seeking))
        });
        let ended = !result.as_ref().is_ok_and(|frame| !frame.ended);
        self.replacement.readiness(Instant::now(), presented, ended) == StreamReadiness::Failed
    }
}

#[derive(uniffi::Record)]
pub struct StreamQuality {
    pub format: String,
    pub delivery: String,
    pub source_video: String,
    pub playback_video: String,
    pub transcode_reason: Option<String>,
    pub bitrate: Option<u64>,
    pub server_sdr: bool,
    pub adaptive: bool,
    pub preference: StreamPreference,
    pub can_change: bool,
    pub changing: bool,
}

impl Session {
    fn negotiate_stream(
        &mut self,
        choice: MediaChoice,
        policy: PlaybackPolicy,
        change: StreamChange,
    ) -> Result<(), BridgeError> {
        let online = self
            .online
            .as_ref()
            .cloned()
            .ok_or_else(|| failure(change.failure()))?;
        let position = self.position;
        let (send, result) = mpsc::channel();
        action(
            thread::Builder::new()
                .name("rustyfin-stream".into())
                .spawn(move || {
                    let _ = send.send(prepare(&online, position, choice, policy, change));
                })
                .map_err(Into::into),
            change.failure(),
        )?;
        self.pending_stream = Some(PendingStream { result, change });
        Ok(())
    }

    pub(super) fn switch_sdr_tracks(
        &mut self,
        update: impl FnOnce(&mut MediaChoice),
    ) -> Result<(), BridgeError> {
        self.active_player()?;
        if self.stream_changing() {
            return Err(failure(
                "Wait for the new stream to open before switching tracks.",
            ));
        }
        let mut choice = self.request.media_choice();
        update(&mut choice);
        if choice == self.request.media_choice() {
            return Ok(());
        }
        let manual = match self.stream_preference {
            StreamPreference::Capped { bits_per_second } => NonZeroU32::new(bits_per_second),
            _ => None,
        };
        let policy = PlaybackPolicy::for_track_change(
            choice.source.as_deref() == Some(&self.request.source.id),
            manual,
            self.transcode.map(|stream| stream.reason),
            self.transcode.and_then(|stream| stream.limit),
        );
        self.negotiate_stream(choice, policy, StreamChange::Tracks)
    }

    pub(super) fn set_stream_preference(
        &mut self,
        preference: StreamPreference,
    ) -> Result<(), BridgeError> {
        self.active_player()?;
        if !self.can_change_stream() || self.stream_changing() {
            return Err(failure("Quality cannot be changed during this playback."));
        }
        if self.stream_preference == preference {
            return Ok(());
        }
        let policy = match preference {
            StreamPreference::Automatic | StreamPreference::Original => {
                PlaybackPolicy::PreferOriginal
            }
            StreamPreference::Capped { bits_per_second } => PlaybackPolicy::RequireCappedServerSdr(
                NonZeroU32::new(bits_per_second)
                    .filter(|rate| BITRATE_LIMITS.contains(&rate.get()))
                    .ok_or_else(|| failure("Unsupported bitrate."))?,
            ),
        };
        self.remote_quality = Default::default();
        if self.transcode.is_none() && !matches!(preference, StreamPreference::Capped { .. }) {
            self.stream_preference = preference;
            return Ok(());
        }
        self.negotiate_stream(
            self.request.media_choice(),
            policy,
            StreamChange::Manual(preference),
        )
    }

    fn can_change_stream(&self) -> bool {
        self.online.is_some()
            && (self.request.can_request_server_sdr() || self.request.is_server_sdr())
    }

    pub(super) fn stream_changing(&self) -> bool {
        self.pending_stream.is_some() || self.previous_stream.is_some()
    }

    pub(super) fn decoder_retry_pending(&self) -> bool {
        self.pending_stream
            .as_ref()
            .is_some_and(|pending| pending.change.is_recovery())
    }

    pub(super) fn retry_decoder(&mut self) -> Result<bool, BridgeError> {
        if self.decoder_retry_attempted
            || self.stream_changing()
            || self.online.is_none()
            || !self.request.can_request_server_sdr()
        {
            return Ok(false);
        }
        self.decoder_retry_attempted = true;
        self.negotiate_stream(
            self.request.media_choice(),
            PlaybackPolicy::RequireServerSdr,
            StreamChange::DecoderRetry,
        )?;
        Ok(true)
    }

    pub(super) fn observe_remote_quality(&mut self, frame: &Status, now: Instant) {
        let sample = RemoteQualitySample {
            now,
            opened_at: self.surface_opened_at,
            position: self.position,
            duration: self.duration,
            eligible: self.online.is_some()
                && self.request.remote_connection
                && self.request.seekable
                && self.stream_preference == StreamPreference::Automatic
                && (self.request.can_request_server_sdr() || self.transcode.is_some())
                && self.rendered
                && !self.stream_changing(),
            paused: self.paused(),
            seeking: frame.seeking,
            buffering: frame.buffering,
        };
        let limit = self.remote_quality.step_down(
            sample,
            self.request.source.estimated_bitrate(),
            self.transcode.and_then(|stream| stream.limit),
            self.request.remote_bitrate_limit,
        );
        if let Some(limit) = limit
            && let Err(error) = self.negotiate_stream(
                self.request.media_choice(),
                PlaybackPolicy::AdaptRemote(limit),
                StreamChange::Adaptive,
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
        let change = pending.change;
        self.pending_stream = None;
        let Ok(Ok(stream)) = result else {
            if change.is_recovery() {
                return Err(failure(change.failure()));
            }
            self.track_warning = Some(change.failure().into());
            return Ok(());
        };

        // Capture the latest playhead after the HTTP request. The existing report owner
        // stays active until the replacement presents a frame.
        self.detach_video(false);
        let crop = self.letterbox_crop.take().map(|crop| {
            let old = (crop, self.options.framing, self.options.zoom);
            self.options.framing = PictureFraming::Fit;
            self.options.zoom = 1.0;
            old
        });
        let resume = ResumeState::capture(self.request.seekable, self.position, self.paused());
        let (mut request, transcode) = match stream {
            PlaybackRequest::Original(request) => (request, None),
            PlaybackRequest::ServerSdr(stream) => {
                let transcode = StreamTranscode::from(&stream);
                (stream.into_renderer_input(), Some(transcode))
            }
        };
        request.resume = resume.position;
        let previous = Arc::new(PreviousStream {
            request: std::mem::replace(&mut self.request, request),
            transcode: std::mem::replace(&mut self.transcode, transcode),
            resume,
            crop,
        });
        let reports = std::mem::replace(&mut self.reports, SessionReports::new(None));
        self.previous_stream = Some(OpeningStream {
            replacement: StreamReplacement::new(
                Arc::clone(&previous),
                reports,
                resume,
                self.resume_checkpoint,
                Instant::now(),
            ),
            previous,
            change,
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
        let OpeningStream {
            previous,
            replacement,
            change,
        } = self
            .previous_stream
            .take()
            .expect("stream replacement in flight");
        drop(previous);
        let (previous, reports) = replacement.rollback();
        let previous = Arc::unwrap_or_clone(previous);
        self.detach_video(false);
        self.request = previous.request;
        self.transcode = previous.transcode;
        self.position = previous.resume.position;
        self.reports = reports;
        if let Some((crop, framing, zoom)) = previous.crop {
            self.letterbox_crop = Some(crop);
            self.options.framing = framing;
            self.options.zoom = zoom;
        }
        if change.is_recovery() {
            return Err(failure(change.failure()));
        }
        self.track_warning = Some(change.failure().into());
        self.attach_video(surface, self.surface_size)
    }

    pub(super) fn confirm_stream(&mut self) {
        if let Some(opening) = self.previous_stream.take() {
            self.send(opening.replacement.finish_previous());
            self.reports = SessionReports::new(self.request.reporter.clone());
            if let StreamChange::Manual(preference) = opening.change {
                self.stream_preference = preference;
            }
            let previous = &opening.previous.request;
            if self.request.audio_index != previous.audio_index
                || self.request.subtitle_index != previous.subtitle_index
            {
                let choice = self.request.media_choice();
                if let Err(error) = self.save_tracks(|saved| *saved = choice) {
                    self.track_warning = Some(error.to_string());
                }
            }
        }
    }

    pub(super) fn confirmed_stream(&self) -> (&OriginalPlayback, Option<StreamTranscode>) {
        self.previous_stream
            .as_ref()
            .map_or((&self.request, self.transcode), |opening| {
                (&opening.previous.request, opening.previous.transcode)
            })
    }

    pub(super) fn quality(&self, input: Option<&str>, target: Option<&str>) -> StreamQuality {
        let (request, transcode) = self.confirmed_stream();
        let format = self
            .renderer
            .as_ref()
            .filter(|_| self.rendered && self.previous_stream.is_none())
            .map(|renderer| {
                let number = |metric| {
                    renderer
                        .0
                        .metric(metric)
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(0)
                };
                VideoFormat {
                    width: number(rustyfin_mpv::Metric::Width),
                    height: number(rustyfin_mpv::Metric::Height),
                    input: transfer(input),
                    target: transfer(target),
                }
            })
            .unwrap_or_default();
        let delivery = if self.offline.is_some() {
            Delivery::Local
        } else if transcode.is_some() {
            Delivery::Transcode
        } else {
            Delivery::Direct
        };
        let color = if self.output.is_native() || format.target.is_none() {
            OutputColor::Unreported
        } else {
            OutputColor::Renderer
        };
        let summary = PlaybackSummary::new(
            &request.source,
            format,
            delivery,
            color,
            transcode.map(|s| s.reason),
        );
        StreamQuality {
            format: request.format.clone(),
            delivery: summary.delivery.label().into(),
            source_video: summary.source.label(),
            playback_video: summary.playback.label(),
            transcode_reason: summary.transcode_reason.map(|reason| reason.label().into()),
            bitrate: if let Some(stream) = transcode {
                stream.limit.map(|cap| u64::from(cap.get()))
            } else {
                request.source.bitrate
            },
            server_sdr: transcode.is_some(),
            adaptive: transcode
                .is_some_and(|stream| stream.reason == TranscodeReason::RemoteBuffering),
            preference: self.stream_preference,
            can_change: self.can_change_stream(),
            changing: self.stream_changing(),
        }
    }
}

fn transfer(value: Option<&str>) -> Option<Transfer> {
    match value? {
        "pq" => Some(Transfer::Pq),
        "hlg" => Some(Transfer::Hlg),
        "srgb" | "bt.1886" | "bt.709" | "gamma1.8" | "gamma2.0" | "gamma2.2" | "gamma2.4"
        | "gamma2.6" | "gamma2.8" => Some(Transfer::Sdr),
        _ => None,
    }
}

fn prepare(
    online: &OnlinePlayback,
    position: f64,
    choice: MediaChoice,
    policy: PlaybackPolicy,
    change: StreamChange,
) -> Result<PlaybackRequest> {
    let prepared = online.prepare(Some(position), PlaybackSelection::Explicit(choice), policy)?;
    match (&prepared.request, change) {
        (PlaybackRequest::ServerSdr(_), StreamChange::Manual(StreamPreference::Original)) => {
            bail!("The original exceeds the stream limits.")
        }
        (
            PlaybackRequest::Original(_),
            StreamChange::Manual(StreamPreference::Automatic | StreamPreference::Original),
        ) => Ok(prepared.request),
        (PlaybackRequest::Original(_), StreamChange::Tracks)
            if policy == PlaybackPolicy::PreferOriginal =>
        {
            Ok(prepared.request)
        }
        (PlaybackRequest::Original(_), _) => bail!("Jellyfin did not return an SDR stream."),
        (PlaybackRequest::ServerSdr(_), _) => Ok(prepared.request),
    }
}
