//! Replay discovery at midnight UTC or at the recorded event using anonymous TSV files.
use rustyfin_recommendations::{Catalog, Interaction, MediaKind, Neighbours, Signal, Title};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    fs,
    path::Path,
};
#[path = "personal_replay/mixed.rs"]
mod mixed;
#[path = "support/recent_match.rs"]
mod recent_match;
#[path = "personal_replay/text_similarity.rs"]
mod text_similarity;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const DAY: i64 = 86400;
struct Record {
    t: Title,
    available_at: Option<i64>,
}
struct Event {
    id: String,
    time: i64,
    signal: Signal,
    confirmed_unplayed: bool,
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
fn titles(dir: &Path, snapshot_ratings: bool) -> Result<Vec<Record>> {
    let mut first_playable = HashMap::new();
    match fs::read_to_string(dir.join("availability.tsv")) {
        Ok(rows) => {
            for line in rows.lines() {
                let fields: Vec<_> = line.split('\t').collect();
                let [kind, id, date] = fields.as_slice() else {
                    return Err("expected kind, ID and playable arrival".into());
                };
                first_playable.insert((parse_kind(kind)?, id.to_string()), date.parse::<i64>()?);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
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
        if snapshot_ratings {
            t.rating = rating.parse().ok();
        }
        t.features.genres = keys(genres);
        t.features.keywords = keys(tags);
        t.features.cast = keys(cast);
        t.features.directors = keys(crew);
        t.features.countries = keys(countries);
        let added = added.parse::<i64>().ok().filter(|s| *s > 0);
        t.library_added_at = added;
        let available_at = added.map(|time| {
            first_playable
                .get(&(t.kind, t.id.clone()))
                .copied()
                .unwrap_or(time)
                .max(time)
        });
        result.push(Record { t, available_at });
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
        let action = f.get(3).copied().unwrap_or("watched");
        let signal = match action {
            "watched" => Signal::Watched,
            "favourite" | "unwatched-favourite" => Signal::Loved,
            "saved" => Signal::Added,
            _ => return Err("unknown event".into()),
        };
        result.push(Event {
            id: f[1].to_owned(),
            time: f[2].parse()?,
            signal,
            confirmed_unplayed: action == "unwatched-favourite",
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

fn history(log: &[Event], kind: MediaKind, cutoff: i64) -> Vec<Interaction> {
    let mut items = BTreeMap::new();
    for e in log.iter().take_while(|e| e.time < cutoff) {
        let h = items
            .entry(e.id.as_str())
            .or_insert_with(|| Interaction::new(&e.id, kind, e.signal));
        match e.signal {
            Signal::Watched => {
                if h.signal == Signal::Added {
                    h.signal = Signal::Watched;
                }
                h.played = Some(true);
                h.play_count = 1;
                h.last_watched = Some(e.time);
            }
            Signal::Loved => {
                h.signal = Signal::Loved;
                if e.confirmed_unplayed && h.last_watched.is_none() {
                    h.played = Some(false);
                }
            }
            Signal::Added => h.saved = true,
            _ => unreachable!("unsupported replay event"),
        }
    }
    items.into_values().collect()
}
fn main() -> Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let snapshot_ratings = args.last().is_some_and(|s| s == "--snapshot-ratings");
    if snapshot_ratings {
        args.pop();
    }
    if !(2..=4).contains(&args.len()) {
        return Err(
            "usage: personal_replay <directory> <validation|test> [midnight|at-play] [mixed] [--snapshot-ratings]"
                .into(),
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
    if let Some(mode) = args.get(3) {
        if mode != "mixed" {
            return Err("unknown shelf".into());
        }
        return mixed::run(dir, part, timing, snapshot_ratings);
    }
    let all = titles(dir, snapshot_ratings)?;
    println!(
        "kind,split,query,model,previous_titles,candidates,targets,hits10,ndcg10,hits24,ndcg24,retained_ranker_hits24"
    );
    for kind in [MediaKind::Movie, MediaKind::Series] {
        let log = events(dir, kind)?;
        let mut visited = HashSet::new();
        let mut cutoffs: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
        for e in log.iter().filter(|e| e.signal == Signal::Watched) {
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
            .map(|r| (r.t.id.as_str(), r.available_at))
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
            let h = history(&log, kind, cutoff);
            let excluded: HashSet<_> = h
                .iter()
                .filter(|i| !i.is_unwatched_intent())
                .map(|i| i.id.as_str())
                .collect();
            let titles: Vec<_> = all
                .iter()
                .filter(|r| r.t.kind == kind && r.available_at.is_some_and(|s| s < cutoff))
                .map(|r| r.t.clone())
                .collect();
            let mut newest: Vec<_> = titles
                .iter()
                .filter(|t| !excluded.contains(t.id.as_str()))
                .collect();
            newest.sort_by_key(|t| std::cmp::Reverse(t.library_added_at));
            let previous = titles.len() - newest.len();
            let c = Catalog::new(kind, &titles, &h, cutoff, Default::default());
            let related = Neighbours::new();
            let ranked = c.top_picks(&related, 24);
            let blend = c.top_picks_for_personal_additions(&related, 24);
            let mut recent_ranker = ranked.clone();
            let mut recent_blend = blend.clone();
            recent_match::rerank_recent_match(&mut recent_ranker, &titles, &h, 24);
            recent_match::rerank_recent_match(&mut recent_blend, &titles, &h, 24);
            let original_hits: HashSet<_> = ranked
                .iter()
                .take(24)
                .map(|t| t.id.as_str())
                .filter(|id| truth.contains(id))
                .collect();
            for (name, row) in [
                ("ranker", &ranked),
                ("newest", &newest),
                ("blend", &blend),
                ("ranker_recent_match", &recent_ranker),
                ("blend_recent_match", &recent_blend),
            ] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_replay_drops_undated_ratings_and_waits_for_playability() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "personal-replay-schema-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let input = dir.join("titles.tsv");
        let availability = dir.join("availability.tsv");
        fs::write(
            &input,
            [
                "Series", "one", "100", "2000", "9.5", "40", "genre", "", "", "", "",
            ]
            .join("\t"),
        )
        .unwrap();
        fs::write(&availability, "Series\tone\t150\n").unwrap();
        let strict = titles(&dir, false).unwrap();
        let sensitivity = titles(&dir, true).unwrap();
        fs::remove_file(input).unwrap();
        fs::remove_file(availability).unwrap();
        fs::remove_dir(dir).unwrap();
        assert_eq!(strict[0].t.rating, None);
        assert_eq!(sensitivity[0].t.rating, Some(9.5));
        assert_eq!(strict[0].t.library_added_at, Some(100));
        assert_eq!(strict[0].available_at, Some(150));
    }
}
