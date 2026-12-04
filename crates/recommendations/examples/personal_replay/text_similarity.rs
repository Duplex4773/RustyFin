use super::*;

pub(super) type Documents = HashMap<String, Vec<String>>;

pub(super) fn read_terms(dir: &Path) -> Result<Option<Documents>> {
    let rows = match fs::read_to_string(dir.join("terms.tsv")) {
        Ok(rows) => rows,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut terms = HashMap::new();
    for row in rows.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let [kind, id, words] = fields.as_slice() else {
            return Err("expected kind, ID, and comma-separated terms".into());
        };
        let kind = parse_kind(kind)?;
        terms.insert(format!("{kind:?}/{id}"), keys(words));
    }
    Ok(Some(terms))
}

/// Rank candidates by cosine to the most recent watch. Fit IDF on titles
/// that already existed at this cutoff. Repeated plot terms use sublinear TF.
pub(super) fn rerank<'a>(
    head: &[&'a Title],
    available: &[Title],
    seed: Option<&str>,
    terms: &Documents,
) -> Vec<&'a Title> {
    let Some(seed) = seed
        .and_then(|id| terms.get(id))
        .filter(|doc| !doc.is_empty())
    else {
        return head.to_vec();
    };
    let mut df = HashMap::new();
    for t in available {
        if let Some(words) = terms.get(&t.id) {
            let unique: HashSet<_> = words.iter().map(String::as_str).collect();
            for term in unique {
                *df.entry(term).or_insert(0_usize) += 1;
            }
        }
    }
    let vector = |words: &[String]| {
        let mut counts = BTreeMap::new();
        for term in words {
            *counts.entry(term.clone()).or_insert(0_usize) += 1;
        }
        let mut norm = 0.0;
        let weights = counts
            .into_iter()
            .map(|(term, n)| {
                let weight = (1.0 + (n as f64).ln())
                    * (1.0
                        + ((available.len() + 1) as f64
                            / (1 + df.get(term.as_str()).copied().unwrap_or(0)) as f64)
                            .ln());
                norm += weight * weight;
                (term, weight)
            })
            .collect::<BTreeMap<_, _>>();
        (weights, norm.sqrt())
    };
    let (seed, seed_norm) = vector(seed);
    let mut scored: Vec<_> = head
        .iter()
        .enumerate()
        .map(|(pos, t)| {
            let (weights, norm) = vector(terms.get(&t.id).map_or(&[][..], Vec::as_slice));
            let score = if norm == 0.0 {
                0.0
            } else {
                weights
                    .iter()
                    .filter_map(|(term, w)| seed.get(term).map(|s| s * w))
                    .sum::<f64>()
                    / (seed_norm * norm)
            };
            (pos, score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut order: Vec<_> = scored
        .into_iter()
        .enumerate()
        .map(|(rank, (pos, _))| (2 * pos + rank, pos))
        .collect();
    order.sort_unstable();
    order.into_iter().map(|(_, i)| head[i]).collect()
}
