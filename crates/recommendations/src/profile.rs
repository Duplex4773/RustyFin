use crate::{Interaction, MediaKind, Title, era, runtime};
use indexmap::IndexMap;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    Genre,
    Keyword,
    Director,
    Cast,
    Era,
    Country,
    Runtime,
}

impl Axis {
    fn weight(self) -> f64 {
        match self {
            Self::Genre | Self::Director | Self::Cast => 0.9,
            Self::Keyword => 0.7,
            Self::Era => 0.6,
            Self::Runtime | Self::Country => 0.3,
        }
    }

    fn cap(self) -> f64 {
        match self {
            Self::Genre => 50.0,
            Self::Keyword => 40.0,
            Self::Director | Self::Cast => 30.0,
            Self::Era | Self::Runtime => 25.0,
            Self::Country => 20.0,
        }
    }
}

#[derive(Default, Debug)]
struct Value {
    score: f64,
    count: usize,
}

#[derive(Default, Debug)]
struct Dimension {
    values: IndexMap<String, Value>,
    /// Cached once per build so ranking a library is linear in candidate features.
    max: f64,
}

#[derive(Debug)]
pub struct Profile {
    pub kind: MediaKind,
    dimensions: IndexMap<Axis, Dimension>,
    processed: HashSet<String>,
    pub average_episodes: Option<f64>,
}

impl Profile {
    /// Build from enriched history titles, after sampling. An account has one profile per kind.
    pub fn build<'a>(
        kind: MediaKind,
        items: impl IntoIterator<Item = (&'a Interaction, &'a Title)>,
        now: i64,
    ) -> Self {
        let mut profile = Self {
            kind,
            dimensions: IndexMap::new(),
            processed: HashSet::new(),
            average_episodes: None,
        };
        let (mut episodes, mut weights) = (0.0, 0.0);
        for (item, title) in items {
            if let Some(evidence) = profile.accumulate(item, title, now)
                && kind == MediaKind::Series
                && let Some(count) = title.features.episode_count.filter(|n| *n > 0)
            {
                episodes += f64::from(count) * evidence;
                weights += evidence;
            }
        }
        if weights > 0.0 {
            profile.average_episodes = Some(episodes / weights);
        }
        profile.finish(true);
        profile
    }

    /// Add newly discovered interactions. Rebuild the profile for edits and removals.
    /// A real update decays existing scores once. Replaying the same batch is a no-op.
    pub fn extend_new<'a>(
        &mut self,
        items: impl IntoIterator<Item = (&'a Interaction, &'a Title)>,
        now: i64,
    ) {
        let fresh = items
            .into_iter()
            .filter(|(i, t)| self.accepts(i, t) && i.evidence(now) != 0.0)
            .collect::<Vec<_>>();
        if fresh.is_empty() {
            return;
        }
        for d in self.dimensions.values_mut() {
            for v in d.values.values_mut() {
                v.score *= 0.98;
            }
        }
        for (item, title) in fresh {
            self.accumulate(item, title, now);
        }
        self.finish(false);
    }

    fn accepts(&self, item: &Interaction, title: &Title) -> bool {
        item.kind == self.kind
            && title.kind == self.kind
            && item.id == title.id
            && item.signal != crate::Signal::Removed
            && !item.id.is_empty()
            && !self.processed.contains(&item.id)
    }

    fn accumulate(&mut self, item: &Interaction, title: &Title, now: i64) -> Option<f64> {
        if !self.accepts(item, title) {
            return None;
        }
        let w = item.evidence(now);
        if w == 0.0 {
            return None;
        }
        self.processed.insert(item.id.clone());
        let mut add = |axis: Axis, key: &str, position: f64| {
            if key.is_empty() {
                return;
            }
            let dim = self.dimensions.entry(axis).or_default();
            let entry = dim.values.entry(key.to_owned()).or_default();
            entry.score += w * axis.weight() * position;
            entry.count += 1;
        };
        let f = &title.features;
        for (g, position) in f.genres.iter().zip([1.0, 0.8, 0.5]) {
            add(Axis::Genre, g, position);
        }
        for k in &f.keywords {
            add(Axis::Keyword, k, 1.0);
        }
        for p in f.created_by.iter().chain(&f.directors) {
            add(Axis::Director, p, 1.0);
        }
        for (p, position) in f.cast.iter().zip([1.0, 0.7, 0.49]) {
            add(Axis::Cast, p, position);
        }
        for c in &f.countries {
            add(Axis::Country, c, 1.0);
        }
        if let Some(y) = f.year {
            add(Axis::Era, era(y), 1.0);
        }
        if let Some(r) = f.minutes.and_then(|m| runtime(self.kind, m)) {
            add(Axis::Runtime, r, 1.0);
        }
        Some(w)
    }

    fn finish(&mut self, frequency_boost: bool) {
        for (&axis, dim) in &mut self.dimensions {
            dim.max = 0.0;
            for value in dim.values.values_mut() {
                if frequency_boost && !matches!(axis, Axis::Era | Axis::Country) && value.count > 1
                {
                    value.score *= 1.0 + 0.1 * (value.count as f64).ln();
                }
                value.score = value.score.clamp(-axis.cap(), axis.cap());
                dim.max = dim.max.max(value.score);
            }
        }
    }

    pub fn processed_count(&self) -> usize {
        self.processed.len()
    }

    pub fn raw(&self, axis: Axis, key: &str) -> f64 {
        self.dimensions
            .get(&axis)
            .and_then(|d| d.values.get(key))
            .map_or(0.0, |v| v.score)
    }

    fn normalized(&self, axis: Axis, key: &str) -> f64 {
        let Some(dim) = self.dimensions.get(&axis) else {
            return 0.0;
        };
        let score = dim.values.get(key).map_or(0.0, |v| v.score);
        if dim.max > 0.0 {
            score / dim.max
        } else {
            score
        }
    }

    pub fn top(&self, axis: Axis, limit: usize) -> Vec<&str> {
        self.by_frequency(axis, limit, 1)
    }

    fn by_frequency(&self, axis: Axis, limit: usize, min_count: usize) -> Vec<&str> {
        let Some(dim) = self.dimensions.get(&axis) else {
            return Vec::new();
        };
        let mut values: Vec<_> = dim
            .values
            .iter()
            .filter(|(_, v)| v.count >= min_count && v.score > 0.0)
            .collect();
        values.sort_by(|a, b| b.1.score.total_cmp(&a.1.score));
        values
            .into_iter()
            .take(limit)
            .map(|(k, _)| k.as_str())
            .collect()
    }

    /// Up to three recurring directors and three recurring cast members.
    pub fn creators(&self) -> (Vec<&str>, Vec<&str>) {
        let mut directors = self.by_frequency(Axis::Director, 3, 2);
        if directors.is_empty() && self.processed.len() < 5 {
            directors = self.top(Axis::Director, 1);
        }
        (directors, self.by_frequency(Axis::Cast, 3, 2))
    }

    fn average<'a>(&self, axis: Axis, keys: impl Iterator<Item = &'a String>) -> f64 {
        let mut score = 0.0;
        let mut count = 0;
        for key in keys.filter(|k| !k.is_empty()) {
            score += self.normalized(axis, key);
            count += 1;
        }
        if count == 0 {
            0.0
        } else {
            axis.weight() * score / f64::from(count)
        }
    }

    /// Signed, unbounded sum of feature similarities. Runtime is a discovery axis only.
    pub fn similarity(&self, title: &Title) -> f64 {
        if title.kind != self.kind {
            return 0.0;
        }
        let f = &title.features;
        self.average(Axis::Genre, f.genres.iter())
            + f.year.map_or(0.0, |y| {
                Axis::Era.weight() * self.normalized(Axis::Era, era(y))
            })
            + self.detail_similarity(title)
    }

    pub(crate) fn detail_similarity(&self, title: &Title) -> f64 {
        let f = &title.features;
        self.average(Axis::Keyword, f.keywords.iter())
            + self.average(Axis::Cast, f.cast.iter().take(5))
            + self.average(Axis::Director, f.directors.iter().chain(&f.producers))
            + self.average(Axis::Country, f.countries.iter())
    }
}
