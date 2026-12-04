//! Deterministic counterexamples and isolated scale measurements for recommendation algorithms.
use rand::{Rng, SeedableRng, rngs::StdRng, seq::SliceRandom};
use rustyfin_recommendations::{Catalog, Interaction, MediaKind, Neighbours, Signal, Title};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    error::Error,
    hint::black_box,
    io::{self, Write},
    time::Instant,
};

const KIND: MediaKind = MediaKind::Movie;
const DAY: i64 = 86_400;
const LIMIT: usize = 24;

struct Entry {
    title: Title,
    topic: usize,
    available: i64,
}

fn library(size: usize, sparse: bool, rng: &mut StdRng) -> Vec<Entry> {
    // Mask independently so dense and sparse runs use identical latent choices.
    let mut masks = StdRng::seed_from_u64(7301);
    (0..size)
        .map(|i| {
            let topic = rng.random_range(0..12);
            let available = (i as i64 / 3 + 1) * DAY;
            let mut t = Title::new(format!("item-{i}"), KIND);
            if !sparse || masks.random_bool(0.5) {
                t.library_added_at = Some(available);
            }
            t.features.genres = vec![format!("genre-{}", topic / 3)];
            t.features.keywords = vec![
                format!("topic-{topic}"),
                format!("tag-{}", rng.random_range(0..128)),
            ];
            t.features.directors = vec![format!("director-{}", rng.random_range(0..90))];
            t.features.cast = vec![format!("actor-{}", rng.random_range(0..240))];
            t.features.year = Some(rng.random_range(1960..=2025));
            t.rating = Some(rng.random_range(5.0..9.0));
            if sparse && masks.random_bool(0.7) {
                t.features = Default::default();
                t.rating = None;
            }
            Entry {
                title: t,
                topic,
                available,
            }
        })
        .collect()
}

fn watch(t: &Title, when: i64) -> Interaction {
    let mut interaction = Interaction::new(&t.id, KIND, Signal::Watched);
    interaction.last_watched = Some(when);
    interaction.played = Some(true);
    interaction.play_count = 1;
    interaction
}

fn newest<'a>(titles: &'a [Title], history: &[Interaction], now: i64) -> Vec<&'a Title> {
    let mut seen: HashSet<_> = history.iter().map(|i| i.id.as_str()).collect();
    let mut row: Vec<_> = titles
        .iter()
        .filter(|t| {
            t.library_added_at.is_some_and(|when| when <= now) && seen.insert(t.id.as_str())
        })
        .collect();
    row.sort_by_key(|t| Reverse(t.library_added_at));
    row.truncate(LIMIT * 3);
    row
}

#[derive(Default)]
struct Metrics {
    queries: usize,
    hits10: usize,
    hits24: usize,
    ndcg10: f64,
    ndcg24: f64,
}

// An experimental fixed-shelf challenger. Each distinct watched seed ranks matching
// candidates by shared tags/credits. Only strictly positive similarities contribute.
fn local_seed_order<'a>(
    mut row: Vec<&'a Title>,
    titles: &[Title],
    history: &[Interaction],
) -> Vec<&'a Title> {
    let end = row.len().min(LIMIT);
    if end <= 3 {
        return row;
    }
    let slice = &mut row[3..end];
    let index: HashMap<_, _> = titles.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut seeds: Vec<_> = history
        .iter()
        .filter(|h| matches!(h.signal, Signal::Watched | Signal::Loved | Signal::Liked))
        .filter_map(|h| Some((Reverse(h.last_watched), *index.get(h.id.as_str())?)))
        .collect();
    seeds.sort_by_key(|(date, title)| (*date, &title.id));
    let mut used = HashSet::new();
    seeds.retain(|(_, t)| used.insert(t.id.as_str()));
    seeds.truncate(8);
    let mut support = vec![0.0; slice.len()];
    for (_, seed) in &seeds {
        let overlap = |a: &[String], b: &[String]| a.iter().filter(|v| b.contains(v)).count();
        let mut matches: Vec<_> = slice
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let common = overlap(&seed.features.keywords, &t.features.keywords)
                    + overlap(&seed.features.directors, &t.features.directors)
                    + overlap(&seed.features.cast, &t.features.cast);
                (common > 0).then_some((Reverse(common), i))
            })
            .collect();
        matches.sort_unstable();
        for (pos, (_, i)) in matches.iter().enumerate() {
            support[*i] += 1.0 / (10 + pos) as f64;
        }
    }
    let mut fused: Vec<_> = slice
        .iter()
        .enumerate()
        .map(|(i, &t)| {
            let prior = 1.0 / (10 + i) as f64;
            (prior + support[i] / seeds.len().max(1) as f64, t)
        })
        .collect();
    fused.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (slot, (_, t)) in slice.iter_mut().zip(fused) {
        *slot = t;
    }
    row
}

impl Metrics {
    fn observe(&mut self, row: &[&Title], target: &Title, visited: &HashSet<String>) {
        let mut seen = HashSet::new();
        assert!(
            row.iter()
                .all(|t| seen.insert(&t.id) && !visited.contains(&t.id))
        );
        self.queries += 1;
        if let Some(index) = row.iter().take(24).position(|t| t.id == target.id) {
            let credit = 1.0 / ((index + 2) as f64).log2();
            self.hits24 += 1;
            self.ndcg24 += credit;
            if index < 10 {
                self.hits10 += 1;
                self.ndcg10 += credit;
            }
        }
    }
}

fn scenario(name: &str) {
    let mut totals: [Metrics; 4] = Default::default();
    for seed in [61, 467, 991, 3421] {
        let mut rng = StdRng::seed_from_u64(seed);
        let sparse = name == "missing" || name == "cold-sparse";
        let mixed = name != "new-additions" && name != "cold-sparse";
        let entries = library(336, sparse, &mut rng);
        // The server's catalogue order is independent of when a title arrived.
        let mut indices: Vec<_> = (0..entries.len()).collect();
        indices.shuffle(&mut rng);
        let mut history = vec![];
        let mut visited = HashSet::new();
        for step in 0..64 {
            let now = (40 + step) * DAY + 3_600;
            let topic = if step / 5 % 2 == 0 { 2 } else { 10 };
            let seek_topic = mixed && rng.random_bool(0.8);
            // Generate the next choice independently of any ranker's output.
            let mut available: Vec<_> = entries
                .iter()
                .filter(|entry| entry.available < now && !visited.contains(&entry.title.id))
                .collect();
            if seek_topic && available.iter().any(|e| e.topic == topic) {
                available.retain(|e| e.topic == topic);
            }
            available.sort_by_key(|e| Reverse(e.available));
            let head = available.len().min(if seek_topic { 8 } else { 12 });
            let target = available[rng.random_range(0..head)];
            let evaluate = if name == "cold-sparse" {
                step < 4
            } else {
                step >= 16
            };
            if evaluate {
                let mut titles: Vec<_> = indices
                    .iter()
                    .map(|&i| &entries[i])
                    .filter(|e| e.available < now)
                    .map(|e| e.title.clone())
                    .collect();
                if name == "duplicate-ids" {
                    // Alternate representations already mapped to an identical canonical ID.
                    let copies: Vec<_> = titles.iter().step_by(2).cloned().collect();
                    titles.extend(copies);
                }
                let related = Neighbours::new();
                let catalog = Catalog::new(KIND, &titles, &history, now, Default::default());
                let blend = catalog.top_picks_for_personal_additions(&related, LIMIT);
                let local = local_seed_order(blend.clone(), &titles, &history);
                assert_eq!(
                    blend
                        .iter()
                        .take(LIMIT)
                        .map(|t| &t.id)
                        .collect::<HashSet<_>>(),
                    local.iter().take(LIMIT).map(|t| &t.id).collect()
                );
                let rows = [
                    newest(&titles, &history, now),
                    catalog.top_picks(&related, LIMIT),
                    blend,
                    local,
                ];
                for (metrics, row) in totals.iter_mut().zip(rows) {
                    metrics.observe(&row, &target.title, &visited);
                }
            }
            assert!(visited.insert(target.title.id.clone()));
            history.push(watch(&target.title, now));
        }
    }
    for (method, m) in ["newest", "personalised", "blend", "local-seeds"]
        .into_iter()
        .zip(totals)
    {
        println!(
            "{name},{method},{},{},{},{:.4},{:.4}",
            m.queries,
            m.hits10,
            m.hits24,
            m.ndcg10 / m.queries as f64,
            m.ndcg24 / m.queries as f64
        );
    }
}

fn elapsed_distribution(samples: &mut [f64]) -> (f64, f64) {
    samples.sort_by(f64::total_cmp);
    (
        samples[samples.len().div_ceil(2) - 1],
        samples[(samples.len() * 95).div_ceil(100) - 1],
    )
}

fn inspect_point() -> io::Result<()> {
    io::stdout().flush()?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "measurement controller disconnected",
        ));
    }
    Ok(())
}

fn scale(method: &str, size: usize, rounds: usize, sync: bool) -> Result<(), Box<dyn Error>> {
    if size < 10
        || rounds == 0
        || ![
            "newest",
            "personalised",
            "blend",
            "cold-blend",
            "explained-blend",
            "local-seeds",
        ]
        .contains(&method)
    {
        return Err("unknown method, fewer than 10 titles, or zero repetitions".into());
    }
    let mut rng = StdRng::seed_from_u64(8765);
    let mut entries = library(size, false, &mut rng);
    entries.shuffle(&mut rng);
    let now = (size as i64 + 1) * DAY;
    let history: Vec<_> = if method == "cold-blend" {
        vec![]
    } else {
        entries
            .iter()
            .take(128.min(size / 5))
            .map(|e| watch(&e.title, e.available + 3600))
            .collect()
    };
    let titles: Vec<_> = entries.into_iter().map(|e| e.title).collect();
    let related = Neighbours::new();
    let mut build_times = vec![];
    let mut row_times = vec![];
    let mut refresh_times = vec![];
    let mut fingerprint = 0;
    for round in 0..=rounds {
        if round == 1 && sync {
            println!("ready");
            inspect_point()?;
        }
        let start = Instant::now();
        // Newest-first is independent of a taste profile. Its measured operation includes
        // history filtering, sorting and truncation. The warm-up is outside all timing samples.
        let snapshot = (method != "newest")
            .then(|| Catalog::new(KIND, &titles, &history, now, Default::default()));
        let built = Instant::now();
        let picks = match (&snapshot, method) {
            (None, _) => newest(&titles, &history, now),
            (Some(c), "personalised") => c.top_picks(&related, LIMIT),
            (Some(c), "explained-blend") => {
                let explained = c.explained_top_picks(&related, LIMIT, true);
                black_box(&explained);
                explained.into_iter().map(|pick| pick.title).collect()
            }
            (Some(c), "local-seeds") => local_seed_order(
                c.top_picks_for_personal_additions(&related, LIMIT),
                &titles,
                &history,
            ),
            (Some(c), _) => c.top_picks_for_personal_additions(&related, LIMIT),
        };
        let done = Instant::now();
        let checksum = picks.iter().fold(0xcbf29ce484222325_u64, |hash, title| {
            title
                .id
                .bytes()
                .chain([0])
                .fold(hash, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
        });
        if round == 0 {
            fingerprint = checksum;
        } else {
            assert_eq!(checksum, fingerprint, "unstable ranking");
            build_times.push((built - start).as_secs_f64() * 1e3);
            row_times.push((done - built).as_secs_f64() * 1e3);
            refresh_times.push((done - start).as_secs_f64() * 1e3);
        }
        black_box(picks);
    }
    let (build50, _) = elapsed_distribution(&mut build_times);
    let (row50, row95) = elapsed_distribution(&mut row_times);
    let (refresh50, refresh95) = elapsed_distribution(&mut refresh_times);
    println!(
        "{method},{size},{rounds},{build50:.4},{row50:.4},{row95:.4},{refresh50:.4},{refresh95:.4},{fingerprint:016x}"
    );
    if sync {
        inspect_point()?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["scenarios"] {
        println!("scenario,method,queries,hits10,hits24,ndcg10,ndcg24");
        for name in [
            "new-additions",
            "mixed-intent",
            "missing",
            "cold-sparse",
            "duplicate-ids",
        ] {
            scenario(name);
        }
        return Ok(());
    }
    if (args.len() == 4 || args.len() == 5 && args[4] == "--sample-process") && args[0] == "scale" {
        return scale(
            &args[1],
            args[2].parse()?,
            args[3].parse()?,
            args.len() == 5,
        );
    }
    Err("usage: synthetic_scale scenarios | scale <newest|personalised|blend|cold-blend|explained-blend|local-seeds> <size> <rounds> [--sample-process]".into())
}
