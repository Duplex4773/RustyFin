use crate::{Axis, Catalog, Profile, QualityPolicy, Title};
use rand::{Rng, seq::IndexedRandom};

/// Values inside a genre or keyword constraint are alternatives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Constraint {
    Genre(Vec<String>),
    Keyword(Vec<String>),
    Country(String),
    Years(u16, u16),
    Runtime(String),
}

impl Constraint {
    fn matches(&self, title: &Title) -> bool {
        let f = &title.features;
        match self {
            Self::Genre(keys) => f.genres.iter().any(|g| keys.contains(g)),
            Self::Keyword(keys) => f.keywords.iter().any(|k| keys.contains(k)),
            Self::Country(code) => f.countries.contains(code),
            Self::Years(start, end) => f.year.is_some_and(|y| (*start..=*end).contains(&y)),
            Self::Runtime(key) => {
                f.minutes.and_then(|m| crate::runtime(title.kind, m)) == Some(key.as_str())
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Theme {
    pub anchors: Vec<Constraint>,
    pub flavors: Vec<Constraint>,
    pub fallbacks: Vec<Constraint>,
}

impl Theme {
    /// Feature-match component before blending with the candidate's profile/quality score.
    pub fn match_score(&self, title: &Title, quality: QualityPolicy) -> f64 {
        let matches = |c: &&Constraint| {
            // Provider discovery summaries omit these two fields; an issued query is the evidence.
            if matches!(quality, QualityPolicy::VoteBand(_))
                && matches!(c, Constraint::Keyword(_) | Constraint::Runtime(_))
            {
                true
            } else {
                c.matches(title)
            }
        };
        let anchors = self.anchors.iter().filter(matches).count();
        let bonus = if anchors > 1 && anchors == self.anchors.len() {
            2.0
        } else if self.anchors.is_empty() {
            0.0
        } else {
            0.5 * anchors as f64 / self.anchors.len() as f64
        };
        anchors as f64
            + bonus
            + 0.7 * self.flavors.iter().filter(matches).count() as f64
            + 0.3 * self.fallbacks.iter().filter(matches).count() as f64
    }
}

impl Profile {
    /// Generate the core, blended, and exploratory recipes. An unavailable anchor suppresses its row.
    /// Keys are opaque; the adapter resolves them to display names when building shelf headings.
    pub fn themes(&self, rng: &mut impl Rng) -> Vec<Theme> {
        let genres = self.top(Axis::Genre, 5);
        let keywords = self.top(Axis::Keyword, 10);
        let countries = self.top(Axis::Country, 2);
        let runtimes = self.top(Axis::Runtime, 2);
        let gold: Vec<_> = genres.iter().take(3).copied().collect();
        let mut rows = Vec::new();
        if let Some(&core) = gold.choose(rng) {
            let mut theme = Theme {
                anchors: vec![genre(core)],
                ..Default::default()
            };
            let top_keywords = &keywords[..keywords.len().min(3)];
            let keyword_count = rng.random_range(1..=2);
            for &keyword in top_keywords.choose_multiple(rng, keyword_count) {
                theme
                    .flavors
                    .push(Constraint::Keyword(vec![keyword.into()]));
            }
            if let Some(&r) = runtimes.choose(rng) {
                theme.fallbacks.push(Constraint::Runtime(r.into()));
            }
            rows.push(theme);

            let other: Vec<_> = gold.into_iter().filter(|g| *g != core).collect();
            if let Some(&blend) = other.choose(rng) {
                let mut theme = Theme {
                    anchors: vec![genre(blend)],
                    ..Default::default()
                };
                if rng.random_bool(0.5) && !countries.is_empty() {
                    if let Some(&c) = countries.choose(rng) {
                        theme.flavors.push(Constraint::Country(c.into()));
                    }
                } else {
                    let rest: Vec<_> = genres.iter().copied().filter(|g| *g != blend).collect();
                    if let Some(&g) = rest.choose(rng) {
                        theme.flavors.push(genre(g));
                    }
                }
                rows.push(theme);
            }
        }
        if let Some(&kw) = keywords.get(3..).and_then(|k| k.choose(rng)) {
            let mut theme = Theme {
                anchors: vec![Constraint::Keyword(vec![kw.into()])],
                ..Default::default()
            };
            if let Some(&g) = genres.get(3..).and_then(|g| g.choose(rng)) {
                theme.flavors.push(genre(g));
            }
            if let Some(&c) = countries.choose(rng) {
                theme.fallbacks.push(Constraint::Country(c.into()));
            }
            rows.push(theme);
        }
        rows
    }
}

fn genre(key: &str) -> Constraint {
    Constraint::Genre(vec![key.into()])
}

impl<'a> Catalog<'a> {
    /// Search all constraints together, then individual axes in sparse rows.
    /// Country/era constrain individual searches. The last expansion relaxes a keyword anchor.
    pub fn themed(&self, theme: &Theme, limit: usize) -> Vec<&'a Title> {
        if theme.anchors.is_empty() || limit == 0 {
            return vec![];
        }
        let axes: Vec<_> = theme
            .anchors
            .iter()
            .chain(&theme.flavors)
            .chain(&theme.fallbacks)
            .collect();
        let pool: Vec<_> = self
            .titles
            .values()
            .copied()
            .filter(|t| self.eligible(t))
            .collect();
        let mut hits: Vec<_> = pool
            .iter()
            .copied()
            .filter(|t| axes.iter().all(|a| a.matches(t)))
            .map(|t| (t, true))
            .collect();
        if hits.len() < limit.saturating_mul(2) {
            for axis in &axes {
                hits.extend(
                    pool.iter()
                        .copied()
                        .filter(|t| {
                            axis.matches(t)
                                && axes
                                    .iter()
                                    .filter(|a| {
                                        matches!(a, Constraint::Country(_) | Constraint::Years(..))
                                    })
                                    .all(|a| a.matches(t))
                        })
                        .map(|t| (t, false)),
                );
            }
        }
        if hits.len() < limit && matches!(theme.anchors.first(), Some(Constraint::Keyword(_))) {
            hits.extend(pool.into_iter().map(|t| (t, false)));
        }
        let mut ranked: Vec<_> = hits
            .into_iter()
            .map(|(t, combined)| {
                let base = if self.profile.processed_count() == 0 {
                    t.rating().unwrap_or(0.0) / 10.0
                } else {
                    self.options.quality.score(&self.profile, t)
                };
                let score = 0.7 * theme.match_score(t, self.options.quality) + 0.3 * base;
                (t, if combined { 2.0 * score } else { score })
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut seen = std::collections::HashSet::new();
        ranked
            .into_iter()
            .filter_map(|(t, _)| seen.insert(t.id.as_str()).then_some(t))
            .take(limit)
            .collect()
    }
}
