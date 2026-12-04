use super::{Item, Page, Server, Shelf, ShelfKind, federation::copies, read};
use crate::preferences::{HomePreferences, RecommendationMode};
use anyhow::{Context, Result, ensure};
use rustyfin_recommendations::{Features, Interaction, Signal, Title};
pub use rustyfin_recommendations::{MediaKind, PickReason};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

mod shelves;

pub(super) const LIMIT: usize = 24;
const TICKS: u64 = 10_000_000;
const FIELDS: &str = "DateCreated,Genres,Tags,People,ProductionLocations,ProviderIds";

pub fn per_kind(kind: MediaKind) -> ShelfKind {
    match kind {
        MediaKind::Movie => ShelfKind::MoviePicks,
        MediaKind::Series => ShelfKind::SeriesPicks,
    }
}

fn jellyfin_type(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Movie => "Movie",
        MediaKind::Series => "Series",
    }
}

fn timestamp(date: Option<&str>) -> Option<i64> {
    let date = date?;
    chrono::DateTime::parse_from_rfc3339(date)
        .ok()
        .map(|t| t.timestamp())
        .or_else(|| {
            // Some Jellyfin installations serialize their UTC database values without a suffix.
            chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|t| t.and_utc().timestamp())
        })
}

fn unique<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .map(str::trim)
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .map(str::to_owned)
        .collect()
}

fn features(item: &Item) -> Features {
    let editions = || std::iter::once(item).chain(&item.copies);
    let people = |role: &str| {
        unique(
            editions()
                .flat_map(|i| i.people.iter().flatten())
                .filter(|p| p.kind.as_deref() == Some(role))
                .map(|p| {
                    if p.id.is_empty() {
                        p.name.as_str()
                    } else {
                        p.id.as_str()
                    }
                }),
        )
    };
    let strings = |field: fn(&Item) -> &Option<Vec<String>>| {
        unique(
            editions()
                .flat_map(|i| field(i).iter().flatten())
                .map(String::as_str),
        )
    };
    Features {
        genres: strings(|i| &i.genres),
        keywords: strings(|i| &i.tags),
        countries: strings(|i| &i.production_locations),
        cast: people("Actor"),
        directors: people("Director"),
        producers: people("Producer"),
        created_by: people("Creator"),
        year: editions()
            .find_map(|i| i.production_year)
            .and_then(|y| u16::try_from(y).ok())
            .filter(|&y| y > 0),
        minutes: editions().find_map(|i| minutes(i.run_time_ticks)),
        ..Default::default()
    }
}

fn minutes(ticks: Option<u64>) -> Option<u32> {
    u32::try_from(ticks? / (60 * TICKS)).ok().filter(|&m| m > 0)
}

#[derive(Default)]
struct Evidence {
    favourite: bool,
    rating: Option<f64>,
    episode_rating: Option<f64>,
    played: bool,
    count: u32,
    position: u64,
    duration: u64,
    title_played: Option<bool>,
    latest: Option<i64>,
}

// Jellyfin provides no per-edition rating timestamp. An explicit dislike
// dominates conflicting aliases. For other votes retain the strongest approval.
fn combined_rating(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) if a.min(b) <= 4.0 => Some(a.min(b)),
        (Some(a), Some(b)) => Some(a.max(b)),
        _ => a.or(b),
    }
}

impl Evidence {
    fn observe(&mut self, item: &Item, episode: bool) {
        let Some(data) = &item.user_data else { return };
        self.favourite |= data.is_favorite == Some(true);
        let rating = match (data.likes, data.rating.filter(|r| (0.0..=10.0).contains(r))) {
            // Jellyfin stores a binary vote as 10 or 1. Keep Likes distinct from Favourites.
            (Some(true), None | Some(10.0)) => Some(8.0),
            (Some(false), None) => Some(1.0),
            (_, numeric) => numeric.map(|r| r.max(1.0)),
        };
        let target = if episode {
            &mut self.episode_rating
        } else {
            &mut self.rating
        };
        *target = combined_rating(*target, rating);
        let count = data.play_count.unwrap_or(0);
        let played = data.played.unwrap_or(count > 0);
        if !episode && let Some(completed) = data.played {
            self.title_played = Some(self.title_played.unwrap_or(false) || completed);
        }
        self.played |= played;
        if let Some(duration) = item.run_time_ticks.filter(|&t| t > 0)
            && (self.duration == 0 || episode && (played || item.position() > 0))
        {
            self.duration = duration / TICKS;
        }
        // Watching several episodes (or replaying one) isn't a repeat play of the show.
        self.count = self
            .count
            .max(if episode { u32::from(played) } else { count });
        self.latest = self.latest.max(timestamp(data.last_played_date.as_deref()));
        self.position = self.position.max(item.position() / TICKS);
    }

    fn merge(&mut self, other: &Self) {
        self.favourite |= other.favourite;
        self.rating = combined_rating(self.rating, other.rating);
        self.episode_rating = combined_rating(self.episode_rating, other.episode_rating);
        self.played |= other.played;
        if let Some(played) = other.title_played {
            self.title_played = Some(self.title_played.unwrap_or(false) || played);
        }
        self.count = self.count.max(other.count);
        self.latest = self.latest.max(other.latest);
        self.position = self.position.max(other.position);
        if other.duration > 0 {
            self.duration = other.duration;
        }
    }

    fn interaction(&self, title: &Title, liked: bool) -> Option<Interaction> {
        let rating = self
            .rating
            .or(self.episode_rating)
            .map(|r| Signal::from_history(Some(r), self.count));
        let signal = if rating == Some(Signal::Disliked) {
            Signal::Disliked
        } else if self.favourite {
            Signal::Loved
        } else if let Some(signal) = rating {
            signal
        } else if liked {
            Signal::Liked
        } else if self.played {
            Signal::from_history(None, self.count)
        } else if self.position > 0 || self.latest.is_some() || self.count > 0 {
            Signal::InProgress
        } else {
            return None;
        };
        let mut h = Interaction::new(&title.id, title.kind, signal);
        h.played = Some(self.title_played.unwrap_or(self.played));
        h.play_count = self.count;
        h.marked_watched = self.played && self.count == 0;
        h.last_watched = self.latest;
        h.duration_seconds = self.duration;
        h.watched_seconds = if self.played {
            self.position.max(h.duration_seconds)
        } else {
            self.position
        };
        h.total_watched_seconds = h
            .duration_seconds
            .saturating_mul(u64::from(self.count))
            .saturating_add(self.position);
        Some(h)
    }
}

// All IDs in a snapshot belong to a single authenticated account and a single media kind.
struct Snapshot {
    kind: MediaKind,
    titles: Vec<Title>,
    groups: Vec<Item>,
    index: HashMap<String, usize>,
    evidence: Vec<Evidence>,
    denied: HashSet<String>,
    watch_later: std::collections::BTreeSet<String>,
    episode_runtime: Vec<Option<u64>>,
    episode_count: Vec<u32>,
}

fn accessible(item: &Item) -> bool {
    !item.id.is_empty() && item.play_access.as_deref() != Some("None")
}

fn available(item: &Item) -> bool {
    accessible(item) && item.location_type.as_deref() != Some("Virtual")
}

impl Snapshot {
    fn new(kind: MediaKind, items: Vec<Item>) -> Self {
        let denied = items
            .iter()
            .filter(|i| !accessible(i))
            .map(|i| i.id.clone())
            .collect();
        let groups = copies(
            items
                .into_iter()
                .filter(|i| accessible(i) && i.kind == jellyfin_type(kind))
                .collect(),
        );
        let mut index = HashMap::new();
        let mut titles = Vec::with_capacity(groups.len());
        let mut evidence = Vec::with_capacity(groups.len());
        for (i, group) in groups.iter().enumerate() {
            let mut title = Title::new(&group.id, kind);
            title.features = features(group);
            let mut e = Evidence::default();
            for copy in std::iter::once(group).chain(&group.copies) {
                index.insert(copy.id.clone(), i);
                title.library_added_at = title
                    .library_added_at
                    .max(timestamp(copy.date_created.as_deref()));
                title.rating = title.rating.or(copy.community_rating);
                e.observe(copy, false);
            }
            titles.push(title);
            evidence.push(e);
        }
        let len = groups.len();
        Self {
            kind,
            titles,
            groups,
            index,
            evidence,
            denied,
            watch_later: Default::default(),
            episode_runtime: vec![None; len],
            episode_count: vec![0; len],
        }
    }

    fn episode(&mut self, item: Item) {
        let Some(&i) = item.series_id.as_ref().and_then(|id| self.index.get(id)) else {
            return;
        };
        if item.kind != "Episode" || !available(&item) {
            return;
        }
        self.episode_count[i] += 1;
        self.episode_runtime[i] =
            self.episode_runtime[i].or(item.run_time_ticks.filter(|&t| t >= TICKS * 60));
        self.titles[i].features.episode_count = Some(self.episode_count[i]);
        if let Some(m) = minutes(self.episode_runtime[i]) {
            self.titles[i].features.minutes = Some(m);
        }
        self.evidence[i].observe(&item, true);
    }

    fn history(&self, prefs: &HomePreferences, origin: &str) -> Vec<Interaction> {
        let saved: HashSet<_> = self
            .watch_later
            .iter()
            .filter_map(|id| self.index.get(id))
            .collect();
        let liked: HashSet<_> = prefs
            .featured
            .more_like
            .iter()
            .flat_map(|entry| &entry.copies)
            .filter(|key| key.account == origin)
            .filter_map(|key| self.index.get(&key.title))
            .collect();
        self.titles
            .iter()
            .zip(&self.evidence)
            .enumerate()
            .filter_map(|(i, (t, e))| {
                let saved = saved.contains(&i);
                let mut interaction = e
                    .interaction(t, liked.contains(&i))
                    .or_else(|| saved.then(|| Interaction::new(&t.id, t.kind, Signal::Added)))?;
                interaction.saved |= saved;
                Some(interaction)
            })
            .collect()
    }

    fn resolve(&self, ranked: Vec<&Title>) -> Vec<Item> {
        ranked
            .into_iter()
            .filter_map(|t| self.playable(t))
            .collect()
    }

    fn playable(&self, t: &Title) -> Option<Item> {
        let group = &self.groups[*self.index.get(&t.id)?];
        let mut editions = std::iter::once(group)
            .chain(&group.copies)
            .filter(|i| available(i));
        let mut primary = editions.next()?.clone();
        primary.copies = editions.cloned().collect();
        Some(primary)
    }

    // Similar is also user-scoped. A newly arrived title or an alternate provider
    // edition may appear between the paged Items read and the Similar requests.
    fn with_new_neighbours(&self, results: &[(String, Vec<Item>)]) -> Option<Self> {
        let mut seen = HashSet::new();
        let extra: Vec<_> = results
            .iter()
            .flat_map(|(_, items)| items)
            .filter(|i| {
                i.kind == jellyfin_type(self.kind)
                    && accessible(i)
                    && !self.denied.contains(&i.id)
                    && !self.index.contains_key(&i.id)
                    && seen.insert(&i.id)
            })
            .cloned()
            .collect();
        if extra.is_empty() {
            return None;
        }
        let mut all = self.groups.clone();
        all.extend(extra);
        let mut extended = Self::new(self.kind, all);
        extended.watch_later.clone_from(&self.watch_later);
        for (old, title) in self.titles.iter().enumerate() {
            if self.episode_count[old] == 0 {
                continue;
            }
            let i = extended.index[&title.id];
            extended.evidence[i].merge(&self.evidence[old]);
            extended.episode_count[i] += self.episode_count[old];
            extended.episode_runtime[i] = extended.episode_runtime[i].or(self.episode_runtime[old]);
            extended.titles[i].features.episode_count = Some(extended.episode_count[i]);
            extended.titles[i].features.minutes =
                minutes(extended.episode_runtime[i]).or(extended.titles[i].features.minutes);
        }
        Some(extended)
    }
}

fn active(cancelled: &AtomicBool) -> Result<()> {
    ensure!(
        !cancelled.load(Ordering::Relaxed),
        "Recommendation request superseded"
    );
    Ok(())
}

impl Server {
    fn recommendation_pages(
        &self,
        kind: &str,
        fields: &str,
        cancel: &AtomicBool,
        mut consume: impl FnMut(Item),
    ) -> Result<()> {
        let mut offset = 0;
        loop {
            active(cancel)?;
            let mut req = self.shelf_query(kind)?.query(&[
                ("limit", "200"),
                ("startIndex", &offset.to_string()),
                ("sortBy", "SortName"),
                ("sortOrder", "Ascending"),
            ]);
            if !fields.is_empty() {
                req = req.query(&[("fields", fields)]);
            }
            if kind == "Episode" {
                req = req.query(&[("enableImages", "false")]);
            }
            let mut page: Page = read(req)?;
            let end = page.items.is_empty();
            offset += page.items.len();
            self.identify_items(&mut page.items);
            for item in page.items {
                consume(item);
            }
            if end || offset >= page.total_record_count {
                return Ok(());
            }
        }
    }

    pub(super) fn recommendation_rows(
        &self,
        kind: MediaKind,
        prefs: &HomePreferences,
        cancelled: &AtomicBool,
    ) -> Result<Vec<Shelf>> {
        let origin = self
            .identity()
            .context("Missing recommendation profile")?
            .key();
        let mut items = Vec::new();
        self.recommendation_pages(jellyfin_type(kind), FIELDS, cancelled, |i| items.push(i))?;
        let mut snapshot = Snapshot::new(kind, items);
        snapshot.watch_later = self.watch_later().unwrap_or_default();
        if kind == MediaKind::Series {
            self.recommendation_pages("Episode", "", cancelled, |i| snapshot.episode(i))?;
        }
        snapshot.rows(
            prefs,
            &origin,
            chrono::Utc::now().timestamp(),
            |id| self.similar_with_fields(id, FIELDS),
            |seed, cached| self.because_for_seed(&seed.id, &seed.name, &seed.kind, cached),
            cancelled,
        )
    }
}

#[cfg(test)]
mod tests;
