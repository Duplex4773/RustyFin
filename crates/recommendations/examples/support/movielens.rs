use rustyfin_recommendations::{Interaction, MediaKind, Signal, Title};
use std::{error::Error, path::Path};

#[derive(Clone, Copy)]
pub(super) struct Rating {
    pub time: i64,
    pub user: usize,
    pub movie: usize,
    pub stars: u32,
}

pub(super) fn read_ratings(dir: &Path) -> Result<Vec<Rating>, Box<dyn Error>> {
    let text = std::fs::read_to_string(dir.join("u.data"))?;
    let mut events = Vec::new();
    for line in text.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [user, movie, stars, time] = fields.as_slice() else {
            return Err("invalid u.data row".into());
        };
        events.push(Rating {
            user: user.parse()?,
            movie: movie.parse()?,
            stars: stars.parse()?,
            time: time.parse()?,
        });
    }
    events.sort_unstable_by_key(|e| (e.time, e.user, e.movie));
    Ok(events)
}

pub(super) fn read_titles(dir: &Path) -> Result<Vec<(usize, Title)>, Box<dyn Error>> {
    let bytes = std::fs::read(dir.join("u.item"))?;
    let mut titles = Vec::new();
    for line in String::from_utf8_lossy(&bytes).lines() {
        let f: Vec<_> = line.split('|').collect();
        if f.len() != 24 {
            return Err("invalid u.item row".into());
        }
        let mut title = Title::new(f[0], MediaKind::Movie);
        title.features.year = f[2].rsplit('-').next().and_then(|s| s.parse().ok());
        // Column 5 is the "unknown genre" flag, columns 6..24 are actual genres.
        title.features.genres = f[6..]
            .iter()
            .enumerate()
            .filter(|(_, v)| **v == "1")
            .map(|(i, _)| (i + 1).to_string())
            .collect();
        titles.push((f[0].parse()?, title));
    }
    Ok(titles)
}

pub(super) fn feedback(rating: &Rating, explicit: bool) -> Interaction {
    let signal = if explicit {
        Signal::from_history(Some(f64::from(rating.stars) * 2.0), 1)
    } else if rating.stars == 5 {
        Signal::Loved
    } else {
        Signal::Watched
    };
    Interaction {
        last_watched: Some(rating.time),
        played: Some(true),
        play_count: 1,
        ..Interaction::new(rating.movie.to_string(), MediaKind::Movie, signal)
    }
}
