//! Isolated metadata challenger used by the chronological MovieLens experiment.
use super::recent_match::{genre_weights, similarity};
use rustyfin_recommendations::{Interaction, Signal, Title};
use std::collections::{HashMap, HashSet};

const RATING_BINS: usize = 11;

pub(super) struct Signals {
    pub nearest: f64,
    pub recent: f64,
    pub calibration: f64,
}

pub(super) struct MetadataModel<'a> {
    frequencies: HashMap<&'a str, f64>,
    seeds: Vec<&'a Title>,
    bins: [f64; RATING_BINS],
}

fn rating_bin(t: &Title) -> Option<usize> {
    t.rating
        .filter(|r| r.is_finite() && (0.0..=10.0).contains(r))
        .map(|r| r.round() as usize)
}

impl<'a> MetadataModel<'a> {
    pub(super) fn new(titles: &'a [Title], history: &[Interaction]) -> Self {
        let index: HashMap<_, _> = titles.iter().map(|t| (t.id.as_str(), t)).collect();
        let mut df = HashMap::new();
        let mut library = [0.0; RATING_BINS];
        let mut chosen = [0.0; RATING_BINS];
        for t in titles {
            for g in t.features.genres.iter().collect::<HashSet<_>>() {
                *df.entry(g.as_str()).or_insert(0) += 1;
            }
            if let Some(b) = rating_bin(t) {
                library[b] += 1.0;
            }
        }
        let frequencies = genre_weights(titles.len(), df);
        let mut positive = vec![];
        for h in history {
            let Some(t) = index.get(h.id.as_str()).copied() else {
                continue;
            };
            let w = match h.signal {
                Signal::Loved => 2.5,
                Signal::Liked => 1.5,
                Signal::Watched => 1.0,
                _ => continue,
            };
            if let Some(b) = rating_bin(t) {
                chosen[b] += w;
            }
            positive.push((h.last_watched, t));
        }
        positive.sort_by_key(|(time, t)| (std::cmp::Reverse(*time), &t.id));
        let mut seeds: Vec<&Title> = vec![];
        for (_, t) in positive {
            if seeds.len() == 6 {
                break;
            }
            if seeds.iter().all(|s| similarity(s, t, &frequencies) <= 0.90) {
                seeds.push(t);
            }
        }
        // An ordinal rating can be a poor linear predictor of future choices. Learn a
        // heavily smoothed one-dimensional histogram using only this viewer's history.
        let denom_library = library.iter().sum::<f64>();
        let denom_chosen = chosen.iter().sum::<f64>();
        let mut bins = [0.0; RATING_BINS];
        for (b, out) in bins.iter_mut().enumerate() {
            let smooth = |v: &[f64; RATING_BINS]| {
                v[b] + if b > 0 { 0.5 * v[b - 1] } else { 0.0 }
                    + if b + 1 < RATING_BINS {
                        0.5 * v[b + 1]
                    } else {
                        0.0
                    }
            };
            let prior = smooth(&library) / denom_library.max(1.0);
            if prior > 0.0 && denom_chosen > 0.0 {
                *out = ((smooth(&chosen) + 16.0 * prior) / ((denom_chosen + 16.0) * prior))
                    .ln()
                    .clamp(-2.0, 2.0);
            }
        }
        Self {
            frequencies,
            seeds,
            bins,
        }
    }

    pub(super) fn score(&self, title: &Title) -> Signals {
        let mut nearest: f64 = 0.0;
        let mut recent: f64 = 0.0;
        for (i, s) in self.seeds.iter().enumerate() {
            let v = similarity(s, title, &self.frequencies);
            nearest = nearest.max(v);
            if i == 0 {
                recent = v;
            }
        }
        Signals {
            nearest,
            recent,
            calibration: rating_bin(title).map_or(0.0, |b| self.bins[b]),
        }
    }
}
