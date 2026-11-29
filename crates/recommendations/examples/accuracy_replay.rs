//! Replay Top Picks on a local copy of MovieLens 100K. See ACCURACY.md.
use rustyfin_recommendations::{Catalog, Interaction, MediaKind, Neighbours, Signal, Title};
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::io::{BufWriter, Write};
use std::path::Path;

#[derive(Clone, Copy)]
struct Rating {
    time: i64,
    user: usize,
    movie: usize,
    stars: u32,
}

fn read_ratings(dir: &Path) -> Result<Vec<Rating>, Box<dyn Error>> {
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

fn read_titles(dir: &Path) -> Result<Vec<(usize, Title)>, Box<dyn Error>> {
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

fn feedback(rating: &Rating, explicit: bool) -> Interaction {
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

fn discount(index: usize) -> f64 {
    1.0 / ((index + 2) as f64).log2()
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = std::env::args_os()
        .nth(1)
        .ok_or("supply the directory containing u.data and u.item")?;
    let dir = Path::new(&dir);
    let events = read_ratings(dir)?;
    let movies = read_titles(dir)?;
    let mut logs = BTreeMap::<usize, Vec<Rating>>::new();
    for event in &events {
        logs.entry(event.user).or_default().push(*event);
    }
    // A timestamp group stays on one side of a user's chronological boundary.
    let mut queries: Vec<_> = logs
        .iter()
        .map(|(&u, es)| (es[es.len() * 4 / 5].time, u))
        .collect();
    queries.sort_unstable();
    let mut aggregates = BTreeMap::<usize, (u64, u32)>::new();
    let mut cursor = 0;
    let mut out = BufWriter::new(std::io::stdout().lock());
    writeln!(
        out,
        "user,feedback,votes,ndcg24,recall24,truth,hits,later_rated"
    )?;
    for (time, user) in queries {
        while cursor < events.len() && events[cursor].time < time {
            let e = events[cursor];
            let (sum, count) = aggregates.entry(e.movie).or_default();
            *sum += u64::from(e.stars);
            *count += 1;
            cursor += 1;
        }
        let log = &logs[&user];
        let split = log.partition_point(|e| e.time < time);
        if split < 5 {
            continue;
        }
        let truth: HashSet<_> = log[split..]
            .iter()
            .filter(|e| e.stars >= 4 && aggregates.contains_key(&e.movie))
            .map(|e| e.movie.to_string())
            .collect();
        if truth.is_empty() {
            continue;
        }
        let ideal: f64 = (0..truth.len().min(24)).map(discount).sum();
        let judged: HashSet<_> = log[split..].iter().map(|e| e.movie.to_string()).collect();
        for votes in [false, true] {
            let titles: Vec<_> = movies
                .iter()
                .filter_map(|(id, title)| {
                    let &(sum, count) = aggregates.get(id)?;
                    let mut title = title.clone();
                    title.rating = Some(2.0 * sum as f64 / f64::from(count));
                    title.votes = votes.then_some(count);
                    Some(title)
                })
                .collect();
            for explicit in [false, true] {
                let history: Vec<_> = log[..split].iter().map(|r| feedback(r, explicit)).collect();
                let catalog = Catalog::new(
                    MediaKind::Movie,
                    &titles,
                    &history,
                    time,
                    Default::default(),
                );
                let picks = catalog.top_picks(&Neighbours::new(), 24);
                let mut hits = 0;
                let mut dcg = 0.0;
                let mut later_rated = 0;
                for (i, t) in picks.iter().take(24).enumerate() {
                    later_rated += usize::from(judged.contains(&t.id));
                    if truth.contains(&t.id) {
                        hits += 1;
                        dcg += discount(i);
                    }
                }
                let feedback = if explicit { "rated" } else { "favourites" };
                writeln!(
                    out,
                    "{user},{feedback},{votes},{:.9},{:.9},{},{hits},{later_rated}",
                    dcg / ideal,
                    hits as f64 / truth.len() as f64,
                    truth.len()
                )?;
            }
        }
    }
    out.flush()?;
    Ok(())
}
