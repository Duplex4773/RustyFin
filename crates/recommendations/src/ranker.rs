use super::{Interaction, MediaKind, Profile, QualityPolicy, Signal, Title};
use crate::library_recency::LibraryRecency;
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

use crate::PickReason;

struct ScoreParts {
    quality: f64,
    timing: f64,
    taste_weight: f64,
    genre: f64,
    year: f64,
    details: f64,
    prior: f64,
}

const TASTE_WITHOUT_VOTES: f64 = 0.24;

#[derive(Clone, Copy, Default)]
struct Frequency {
    titles: f64,
    interest: f64,
}

impl Frequency {
    fn observe(&mut self, weight: f64) {
        self.titles += 1.0;
        self.interest += weight;
    }

    // Log of the user's share divided by the library's share. Eight equivalent
    // catalog draws smooth sparse histories. Cap a single rare feature's influence.
    fn log_lift(self, total: Frequency) -> f64 {
        if self.titles == 0.0 || total.interest == 0.0 {
            return 0.0;
        }
        let expected = self.titles / total.titles;
        ((self.interest + 8.0 * expected) / ((total.interest + 8.0) * expected))
            .ln()
            .clamp(-2.0, 2.0)
    }
}

/// Precompute the preference for each genre and release year relative to the
/// accessible catalog. A ubiquitous feature alone carries no personal evidence.
pub(crate) struct CatalogRanker<'a> {
    genres: HashMap<&'a str, f64>,
    years: HashMap<u16, f64>,
    taste_weight: f64,
    recency: LibraryRecency,
}

impl<'a> CatalogRanker<'a> {
    pub(crate) fn new(
        titles: &IndexMap<&str, &'a Title>,
        history: &[&Interaction],
        now: i64,
    ) -> Self {
        let weights: HashMap<_, _> = history
            .iter()
            .map(|i| {
                let weight = match i.signal {
                    Signal::Loved => 2.5,
                    Signal::Liked => 1.5,
                    Signal::Watched => 1.0,
                    Signal::Added => 0.3,
                    Signal::InProgress | Signal::Disliked | Signal::Removed => 0.0,
                };
                (i.id.as_str(), weight)
            })
            .collect();
        let mut genres: HashMap<&str, Frequency> = HashMap::new();
        let mut years: HashMap<u16, Frequency> = HashMap::new();
        let mut total = Frequency::default();
        let (mut rated, mut with_votes) = (0_u32, 0_u32);
        let mut seen = HashSet::new();
        for &t in titles.values() {
            let w = weights.get(t.id.as_str()).copied().unwrap_or(0.0);
            total.observe(w);
            seen.clear();
            for g in &t.features.genres {
                if !g.is_empty() && seen.insert(g.as_str()) {
                    genres.entry(g).or_default().observe(w);
                }
            }
            if let Some(y) = t.features.year {
                years.entry(y).or_default().observe(w);
            }
            if t.rating().is_some() {
                rated += 1;
                with_votes += u32::from(t.votes.is_some_and(|v| v > 0));
            }
        }
        let genres = genres
            .into_iter()
            .map(|(g, f)| (g, f.log_lift(total)))
            .collect();
        let year_scores = years
            .keys()
            .map(|&year| {
                let mut window = Frequency::default();
                for y in year.saturating_sub(7)..=year.saturating_add(7) {
                    if let Some(f) = years.get(&y) {
                        let weight = 1.0 - f64::from(year.abs_diff(y)) / 8.0;
                        window.titles += weight * f.titles;
                        window.interest += weight * f.interest;
                    }
                }
                (year, window.log_lift(total))
            })
            .collect();
        // Use one scale across the row, including when only some titles have votes.
        let coverage = f64::from(with_votes) / f64::from(rated.max(1));
        Self {
            genres,
            years: year_scores,
            taste_weight: TASTE_WITHOUT_VOTES - 0.19 * coverage,
            recency: LibraryRecency::new(titles, history, now),
        }
    }

    fn parts(&self, profile: &Profile, t: &Title, policy: QualityPolicy) -> ScoreParts {
        let prior = match t.kind {
            MediaKind::Movie => 7.2,
            MediaKind::Series => 6.8,
        };
        let (votes, taste_weight) = match policy {
            QualityPolicy::LibraryWithoutVotes => (None, TASTE_WITHOUT_VOTES),
            _ => (t.votes, self.taste_weight),
        };
        let quality = match (t.rating(), votes) {
            (Some(r), Some(n)) => (r * f64::from(n) + 20.0 * prior) / (f64::from(n) + 20.0),
            (Some(r), None) => r,
            (None, _) => prior,
        };
        let mut genre_lift = 0.0;
        let mut n = 0;
        for (index, g) in t.features.genres.iter().enumerate() {
            if !t.features.genres[..index].contains(g)
                && let Some(score) = self.genres.get(g.as_str())
            {
                genre_lift += score;
                n += 1;
            }
        }
        let year_lift = t
            .features
            .year
            .and_then(|y| self.years.get(&y))
            .copied()
            .unwrap_or(0.0);
        // Preserve credit, tag and country matches when the server supplies them.
        let details = profile.detail_similarity(t).clamp(-2.0, 2.0);
        let timing = self.recency.adjustment(t.library_added_at);
        ScoreParts {
            quality,
            timing,
            taste_weight,
            genre: genre_lift / f64::from(n.max(1)),
            year: year_lift,
            details: 0.5 * details,
            prior,
        }
    }

    pub(crate) fn score(&self, profile: &Profile, t: &Title, policy: QualityPolicy) -> f64 {
        let p = self.parts(profile, t, policy);
        p.quality / 10.0 + p.timing + p.taste_weight * (p.genre + p.year + p.details)
    }

    pub(crate) fn reason(
        &self,
        profile: &Profile,
        t: &Title,
        policy: QualityPolicy,
    ) -> Option<PickReason> {
        let p = self.parts(profile, t, policy);
        // Compare the rating with the media-kind prior so a missing rating never
        // earns a quality explanation. All five contributions are in score units.
        let values = [
            p.timing,
            (p.quality - p.prior) / 10.0,
            p.taste_weight * p.genre,
            p.taste_weight * p.year,
            p.taste_weight * p.details,
        ];
        let (axis, _) = values
            .into_iter()
            .enumerate()
            .filter(|(_, value)| *value > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(match axis {
            0 => PickReason::LibraryTiming,
            1 => PickReason::CommunityRating,
            2 => PickReason::Genre(
                t.features
                    .genres
                    .iter()
                    .filter_map(|g| Some((g, self.genres.get(g.as_str())?)))
                    .max_by(|a, b| a.1.total_cmp(b.1))?
                    .0
                    .clone(),
            ),
            3 => PickReason::ReleasePeriod(t.features.year?),
            _ => PickReason::MetadataAffinity,
        })
    }
}
