use super::*;
use std::collections::VecDeque;

/// Distinguishes a saved preference from a new track selection.
#[derive(Default)]
pub enum PlaybackSelection {
    #[default]
    Profile,
    Saved(MediaChoice),
    Explicit(MediaChoice),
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

pub struct PreparedMedia {
    pub choice: MediaChoice,
    pub item: Item,
    pub request: OriginalPlayback,
    pub segments: Vec<Segment>,
    pub lyrics: Vec<Lyric>,
    pub warning: Option<PlaybackWarning>,
}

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
        let (mut request, warning) =
            self.playback_with_selection(&item, &choice, recover_saved_subtitle)?;
        if warning.is_some() {
            choice.subtitle = if request.subtitle_index.is_some() {
                None
            } else {
                Some(-1)
            };
        }
        if let Some(seconds) = position {
            request.resume = seconds;
        }
        let item = if item.media_sources.is_some()
            && item.chapters.is_some()
            && (request.audio_only || !request.seekable || item.trickplay.is_some())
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
