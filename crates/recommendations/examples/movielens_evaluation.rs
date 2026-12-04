//! Walk-forward evaluation on a full public movie catalogue. See MOVIELENS.md.
#[path = "support/movielens.rs"]
mod data;
#[path = "support/metadata_model.rs"]
mod model;
#[path = "support/recent_match.rs"]
mod recent_match;
use data::{Rating, feedback, read_ratings, read_titles};
use model::MetadataModel;
use rustyfin_recommendations::{Axis, Catalog, MediaKind, Neighbours, Title};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ROW: usize = 24;
const KIND: MediaKind = MediaKind::Movie;

fn encoded(value: usize) -> u64 {
    // A deterministic pseudorandom catalogue permutation for the random baseline.
    let mut x = value.wrapping_add(0x9e3779b9) as u64;
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

type MovieDataset = (Vec<Rating>, Vec<(usize, Title)>);

fn read_dataset(dir: &Path) -> Result<MovieDataset> {
    if dir.join("u.data").is_file() {
        return Ok((read_ratings(dir)?, read_titles(dir)?));
    }
    let mut events = vec![];
    for line in std::fs::read_to_string(dir.join("ratings.dat"))?.lines() {
        let f: Vec<_> = line.split("::").collect();
        if f.len() != 4 {
            return Err("expected four ratings.dat columns".into());
        }
        events.push(Rating {
            user: f[0].parse()?,
            movie: f[1].parse()?,
            stars: f[2].parse()?,
            time: f[3].parse()?,
        });
    }
    events.sort_unstable_by_key(|r| (r.time, r.user, r.movie));
    let mut titles = vec![];
    for line in String::from_utf8_lossy(&std::fs::read(dir.join("movies.dat"))?).lines() {
        let f: Vec<_> = line.split("::").collect();
        if f.len() != 3 {
            return Err("expected three movies.dat columns".into());
        }
        let mut t = Title::new(f[0], KIND);
        t.features.year = f[1]
            .strip_suffix(')')
            .and_then(|x| x.rsplit_once('('))
            .and_then(|(_, y)| y.parse().ok());
        t.features.genres = f[2]
            .split('|')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        titles.push((f[0].parse()?, t));
    }
    Ok((events, titles))
}

fn id(t: &Title) -> usize {
    t.id.parse().expect("public MovieLens numeric ID")
}
fn ids(row: &[&Title]) -> Vec<usize> {
    row.iter().map(|t| id(t)).collect()
}
fn joined(row: &[usize]) -> String {
    row.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join("|")
}
fn grade(t: &Title) -> f64 {
    let r = t.rating.unwrap_or(7.2);
    t.votes.map_or(r, |n| {
        (r * f64::from(n) + 20.0 * 7.2) / (f64::from(n) + 20.0)
    }) / 10.0
}
fn rank(items: &[&Title], score: impl Fn(&Title) -> f64) -> Vec<usize> {
    let mut row: Vec<_> = items.iter().map(|t| (id(t), score(t))).collect();
    row.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    row.into_iter().map(|(i, _)| i).collect()
}

fn rerank_head(base: &[&Title], weight: usize, score: impl Fn(&Title) -> f64) -> Vec<usize> {
    let head = &base[..base.len().min(ROW)];
    let mut alternate: Vec<_> = (0..head.len()).collect();
    alternate.sort_by(|&a, &b| score(head[b]).total_cmp(&score(head[a])));
    let mut mixed: Vec<_> = alternate
        .into_iter()
        .enumerate()
        .map(|(new, old)| (2 * old + weight * new, old, id(head[old])))
        .collect();
    mixed.sort_unstable();
    mixed.into_iter().map(|(_, _, i)| i).collect()
}

fn catalog_pool(c: &Catalog<'_>, eligible: &[&Title]) -> HashSet<usize> {
    // The replay supplies only genre and year; all other metadata/provider predicates are empty.
    let genres = c.profile.top(Axis::Genre, 5);
    let era = c.profile.top(Axis::Era, 1).first().copied().map(|s| {
        if s == "pre-1970s" {
            (0, 1969)
        } else {
            let y = s.trim_end_matches('s').parse::<u16>().expect("crate era");
            (y, y + 9)
        }
    });
    eligible
        .iter()
        .filter(|t| {
            t.features
                .genres
                .iter()
                .any(|g| genres.contains(&g.as_str()))
                || t.features
                    .year
                    .zip(era)
                    .is_some_and(|(y, (lo, hi))| lo <= y && y <= hi)
        })
        .map(|t| id(t))
        .collect()
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: movielens_evaluation <data-directory> <validation|test>".into());
    }
    let stage = args[1].to_str().ok_or("invalid split")?;
    let (events, movies) = read_dataset(Path::new(&args[0]))?;
    let boundary = |part: usize| events[events.len() * part / 5].time;
    let (lo, hi) = match stage {
        "validation" => (boundary(3), boundary(4)),
        "test" => (boundary(4), events.last().ok_or("empty data")?.time + 1),
        _ => return Err("invalid split".into()),
    };
    let mut stats = HashMap::<usize, (u64, u32, i64)>::new();
    let mut training = BTreeMap::<usize, Vec<Rating>>::new();
    let mut outcomes = BTreeMap::<usize, Vec<usize>>::new();
    for &e in &events {
        if e.time < lo {
            let (total, n, _) = stats.entry(e.movie).or_insert((0, 0, e.time));
            *total += u64::from(e.stars);
            *n += 1;
            training.entry(e.user).or_default().push(e);
        } else if e.time < hi && e.stars >= 4 {
            outcomes.entry(e.user).or_default().push(e.movie);
        }
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    writeln!(
        out,
        "split,cutoff,user,votes,method,history,catalogue,eligible,retrieved,retrieved_hits,rank_us,truth,picks"
    )?;
    for (u, train) in training {
        if train.len() < 5 {
            continue;
        }
        let prev: HashMap<_, _> = train.iter().map(|e| (e.movie, e.stars)).collect();
        let mut truth = outcomes.remove(&u).unwrap_or_default();
        truth.retain(|i| stats.contains_key(i) && !prev.contains_key(i));
        truth.sort_unstable();
        truth.dedup();
        if truth.is_empty() {
            continue;
        }
        let history: Vec<_> = train.iter().map(|r| feedback(r, false)).collect();
        for votes in [false, true] {
            let titles: Vec<_> = movies
                .iter()
                .filter_map(|(i, t)| {
                    let &(mut sum, mut count, _) = stats.get(i)?;
                    // Remove this viewer's own rating from community metadata for their past titles.
                    if let Some(&personal) = prev.get(i) {
                        sum -= u64::from(personal);
                        count -= 1;
                    }
                    let mut t = t.clone();
                    t.rating = (count > 0).then(|| 2.0 * sum as f64 / f64::from(count));
                    t.votes = votes.then_some(count);
                    Some(t)
                })
                .collect();
            let eligible: Vec<_> = titles
                .iter()
                .filter(|t| !prev.contains_key(&id(t)))
                .collect();
            let all: HashSet<_> = eligible.iter().map(|t| id(t)).collect();
            let begin = Instant::now();
            let c = Catalog::new(KIND, &titles, &history, lo, Default::default());
            let setup = begin.elapsed();
            let incumbent_pool = catalog_pool(&c, &eligible);
            let mut report = |name: &str,
                              picks: Vec<usize>,
                              pool: &HashSet<usize>,
                              elapsed: std::time::Duration|
             -> Result<()> {
                let head = &picks[..picks.len().min(ROW)];
                debug_assert_eq!(head.iter().collect::<HashSet<_>>().len(), head.len());
                debug_assert!(head.iter().all(|id| all.contains(id)));
                writeln!(
                    out,
                    "{stage},{lo},{u},{votes},{name},{},{},{},{},{},{},{},{}",
                    train.len(),
                    titles.len(),
                    eligible.len(),
                    pool.len(),
                    truth.iter().filter(|i| pool.contains(i)).count(),
                    elapsed.as_micros(),
                    joined(&truth),
                    joined(head)
                )?;
                Ok(())
            };
            let timer = Instant::now();
            let baseline = c.top_picks(&Neighbours::new(), ROW);
            let baseline_time = setup + timer.elapsed();
            report("incumbent", ids(&baseline), &incumbent_pool, baseline_time)?;
            let timer = Instant::now();
            report(
                "blend-no-dates",
                ids(&c.top_picks_for_personal_additions(&Neighbours::new(), ROW)),
                &incumbent_pool,
                setup + timer.elapsed(),
            )?;
            let timer = Instant::now();
            let mut neighbours = Neighbours::new();
            if let Some(seed) = c.top_seeds().first() {
                neighbours.insert(
                    seed.id.clone(),
                    eligible.iter().map(|t| t.id.clone()).collect(),
                );
            }
            report(
                "full-incumbent",
                ids(&c.top_picks(&neighbours, ROW)),
                &all,
                setup + timer.elapsed(),
            )?;
            let timer = Instant::now();
            let mut shuffled: Vec<_> = eligible.iter().map(|t| id(t)).collect();
            shuffled.sort_by_key(|i| (encoded((u << 16) ^ *i), *i));
            report("random", shuffled, &all, timer.elapsed())?;
            let timer = Instant::now();
            report("community", rank(&eligible, grade), &all, timer.elapsed())?;
            let timer = Instant::now();
            report(
                "newly-observed-proxy",
                rank(&eligible, |t| stats[&id(t)].2 as f64),
                &all,
                timer.elapsed(),
            )?;
            if votes {
                let timer = Instant::now();
                report(
                    "popularity",
                    rank(&eligible, |t| f64::from(t.votes.unwrap_or(0))),
                    &all,
                    timer.elapsed(),
                )?;
            }
            let timer = Instant::now();
            let proxy: Vec<_> = titles
                .iter()
                .map(|t| {
                    let mut v = t.clone();
                    v.library_added_at = Some(stats[&id(t)].2);
                    v
                })
                .collect();
            let p = Catalog::new(KIND, &proxy, &history, lo, Default::default());
            let row = ids(&p.top_picks_for_personal_additions(&Neighbours::new(), ROW));
            let mut proxy_pool = incumbent_pool.clone();
            // Include the actual admitted prefix, since the blend may break date ties by taste.
            proxy_pool.extend(row.iter().take(3));
            report("blend-proxy", row, &proxy_pool, timer.elapsed())?;
            let timer = Instant::now();
            let model = MetadataModel::new(&titles, &history);
            let signals: HashMap<_, _> = eligible.iter().map(|t| (id(t), model.score(t))).collect();
            let model_time = timer.elapsed();
            let timer = Instant::now();
            let mut reranked = baseline.clone();
            let _promotions =
                recent_match::rerank_recent_match(&mut reranked, &titles, &history, ROW);
            report(
                "head-recent",
                ids(&reranked),
                &incumbent_pool,
                baseline_time + timer.elapsed(),
            )?;
            for (name, weight) in [
                ("head-nearest", 1),
                ("head-calibration", 1),
                ("head-nearest-equal", 2),
            ] {
                let timer = Instant::now();
                let row = rerank_head(&baseline, weight, |t| {
                    let s = &signals[&id(t)];
                    match name {
                        "head-calibration" => s.calibration,
                        _ => s.nearest,
                    }
                });
                report(
                    name,
                    row,
                    &incumbent_pool,
                    baseline_time + model_time + timer.elapsed(),
                )?;
            }
            for name in [
                "cosine",
                "nearest-quality",
                "recent-quality",
                "calibrated-quality",
                "hybrid",
            ] {
                let timer = Instant::now();
                let row = rank(&eligible, |t| {
                    let s = &signals[&id(t)];
                    match name {
                        "cosine" => s.nearest,
                        "nearest-quality" => grade(t) + 0.18 * s.nearest,
                        "recent-quality" => grade(t) + 0.18 * s.recent,
                        "calibrated-quality" => grade(t) + 0.15 * s.calibration,
                        _ => grade(t) + 0.18 * s.nearest + 0.15 * s.calibration,
                    }
                });
                report(name, row, &all, model_time + timer.elapsed())?;
            }
        }
    }
    out.flush()?;
    Ok(())
}
