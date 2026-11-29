//! Replay discovery at midnight UTC or at the recorded event using anonymous TSV files.
use rustyfin_recommendations::{Catalog, Interaction, MediaKind, Neighbours, Signal, Title};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    fs,
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const DAY: i64 = 86400;
struct Record {
    t: Title,
    added: Option<i64>,
}
struct Event {
    id: String,
    time: i64,
    signal: Signal,
}
fn parse_kind(s: &str) -> Result<MediaKind> {
    match s {
        "Movie" => Ok(MediaKind::Movie),
        "Series" => Ok(MediaKind::Series),
        _ => Err("unknown kind".into()),
    }
}
fn keys(s: &str) -> Vec<String> {
    s.split(',')
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect()
}
fn titles(dir: &Path) -> Result<Vec<Record>> {
    let mut result = vec![];
    for row in fs::read_to_string(dir.join("titles.tsv"))?.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let [
            kind,
            id,
            added,
            year,
            rating,
            runtime,
            genres,
            tags,
            cast,
            crew,
            countries,
        ] = fields.as_slice()
        else {
            return Err("expected eleven title columns".into());
        };
        let mut t = Title::new(*id, parse_kind(kind)?);
        t.features.year = year.parse::<u16>().ok().filter(|v| *v > 0);
        t.features.minutes = runtime.parse::<u32>().ok().filter(|v| *v > 0);
        t.rating = rating.parse().ok();
        t.features.genres = keys(genres);
        t.features.keywords = keys(tags);
        t.features.cast = keys(cast);
        t.features.directors = keys(crew);
        t.features.countries = keys(countries);
        let added = added.parse::<i64>().ok().filter(|s| *s > 0);
        t.library_added_at = added;
        result.push(Record { t, added });
    }
    Ok(result)
}
fn events(dir: &Path, kind: MediaKind) -> Result<Vec<Event>> {
    let mut result = vec![];
    for line in fs::read_to_string(dir.join("events.tsv"))?.lines() {
        let f: Vec<_> = line.split('\t').collect();
        if !(3..=4).contains(&f.len()) {
            return Err("expected three or four event columns".into());
        }
        if parse_kind(f[0])? != kind {
            continue;
        }
        let signal = match f.get(3).copied().unwrap_or("watched") {
            "watched" => Signal::Watched,
            "favourite" => Signal::Loved,
            _ => return Err("unknown event".into()),
        };
        result.push(Event {
            id: f[1].to_owned(),
            time: f[2].parse()?,
            signal,
        });
    }
    result.sort_by_key(|e| e.time);
    Ok(result)
}
fn metrics(row: &[&Title], truth: &HashSet<&str>, k: usize) -> (usize, f64) {
    let gain = |i: usize| 1.0 / ((i + 2) as f64).log2();
    let mut hits = 0;
    let mut dcg = 0.0;
    for (i, t) in row.iter().take(k).enumerate() {
        if truth.contains(t.id.as_str()) {
            hits += 1;
            dcg += gain(i);
        }
    }
    (hits, dcg / (0..k.min(truth.len())).map(gain).sum::<f64>())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !(2..=3).contains(&args.len()) {
        return Err(
            "usage: personal_replay <directory> <validation|test> [midnight|at-play]".into(),
        );
    }
    let part = args[1].to_str().ok_or("invalid split")?;
    if !["validation", "test"].contains(&part) {
        return Err("unknown split".into());
    }
    let timing = args
        .get(2)
        .map(|s| s.to_str().ok_or("invalid timing"))
        .transpose()?
        .unwrap_or("midnight");
    if !["midnight", "at-play"].contains(&timing) {
        return Err("unknown timing".into());
    }
    let dir = Path::new(&args[0]);
    let all = titles(dir)?;
    println!(
        "kind,split,query,model,previous_titles,candidates,targets,hits10,ndcg10,hits24,ndcg24,retained_ranker_hits24"
    );
    for kind in [MediaKind::Movie, MediaKind::Series] {
        let log = events(dir, kind)?;
        let mut visited = HashSet::new();
        let mut cutoffs: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
        for e in &log {
            if visited.insert(e.id.as_str()) {
                let cutoff = if timing == "at-play" {
                    e.time
                } else {
                    e.time.div_euclid(DAY) * DAY
                };
                cutoffs.entry(cutoff).or_default().push(&e.id);
            }
        }
        let added: HashMap<_, _> = all
            .iter()
            .filter(|r| r.t.kind == kind)
            .map(|r| (r.t.id.as_str(), r.added))
            .collect();
        let mut queries = vec![];
        for (cutoff, targets) in cutoffs {
            let present = |id: &str| added.get(id).copied().flatten().is_some_and(|s| s < cutoff);
            let history: HashSet<_> = log
                .iter()
                .take_while(|e| e.time < cutoff)
                .filter(|e| present(&e.id))
                .map(|e| e.id.as_str())
                .collect();
            let truth: HashSet<_> = targets.into_iter().filter(|id| present(id)).collect();
            if history.len() >= 4 && !truth.is_empty() {
                queries.push((cutoff, truth));
            }
        }
        let boundary = queries.len() * 3 / 5;
        for (index, (cutoff, truth)) in queries.into_iter().enumerate() {
            if (index < boundary) != (part == "validation") {
                continue;
            }
            let mut hist: BTreeMap<&str, Interaction> = BTreeMap::new();
            for e in log.iter().take_while(|e| e.time < cutoff) {
                let h = hist
                    .entry(&e.id)
                    .or_insert_with(|| Interaction::new(&e.id, kind, e.signal));
                if e.signal == Signal::Loved {
                    h.signal = Signal::Loved;
                } else {
                    h.played = Some(true);
                    h.play_count = 1;
                    h.last_watched = Some(e.time);
                }
            }
            let titles: Vec<_> = all
                .iter()
                .filter(|r| r.t.kind == kind && r.added.is_some_and(|s| s < cutoff))
                .map(|r| r.t.clone())
                .collect();
            let mut newest: Vec<_> = titles
                .iter()
                .filter(|t| !hist.contains_key(t.id.as_str()))
                .collect();
            newest.sort_by_key(|t| std::cmp::Reverse(added[t.id.as_str()]));
            let previous = titles.len() - newest.len();
            let h: Vec<_> = hist.into_values().collect();
            let c = Catalog::new(kind, &titles, &h, cutoff, Default::default());
            let related = Neighbours::new();
            let ranked = c.top_picks(&related, 24);
            let blend = c.top_picks_for_personal_additions(&related, 24);
            let original_hits: HashSet<_> = ranked
                .iter()
                .take(24)
                .map(|t| t.id.as_str())
                .filter(|id| truth.contains(id))
                .collect();
            for (name, row) in [("ranker", &ranked), ("newest", &newest), ("blend", &blend)] {
                let (a, b) = metrics(row, &truth, 10);
                let (d, e) = metrics(row, &truth, 24);
                let retained = row
                    .iter()
                    .take(24)
                    .filter(|t| original_hits.contains(t.id.as_str()))
                    .count();
                println!(
                    "{kind:?},{part},{index},{name},{previous},{},{},{a},{b:.8},{d},{e:.8},{retained}",
                    newest.len(),
                    truth.len()
                );
            }
        }
    }
    Ok(())
}
