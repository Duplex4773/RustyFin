use crate::history::DAY;
use crate::ranker::CatalogRanker;
use crate::{Axis, Interaction, MediaKind, Profile, Signal, Title, sample};
use indexmap::IndexMap;
use rand::{Rng, seq::SliceRandom};
use std::collections::{HashMap, HashSet};

mod personal_additions;

/// A positive ranking signal or a rule that admitted a Top Pick.
/// Mixed rows retain each card's per-kind explanation after interleaving.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PickReason {
    NewLibraryAddition,
    PositiveIntent,
    Genre(String),
    ReleasePeriod(u16),
    MetadataAffinity,
    LibraryTiming,
    CommunityRating,
    UnwatchedLibraryFallback,
}

impl PickReason {
    pub fn caption(&self) -> String {
        match self {
            Self::NewLibraryAddition => "Among the newest additions to your library".into(),
            Self::PositiveIntent => "You saved or liked this unwatched title".into(),
            Self::Genre(g) => format!("Matches your interest in {g}"),
            Self::ReleasePeriod(y) => format!("You favour titles released around {y}"),
            Self::MetadataAffinity => {
                "Shares credits, tags or production countries with titles you enjoy".into()
            }
            Self::LibraryTiming => "Its time in your library matches your viewing pattern".into(),
            Self::CommunityRating => "Its community rating helped its rank".into(),
            Self::UnwatchedLibraryFallback => "Unwatched in your library".into(),
        }
    }
}

pub struct ExplainedPick<'a> {
    pub title: &'a Title,
    pub reason: Option<PickReason>,
}

/// Provider-ranked similar-title IDs, keyed by seed ID within the current account and kind.
pub type Neighbours = HashMap<String, Vec<String>>;

#[derive(Clone, Copy, Debug, Default)]
pub enum DiscoveryStyle {
    Mainstream,
    #[default]
    Balanced,
    Gems,
    All,
}

impl DiscoveryStyle {
    fn thresholds(self) -> (f64, u32, u32) {
        match self {
            Self::Mainstream => (6.2, 1500, u32::MAX),
            Self::Balanced => (6.7, 250, u32::MAX),
            Self::Gems => (7.2, 150, 4000),
            Self::All => (5.0, 50, u32::MAX),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub enum QualityPolicy {
    /// Full vote metadata. Enforce the selected provider discovery band.
    VoteBand(DiscoveryStyle),
    /// Jellyfin libraries commonly supply only CommunityRating.
    #[default]
    Library,
    /// Use the community rating or media prior, even for metadata carrying vote counts.
    LibraryWithoutVotes,
}

impl QualityPolicy {
    fn in_band(self, title: &Title) -> bool {
        match self {
            Self::Library | Self::LibraryWithoutVotes => true,
            Self::VoteBand(style) => {
                let (rating, min, max) = style.thresholds();
                title.rating().is_some_and(|r| r >= rating)
                    && title.votes.is_some_and(|v| (min..=max).contains(&v))
            }
        }
    }

    fn weighted(self, title: &Title, prior: f64) -> f64 {
        if matches!(self, Self::LibraryWithoutVotes) {
            return title.rating().unwrap_or(prior);
        }
        if matches!(self, Self::Library) && (title.votes.is_none() || title.rating().is_none()) {
            return title.rating().unwrap_or(prior);
        }
        let v = f64::from(title.votes.unwrap_or(0));
        (v * title.rating().unwrap_or(0.0) + 150.0 * prior) / (v + 150.0)
    }

    pub fn score(self, profile: &Profile, title: &Title) -> f64 {
        let prior = match title.kind {
            MediaKind::Movie => 7.2,
            MediaKind::Series => 6.8,
        };
        let wr = self.weighted(title, prior);
        let base = 0.7 * profile.similarity(title) + 0.3 * (wr / 10.0).clamp(0.0, 1.0);
        if matches!(self, Self::LibraryWithoutVotes)
            || matches!(self, Self::Library) && (title.rating().is_none() || title.votes.is_none())
        {
            return base;
        }
        let popularity = match self {
            Self::VoteBand(_) => Some(title.popularity().unwrap_or(0.0)),
            Self::Library | Self::LibraryWithoutVotes => title.popularity(),
        };
        if popularity.is_some_and(|p| p > 500.0) && wr > 7.5 {
            return base * 1.05;
        }
        if title.votes.is_some_and(|v| v >= 100)
            && wr >= 7.0
            && popularity.is_some_and(|p| p <= 100.0)
        {
            return base * 1.10;
        }
        base
    }
}

#[derive(Debug)]
pub struct Options {
    pub quality: QualityPolicy,
    pub min_year: Option<u16>,
    pub max_year: Option<u16>,
    pub excluded_genres: HashSet<String>,
    /// Explicit suppressions apply even to rewatch rows.
    pub hidden_ids: HashSet<String>,
    /// Some(200) for capped libraries, None for complete external histories.
    pub profile_limit: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            quality: QualityPolicy::Library,
            min_year: None,
            max_year: None,
            excluded_genres: HashSet::new(),
            hidden_ids: HashSet::new(),
            profile_limit: Some(200),
        }
    }
}

/// A snapshot of one account and one media type. The caller owns the metadata and the clock.
pub struct Catalog<'a> {
    pub(crate) titles: IndexMap<&'a str, &'a Title>,
    history: Vec<&'a Interaction>,
    excluded_history_ids: HashSet<&'a str>,
    pub profile: Profile,
    ranker: CatalogRanker<'a>,
    pub(crate) options: Options,
    now: i64,
}

impl<'a> Catalog<'a> {
    pub fn new(
        kind: MediaKind,
        titles: &'a [Title],
        history: &'a [Interaction],
        now: i64,
        options: Options,
    ) -> Self {
        let titles: IndexMap<_, _> = titles
            .iter()
            .filter(|t| t.kind == kind && !t.id.is_empty())
            .map(|t| (t.id.as_str(), t))
            .collect();
        let mut history: Vec<_> = history
            .iter()
            .filter(|h| h.kind == kind && !h.id.is_empty())
            .collect();
        history.sort_by_key(|i| i.signal);
        let excluded_history_ids = history
            .iter()
            .filter(|i| !i.is_unwatched_intent())
            .map(|i| i.id.as_str())
            .collect();
        let mut seen = HashSet::new();
        history.retain(|i| seen.insert(i.id.as_str()));
        let evidence: Vec<_> = history
            .iter()
            .copied()
            .filter(|i| i.evidence(now) != 0.0)
            .collect();
        let sampled = sample(&evidence, options.profile_limit.unwrap_or(usize::MAX), now);
        let ranker = CatalogRanker::new(&titles, &sampled, now);
        let enriched = sampled
            .into_iter()
            .filter_map(|i| Some((i, *titles.get(i.id.as_str())?)));
        let profile = Profile::build(kind, enriched, now);
        Self {
            titles,
            history,
            excluded_history_ids,
            profile,
            ranker,
            options,
            now,
        }
    }

    fn visible(&self, t: &Title) -> bool {
        !self.options.hidden_ids.contains(&t.id)
            && !t
                .features
                .genres
                .iter()
                .any(|g| self.options.excluded_genres.contains(g))
    }

    pub(crate) fn eligible(&self, t: &Title) -> bool {
        self.eligible_with(t, self.options.quality)
    }

    fn eligible_with(&self, t: &Title, quality: QualityPolicy) -> bool {
        self.visible(t)
            && !self.excluded_history_ids.contains(t.id.as_str())
            && t.features.year.is_none_or(|y| {
                self.options.min_year.is_none_or(|n| y >= n)
                    && self.options.max_year.is_none_or(|n| y <= n)
            })
            && quality.in_band(t)
    }

    pub fn top_seeds(&self) -> Vec<&'a Interaction> {
        let seeds: Vec<_> = self
            .history
            .iter()
            .copied()
            .filter(|i| i.evidence(self.now) > 0.0)
            .collect();
        sample(&seeds, 15, self.now)
    }

    pub fn rated_seeds(&self, signal: Signal) -> Vec<&'a Interaction> {
        self.history
            .iter()
            .copied()
            .filter(|i| signal.rated() && i.signal == signal)
            .take(10)
            .collect()
    }

    pub fn because_seeds(&self, count: usize, rng: &mut impl Rng) -> Vec<&'a Interaction> {
        let mut pool = Vec::new();
        for signal in [Signal::Loved, Signal::Watched] {
            let mut recent: Vec<_> = self
                .history
                .iter()
                .copied()
                .filter(|i| i.signal == signal)
                .collect();
            recent.sort_by_key(|i| std::cmp::Reverse(i.last_watched.or(i.modified)));
            pool.extend(recent.into_iter().take(3));
        }
        pool.shuffle(rng);
        pool.truncate(count);
        pool
    }

    fn neighbours(
        &self,
        seeds: &[&Interaction],
        related: &Neighbours,
        quality: QualityPolicy,
    ) -> IndexMap<&'a str, &'a Title> {
        seeds
            .iter()
            .flat_map(|seed| {
                related
                    .get(&seed.id)
                    .into_iter()
                    .flatten()
                    .filter(move |id| *id != &seed.id)
            })
            .filter_map(|id| self.titles.get(id.as_str()).copied())
            .filter(|t| self.eligible_with(t, quality))
            .map(|t| (t.id.as_str(), t))
            .collect()
    }

    /// Preserve the recommendation provider's order for a single seed.
    pub fn because(
        &self,
        seed: &Interaction,
        related: &Neighbours,
        limit: usize,
    ) -> Vec<&'a Title> {
        if seed.kind != self.profile.kind
            || matches!(seed.signal, Signal::Disliked | Signal::Removed)
        {
            return vec![];
        }
        self.neighbours(&[seed], related, self.options.quality)
            .into_values()
            .take(limit)
            .collect()
    }

    pub fn from_rated(&self, signal: Signal, related: &Neighbours, limit: usize) -> Vec<&'a Title> {
        let candidates = self.neighbours(&self.rated_seeds(signal), related, self.options.quality);
        let mut ranked = self.rank(candidates.into_values(), self.options.quality);
        ranked.truncate(limit);
        ranked
    }

    fn rank(
        &self,
        titles: impl Iterator<Item = &'a Title>,
        quality: QualityPolicy,
    ) -> Vec<&'a Title> {
        let mut ranked: Vec<_> = titles
            .map(|t| {
                let score = if self.profile.processed_count() == 0 {
                    t.popularity().unwrap_or(0.0) * t.rating().unwrap_or(0.0)
                } else {
                    self.ranker.score(&self.profile, t, quality)
                };
                (t, score)
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.into_iter().map(|(t, _)| t).collect()
    }

    /// In cold starts the adapter supplies its own ordered fallback feed.
    pub fn fallback(&self, ordered_ids: &[String], limit: usize) -> Vec<&'a Title> {
        let mut seen = HashSet::new();
        ordered_ids
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .filter_map(|id| self.titles.get(id.as_str()).copied())
            .filter(|t| self.eligible(t))
            .take(limit)
            .collect()
    }

    /// Merge seeded neighbours with profile discovery, then rank and diversify.
    /// Returns a reserve of up to 3 * target (at most 100) for final hydration and display.
    pub fn top_picks(&self, related: &Neighbours, limit: usize) -> Vec<&'a Title> {
        self.ranked_top_picks(related, limit, self.options.quality)
    }

    /// Same reserve and order as the selected Top Picks mode. Explanations are
    /// computed only for returned cards. A score with no positive signal has no caption.
    pub fn explained_top_picks(
        &self,
        related: &Neighbours,
        limit: usize,
        personal_additions: bool,
    ) -> Vec<ExplainedPick<'a>> {
        let (ranked, policy) = if personal_additions {
            (
                self.top_picks_for_personal_additions(related, limit),
                QualityPolicy::LibraryWithoutVotes,
            )
        } else {
            (self.top_picks(related, limit), self.options.quality)
        };
        let intents: HashSet<_> = self
            .history
            .iter()
            .filter(|i| i.is_unwatched_intent())
            .map(|i| i.id.as_str())
            .collect();
        ranked
            .into_iter()
            .enumerate()
            .map(|(i, title)| {
                let reason = if personal_additions
                    && (i < limit.min(3) || self.profile.processed_count() == 0)
                    && title.library_added_at.is_some_and(|time| time <= self.now)
                {
                    Some(PickReason::NewLibraryAddition)
                } else if intents.contains(title.id.as_str()) {
                    Some(PickReason::PositiveIntent)
                } else {
                    self.ranker.reason(&self.profile, title, policy)
                };
                ExplainedPick { title, reason }
            })
            .collect()
    }

    fn ranked_top_picks(
        &self,
        related: &Neighbours,
        limit: usize,
        quality: QualityPolicy,
    ) -> Vec<&'a Title> {
        if limit == 0 || self.profile.processed_count() == 0 {
            return vec![];
        }
        let mut candidates = self.neighbours(&self.top_seeds(), related, quality);
        for i in self.history.iter().filter(|i| i.is_unwatched_intent()) {
            if let Some(&title) = self.titles.get(i.id.as_str())
                && self.eligible_with(title, quality)
            {
                candidates.insert(&title.id, title);
            }
        }
        let genres = self.profile.top(Axis::Genre, 5);
        let keywords = self.profile.top(Axis::Keyword, 5);
        let directors = self.profile.top(Axis::Director, 3);
        let cast = self.profile.top(Axis::Cast, 5);
        let countries = self.profile.top(Axis::Country, 5);
        let years = self.profile.top(Axis::Era, 1).first().and_then(|key| {
            if *key == "pre-1970s" {
                return Some(0..=1969);
            }
            let start = key.trim_end_matches('s').parse::<u16>().ok()?;
            Some(start..=start + 9)
        });
        for &title in self
            .titles
            .values()
            .filter(|t| self.eligible_with(t, quality))
        {
            let f = &title.features;
            if overlaps(&f.genres, &genres)
                || overlaps(&f.keywords, &keywords)
                || overlaps(&f.directors, &directors)
                || overlaps(&f.created_by, &directors)
                || overlaps(&f.cast, &cast)
                || overlaps(&f.countries, &countries)
                || f.year
                    .is_some_and(|y| years.as_ref().is_some_and(|r| r.contains(&y)))
            {
                candidates.insert(&title.id, title);
            }
        }
        let genre_cap = limit.saturating_mul(3) / 2;
        let mut counts = HashMap::new();
        self.rank(candidates.into_values(), quality)
            .into_iter()
            .filter(|t| {
                if let QualityPolicy::VoteBand(style) = quality {
                    // This second-stage gate uses the opposite media priors from the ranker.
                    let prior = match t.kind {
                        MediaKind::Movie => 6.8,
                        MediaKind::Series => 7.2,
                    };
                    if quality.weighted(t, prior) < style.thresholds().0 {
                        return false;
                    }
                }
                if let Some(g) = t.features.genres.first() {
                    let count = counts.entry(g.as_str()).or_insert(0);
                    if *count >= genre_cap {
                        return false;
                    }
                    *count += 1;
                }
                true
            })
            .take(limit.saturating_mul(3).min(100))
            .collect()
    }

    /// Preserve catalog order inside each creator's result set, directors first.
    pub fn from_creators(&self, limit: usize) -> Vec<&'a Title> {
        let (directors, cast) = self.profile.creators();
        let mut seen = HashSet::new();
        directors
            .into_iter()
            .map(|p| (true, p))
            .chain(cast.into_iter().map(|p| (false, p)))
            .flat_map(|(director, p)| {
                self.titles.values().copied().filter(move |t| {
                    let f = &t.features;
                    if director {
                        f.directors.iter().chain(&f.created_by).any(|k| k == p)
                    } else {
                        f.cast.iter().any(|k| k == p)
                    }
                })
            })
            .filter(|t| self.eligible(t) && seen.insert(t.id.as_str()))
            .take(limit)
            .collect()
    }

    pub fn rewatch(&self, limit: usize, rng: &mut impl Rng) -> Vec<&'a Title> {
        let watched: Vec<_> = self
            .history
            .iter()
            .copied()
            .filter(|i| {
                i.played != Some(false)
                    && matches!(i.signal, Signal::Watched | Signal::Loved | Signal::Liked)
            })
            .collect();
        let cutoff = self.now.saturating_sub(180 * DAY);
        let cooled: Vec<_> = watched
            .iter()
            .copied()
            .filter(|i| i.last_watched.is_none_or(|t| t < cutoff))
            .collect();
        let pool = if cooled.is_empty() { &watched } else { &cooled };
        let mut scored: Vec<_> = sample(pool, 50, self.now)
            .into_iter()
            .filter_map(|i| {
                let title = *self.titles.get(i.id.as_str())?;
                if !self.visible(title) {
                    return None;
                }
                let base = if self.profile.processed_count() == 0 {
                    i.interest(self.now)
                } else {
                    self.options.quality.score(&self.profile, title)
                };
                let boost = match i.signal {
                    Signal::Loved => 1.2,
                    Signal::Liked => 1.1,
                    _ => 1.0,
                };
                Some((title, base * boost))
            })
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(limit.saturating_mul(2));
        scored.shuffle(rng);
        scored.truncate(limit);
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.into_iter().map(|(t, _)| t).collect()
    }
}

fn overlaps(values: &[String], keys: &[&str]) -> bool {
    values.iter().any(|v| keys.contains(&v.as_str()))
}

/// Merge two independently ranked media types movie-first, retaining the longer tail.
pub fn interleave<T>(movies: Vec<T>, series: Vec<T>) -> Vec<T> {
    let n = movies.len().max(series.len());
    let (mut m, mut s) = (movies.into_iter(), series.into_iter());
    (0..n)
        .flat_map(|_| [m.next(), s.next()].into_iter().flatten())
        .collect()
}
