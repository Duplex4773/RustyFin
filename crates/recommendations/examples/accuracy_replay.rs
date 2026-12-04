//! Replay Top Picks on a local copy of MovieLens 100K. See ACCURACY.md.
use rustyfin_recommendations::{Catalog, MediaKind, Neighbours};
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::io::{BufWriter, Write};
use std::path::Path;

#[path = "support/movielens.rs"]
mod data;
use data::{Rating, feedback, read_ratings, read_titles};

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
