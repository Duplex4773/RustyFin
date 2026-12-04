use crate::MediaKind;
use indexmap::IndexMap;

pub(crate) const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Signal {
    Loved,
    Liked,
    Watched,
    InProgress,
    Added,
    Disliked,
    Removed,
}

impl Signal {
    /// An unrated repeat watch is a love signal in an external title-level history.
    pub fn from_history(rating: Option<f64>, watch_count: u32) -> Self {
        match rating {
            Some(n) if (9.0..=10.0).contains(&n) => Self::Loved,
            Some(n) if (7.0..9.0).contains(&n) => Self::Liked,
            Some(n) if (1.0..=4.0).contains(&n) => Self::Disliked,
            None if watch_count >= 2 => Self::Loved,
            _ => Self::Watched,
        }
    }

    pub(crate) fn rated(self) -> bool {
        matches!(self, Self::Loved | Self::Liked)
    }
}

#[derive(Clone, Debug)]
pub struct Interaction {
    pub id: String,
    pub kind: MediaKind,
    pub signal: Signal,
    pub duration_seconds: u64,
    pub watched_seconds: u64,
    pub total_watched_seconds: u64,
    pub play_count: u32,
    /// Authoritative completion status when available. Excludes unplayed favourites from rewatch.
    pub played: Option<bool>,
    /// The user marked the title watched, independently of the play count.
    pub marked_watched: bool,
    /// A user-saved title (equivalent to !temp && !removed).
    pub saved: bool,
    /// UTC Unix seconds.
    pub last_watched: Option<i64>,
    pub modified: Option<i64>,
}

impl Interaction {
    pub fn new(id: impl Into<String>, kind: MediaKind, signal: Signal) -> Self {
        Self {
            id: id.into(),
            kind,
            signal,
            duration_seconds: 0,
            watched_seconds: 0,
            total_watched_seconds: 0,
            play_count: 0,
            played: None,
            marked_watched: false,
            saved: signal == Signal::Added,
            last_watched: None,
            modified: None,
        }
    }

    /// Explicit positive intent with no indication that playback has started.
    pub fn is_unwatched_intent(&self) -> bool {
        (self.signal == Signal::Added && self.played != Some(true)
            || self.signal.rated() && self.played == Some(false))
            && !self.marked_watched
            && self.play_count == 0
            && self.watched_seconds == 0
            && self.total_watched_seconds == 0
            && self.last_watched.is_none()
    }

    fn completion(&self) -> f64 {
        let played = self.marked_watched || self.play_count > 0;
        if self.duration_seconds == 0 {
            return if played { 0.8 } else { 0.0 };
        }
        let ratio = (self.watched_seconds as f64 / self.duration_seconds as f64).min(1.0);
        if played { ratio.max(0.5) } else { ratio }
    }

    fn rewatch_score(&self) -> f64 {
        if self.play_count < 2 || self.marked_watched {
            return 0.0;
        }
        let extra = f64::from(self.play_count - 1);
        let duration = if self.duration_seconds > 0 && self.total_watched_seconds > 0 {
            self.duration_seconds
        } else {
            self.watched_seconds
        };
        let by_time = if duration > 0 {
            (self.total_watched_seconds as f64 / duration as f64 - 1.0) * 100.0
        } else {
            extra * 20.0
        };
        (extra * 50.0).max(by_time).min(100.0)
    }

    /// Sampling priority on a 0..=100 scale.
    pub fn interest(&self, now: i64) -> f64 {
        let rating = match self.signal {
            Signal::Loved => 100.,
            Signal::Liked => 70.,
            _ => 0.,
        };
        let recency = self.last_watched.map_or(0.0, |t| decay(t, now, 60.0));
        10.0 * self.completion()
            + 0.17 * self.rewatch_score()
            + 30.0 * recency
            + 0.35 * rating
            + if self.saved { 8.0 } else { 0.0 }
    }

    /// Signed training evidence. Explicit preferences take priority over inferred playback.
    pub fn evidence(&self, now: i64) -> f64 {
        let base = match self.signal {
            Signal::Removed => return 0.0,
            Signal::Disliked => -1.0,
            Signal::Loved => 2.5,
            Signal::Liked => 1.5,
            _ => {
                let timed = self.duration_seconds > 0 && self.watched_seconds > 0;
                let fraction = self.completion();
                let finished =
                    self.played == Some(true) || self.marked_watched || self.play_count > 0;
                if !finished
                    && (self.signal == Signal::InProgress && !timed
                        || timed && self.watched_seconds < 900)
                {
                    return 0.0;
                }
                if finished || fraction >= 0.7 {
                    1.0
                } else if timed && fraction < 0.3 {
                    return 0.0;
                } else if fraction < 0.4 && self.saved {
                    0.3
                } else {
                    0.5
                }
            }
        };
        base * self
            .last_watched
            .or(self.modified)
            .map_or(0.5, |t| decay(t, now, 30.0).max(0.1))
    }
}

fn decay(when: i64, now: i64, scale: f64) -> f64 {
    let whole_days = now.saturating_sub(when).max(0) / DAY;
    (-(whole_days as f64) / scale).exp()
}

/// Caller supplies one media type, in library order. Small libraries retain that order.
/// Above the cap, ties preserve input order. Backfill uses rated, added, then watched.
pub fn sample<'a>(items: &[&'a Interaction], limit: usize, now: i64) -> Vec<&'a Interaction> {
    let items: Vec<_> = items
        .iter()
        .copied()
        .filter(|i| i.signal != Signal::Removed && !i.id.is_empty())
        .collect();
    if items.len() <= limit {
        return items;
    }
    let unique: IndexMap<_, _> = items.into_iter().map(|i| (i.id.as_str(), i)).collect();
    if unique.len() <= limit {
        return unique.into_values().collect();
    }
    let mut pools = [vec![], vec![], vec![]];
    for item in unique.into_values() {
        let pool = if item.signal.rated() {
            0
        } else if item.signal == Signal::Added {
            1
        } else {
            2
        };
        pools[pool].push((item, item.interest(now)));
    }
    let rated = (limit as f64 * 0.55) as usize;
    let added = (limit as f64 * 0.10) as usize;
    let quotas = [rated, added, limit - rated - added];
    let mut result = Vec::with_capacity(limit);
    let mut spare = Vec::new();
    for (mut pool, quota) in pools.into_iter().zip(quotas) {
        pool.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (index, (item, _)) in pool.into_iter().enumerate() {
            if index < quota {
                result.push(item);
            } else {
                spare.push(item);
            }
        }
    }
    result.extend(spare.into_iter().take(limit - result.len()));
    result
}
