//! Provider-independent recommendation rows for movies and series.
//!
//! `Catalog` consumes an ordered snapshot of accessible titles and user interactions.
//! History priority combines completion (10%), repeat viewing (17%), recency (30%),
//! explicit preference (35%) and a user save (8%). Training uses a separate signed
//! evidence weight, decayed by exp(-age_in_days / 30) with a 0.1 floor.
//! Each feature family is accumulated, capped and normalized independently.
//! Top Picks and rated-seed rows compare the user's genre and release-year frequencies
//! with the accessible library, then combine that preference with community quality.
//! With dated library additions and at least four usable watched titles, they also
//! learn whether this viewer selects recent additions or older titles.
//! For a viewer who personally adds what they intend to watch,
//! [`Catalog::top_picks_for_personal_additions`] gives the newest three eligible
//! additions priority, blends the remaining shelf and ignores community vote counts.
//! Theme and rewatch rows retain their task-specific use of profile similarity.
//!
//! The application supplies ordered seed neighbours, metadata and UTC Unix seconds.
//! Discovery predicates run over this snapshot. Available titles and their metadata
//! therefore affect the results. Library mode can rank a title with a community
//! rating alone and uses the media prior when that rating is missing. For full vote
//! metadata, Top Picks and rated-seed rankings shrink noisy scores toward 20 prior votes.
//! Vote-band filtering applies its own 150-vote quality gate.
//!
//! ```
//! use rustyfin_recommendations::{Catalog, Interaction, MediaKind, Neighbours, Signal, Title};
//!
//! let mut favourite = Title::new("favourite", MediaKind::Movie);
//! favourite.features.genres.push("mystery".into());
//! let mut unseen = Title::new("unseen", MediaKind::Movie);
//! unseen.features.genres.push("mystery".into());
//! unseen.rating = Some(8.2);
//! let titles = [favourite, unseen];
//! let history = [Interaction::new("favourite", MediaKind::Movie, Signal::Loved)];
//! let catalog = Catalog::new(MediaKind::Movie, &titles, &history, 1_735_689_600, Default::default());
//! let picks = catalog.top_picks(&Neighbours::new(), 24);
//! assert_eq!(picks[0].id, "unseen");
//! ```
mod catalog;
mod history;
mod library_recency;
mod profile;
mod ranker;
mod theme;

pub use catalog::{
    Catalog, DiscoveryStyle, ExplainedPick, Neighbours, Options, PickReason, QualityPolicy,
    interleave,
};
pub use history::{Interaction, Signal, sample};
pub use profile::{Axis, Profile};
pub use theme::{Constraint, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Movie,
    Series,
}

/// Use consistent feature keys throughout one account. Preserve billing and genre order.
#[derive(Clone, Default, Debug)]
pub struct Features {
    pub genres: Vec<String>,
    pub keywords: Vec<String>,
    pub cast: Vec<String>,
    /// Credit-list directors and creators, used in both training and scoring.
    pub directors: Vec<String>,
    /// Separately listed series creators (TMDB created_by), used in training.
    pub created_by: Vec<String>,
    /// Producers match previously learned directors/creators at ranking time only.
    pub producers: Vec<String>,
    pub countries: Vec<String>,
    pub year: Option<u16>,
    /// Use episode runtime for series.
    pub minutes: Option<u32>,
    pub episode_count: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Title {
    pub id: String,
    pub kind: MediaKind,
    pub features: Features,
    /// Community rating on a 0..=10 scale.
    pub rating: Option<f64>,
    pub votes: Option<u32>,
    pub popularity: Option<f64>,
    /// UTC Unix seconds when this title became available in the user's library.
    pub library_added_at: Option<i64>,
}

impl Title {
    pub fn new(id: impl Into<String>, kind: MediaKind) -> Self {
        Self {
            id: id.into(),
            kind,
            features: Features::default(),
            rating: None,
            votes: None,
            popularity: None,
            library_added_at: None,
        }
    }

    fn rating(&self) -> Option<f64> {
        self.rating.filter(|v| (0.0..=10.0).contains(v))
    }

    fn popularity(&self) -> Option<f64> {
        self.popularity.filter(|v| v.is_finite() && *v >= 0.0)
    }
}

fn era(year: u16) -> &'static str {
    match year {
        ..1970 => "pre-1970s",
        1970..1980 => "1970s",
        1980..1990 => "1980s",
        1990..2000 => "1990s",
        2000..2010 => "2000s",
        2010..2020 => "2010s",
        _ => "2020s",
    }
}

fn runtime(kind: MediaKind, minutes: u32) -> Option<&'static str> {
    let (short, medium) = match kind {
        MediaKind::Movie => (120, 180),
        MediaKind::Series => (30, 60),
    };
    match minutes {
        0 => None,
        m if m < short => Some("short"),
        m if m < medium => Some("medium"),
        _ => Some("long"),
    }
}
