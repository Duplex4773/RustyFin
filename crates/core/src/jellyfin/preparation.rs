use super::*;
use std::collections::VecDeque;
use std::num::NonZeroU32;

/// Distinguishes a saved preference from a new track selection.
#[derive(Default)]
pub enum PlaybackSelection {
    #[default]
    Profile,
    Saved(MediaChoice),
    Explicit(MediaChoice),
}

/// The host decides which playback paths it can use for the selected edition.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackPolicy {
    #[default]
    DirectPlayOnly,
    /// Keep the original when Jellyfin allows it. Try one SDR transcode if Jellyfin denies it.
    PreferOriginal,
    /// Use an SDR transcode when the host has determined the original cannot be rendered.
    RequireServerSdr,
    /// Transcode to SDR with a total media bitrate limit in bits per second.
    RequireCappedServerSdr(NonZeroU32),
    /// Step down after buffering, after reconfirming the owning connection is remote.
    AdaptRemote(NonZeroU32),
}

impl PlaybackPolicy {
    pub fn bitrate_limit(self) -> Option<NonZeroU32> {
        match self {
            Self::RequireCappedServerSdr(limit) | Self::AdaptRemote(limit) => Some(limit),
            _ => None,
        }
    }

    /// Preserve an explicit quality choice on track changes, and keep the
    /// current reason for SDR when the user is staying in the same edition.
    pub fn for_track_change(
        same_edition: bool,
        manual_limit: Option<NonZeroU32>,
        active_reason: Option<TranscodeReason>,
        active_cap: Option<NonZeroU32>,
    ) -> Self {
        if let Some(limit) = manual_limit {
            return Self::RequireCappedServerSdr(limit);
        }
        match active_reason.filter(|_| same_edition) {
            Some(TranscodeReason::RemoteBuffering) => {
                active_cap.map_or(Self::PreferOriginal, Self::AdaptRemote)
            }
            Some(_) => Self::RequireServerSdr,
            None => Self::PreferOriginal,
        }
    }

    pub(super) fn requires_transcode(self) -> bool {
        matches!(
            self,
            Self::RequireServerSdr | Self::RequireCappedServerSdr(_) | Self::AdaptRemote(_)
        )
    }
}

#[derive(Clone, Copy, Default)]
pub struct PlaybackOptions {
    pub policy: PlaybackPolicy,
    pub transcode_codec: TranscodeCodec,
}

/// Automatic limits for finite online video. Jellyfin determines whether a
/// connection is remote using the server's local-network configuration.
#[derive(Clone, Copy, Default)]
pub struct PlaybackLimits {
    pub display: Option<VideoResolution>,
    pub remote_bitrate: Option<NonZeroU32>,
    /// Classify the connection even when the user has no fixed remote cap.
    pub detect_remote: bool,
}

/// Maximum encoded video dimensions in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoResolution {
    pub width: NonZeroU32,
    pub height: NonZeroU32,
}

impl VideoResolution {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        Some(Self {
            width: NonZeroU32::new(width)?,
            height: NonZeroU32::new(height)?,
        })
    }

    pub fn exceeded_by(self, source: &Source) -> bool {
        let mut video = source
            .media_streams
            .iter()
            .flatten()
            .filter(|stream| stream.kind == "Video" && !stream.is_attached_pic);
        video
            .clone()
            .find(|stream| stream.is_default)
            .or_else(|| video.next())
            .is_some_and(|stream| {
                stream.width.is_some_and(|width| width > self.width.get())
                    || stream
                        .height
                        .is_some_and(|height| height > self.height.get())
            })
    }
}

/// One negotiated playback session. Only report the session that actually plays.
pub enum PlaybackRequest {
    Original(OriginalPlayback),
    ServerSdr(SdrPlayback),
}

impl PlaybackRequest {
    pub(super) fn into_original(self) -> Result<OriginalPlayback> {
        match self {
            Self::Original(original) => Ok(original),
            Self::ServerSdr(_) => bail!("The requested playback policy requires Direct Play."),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackWarning {
    SavedSubtitleUnavailable,
}

impl PlaybackWarning {
    pub fn message(self) -> &'static str {
        match self {
            Self::SavedSubtitleUnavailable => {
                "Saved subtitle unavailable. Choose a track in Subtitles."
            }
        }
    }
}

pub struct PreparedMedia<T = OriginalPlayback> {
    pub choice: MediaChoice,
    pub item: Item,
    pub request: T,
    pub segments: Vec<Segment>,
    pub lyrics: Vec<Lyric>,
    pub warning: Option<PlaybackWarning>,
}

pub type PreparedPlayback = PreparedMedia<PlaybackRequest>;

impl Server {
    /// Load the profile's saved edition and tracks unless explicitly overridden.
    /// Resume and explicit positions are in seconds. Chapter timestamps remain in Jellyfin ticks.
    pub fn prepare_original(
        &self,
        item: Item,
        position: Option<f64>,
        selected: Option<MediaChoice>,
    ) -> Result<PreparedMedia> {
        self.prepare_original_with_selection(
            item,
            position,
            selected.map_or(PlaybackSelection::Profile, PlaybackSelection::Explicit),
        )
    }

    /// Use `Saved` when the host already loaded a preference. Missing saved subtitles
    /// fall back to the source default, or Off, with a warning for the host to display.
    pub fn prepare_original_with_selection(
        &self,
        item: Item,
        position: Option<f64>,
        selected: PlaybackSelection,
    ) -> Result<PreparedMedia> {
        let PreparedMedia {
            choice,
            item,
            request,
            segments,
            lyrics,
            warning,
        } = self.prepare_playback(item, position, selected, PlaybackPolicy::DirectPlayOnly)?;
        Ok(PreparedMedia {
            choice,
            item,
            request: request.into_original()?,
            segments,
            lyrics,
            warning,
        })
    }

    /// Prepare exactly one Direct Play or SDR session. Normal decoder fallback remains
    /// a host concern. Never infer a transcode requirement from a failed hardware decoder alone.
    pub fn prepare_playback(
        &self,
        item: Item,
        position: Option<f64>,
        selected: PlaybackSelection,
        policy: PlaybackPolicy,
    ) -> Result<PreparedPlayback> {
        self.prepare_playback_with_preflight(
            item,
            position,
            selected,
            PlaybackOptions {
                policy,
                ..Default::default()
            },
            |_| false,
        )
    }

    /// Apply a host compatibility decision to the resolved edition before opening the original.
    /// Return true from `requires_transcode` only for a known incompatibility or an explicit override.
    pub fn prepare_playback_with_preflight(
        &self,
        item: Item,
        position: Option<f64>,
        selected: PlaybackSelection,
        options: PlaybackOptions,
        requires_transcode: impl FnOnce(&Source) -> bool,
    ) -> Result<PreparedPlayback> {
        self.prepare_playback_with_limits(
            item,
            position,
            selected,
            options,
            None,
            requires_transcode,
        )
    }

    /// Apply a display limit to the resolved finite video edition. A source that
    /// exceeds either dimension is transcoded before any original bytes are opened.
    pub fn prepare_playback_with_limits(
        &self,
        item: Item,
        position: Option<f64>,
        selected: PlaybackSelection,
        options: PlaybackOptions,
        display_limit: Option<VideoResolution>,
        requires_transcode: impl FnOnce(&Source) -> bool,
    ) -> Result<PreparedPlayback> {
        self.prepare_playback_with_stream_limits(
            item,
            position,
            selected,
            options,
            PlaybackLimits {
                display: display_limit,
                ..Default::default()
            },
            requires_transcode,
        )
    }

    /// Apply automatic limits to the chosen edition before opening any stream bytes.
    pub fn prepare_playback_with_stream_limits(
        &self,
        item: Item,
        position: Option<f64>,
        selected: PlaybackSelection,
        options: PlaybackOptions,
        limits: PlaybackLimits,
        requires_transcode: impl FnOnce(&Source) -> bool,
    ) -> Result<PreparedPlayback> {
        if let Some(seconds) = position {
            ensure!(
                seconds.is_finite() && seconds >= 0.,
                "Invalid playback position."
            );
        }
        let recover_saved_subtitle = !matches!(selected, PlaybackSelection::Explicit(_));
        let mut choice = match selected {
            PlaybackSelection::Saved(c) | PlaybackSelection::Explicit(c) => c,
            PlaybackSelection::Profile => {
                let mut saved = crate::preferences::load(&crate::preferences::item_path(
                    &self.profile_path()?,
                    &item.id,
                ))?;
                item.apply_showcase_choice(&mut saved);
                saved
            }
        };
        let (request, warning) = self.playback_with_selection(
            &item,
            &choice,
            recover_saved_subtitle,
            position,
            options,
            limits,
            requires_transcode,
        )?;
        let (subtitle, needs_trickplay) = match &request {
            PlaybackRequest::Original(request) => (
                request.subtitle_index,
                !request.audio_only && request.seekable,
            ),
            PlaybackRequest::ServerSdr(request) => (request.subtitle_index, true),
        };
        if warning.is_some() {
            choice.subtitle = if subtitle.is_some() { None } else { Some(-1) };
        }
        let item = if item.media_sources.is_some()
            && item.chapters.is_some()
            && (!needs_trickplay || item.trickplay.is_some())
        {
            item
        } else {
            self.item(&item.id).unwrap_or(item)
        };
        let segments = if item.kind == "Audio" {
            vec![]
        } else {
            self.segments(&item.id).unwrap_or_default()
        };
        let lyrics = if item.kind == "Audio" {
            self.lyrics(&item.id).unwrap_or_default()
        } else {
            vec![]
        };
        Ok(PreparedMedia {
            choice,
            item,
            request,
            segments,
            lyrics,
            warning,
        })
    }
}

/// An explicit queue takes precedence over automatic episode advancement, even when exhausted.
pub fn next_title<'a>(
    queue: Option<&'a VecDeque<Item>>,
    next_episode: Option<&'a Item>,
) -> Option<&'a Item> {
    match queue {
        Some(items) => items.front(),
        None => next_episode,
    }
}

impl Server {
    /// Resolve federated Watch Later entries, instant mixes, albums and ordinary play queues.
    pub fn prepare_queue(
        &self,
        library: Option<&CatalogQuery>,
        parent: Option<&Item>,
        shuffle: bool,
        mix: bool,
        servers: Option<&[Server]>,
    ) -> Result<(Item, VecDeque<Item>)> {
        let items = if let (Some(servers), Some(q)) = (
            servers
                .filter(|_| library.is_some_and(|q| q.filters.watch_later && q.library.is_none())),
            library,
        ) {
            let (page, failures) = Server::combined_shortlist(q, servers)?;
            anyhow::ensure!(failures.is_empty(), "{}", failures.join("; "));
            let mut playable = Vec::new();
            for item in page.items {
                if item.playable() {
                    playable.push(item);
                } else if let Some(owner) = servers
                    .iter()
                    .find(|s| s.identity().map(|a| a.key()) == item.origin)
                {
                    playable.extend(owner.queue(None, Some(&item), false)?);
                }
            }
            if shuffle {
                use rand::seq::SliceRandom;
                playable.shuffle(&mut rand::rng());
            }
            playable
        } else if mix {
            self.instant_mix(&parent.context("Choose music for an Instant Mix.")?.id)?
        } else if let Some(item) = parent.filter(|p| p.kind == "MusicAlbum" && !shuffle) {
            let mut q = Vec::new();
            loop {
                let page = self.children(item, None, q.len())?;
                let n = page.items.len();
                q.extend(page.items);
                if n == 0 || q.len() >= page.total_record_count {
                    break;
                }
            }
            q
        } else {
            self.queue(library, parent, shuffle)?
        };
        let mut items = VecDeque::from(items);
        let first = items
            .pop_front()
            .context("There are no playable items in this selection.")?;
        Ok((first, items))
    }
}
