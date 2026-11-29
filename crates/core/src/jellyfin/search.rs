//! Search result selection and profile-local query history.
use super::Item;

/// Select the best title from results already returned by the host's searches.
pub fn best_title<'a>(term: &str, items: impl Iterator<Item = &'a Item>) -> Option<&'a Item> {
    let term = term.trim().to_lowercase();
    items
        .filter(|i| {
            matches!(
                i.kind.as_str(),
                "Movie" | "Series" | "Episode" | "Video" | "MusicVideo"
            )
        })
        .min_by_key(|i| {
            let name = i.name.trim().to_lowercase();
            let rank = if name == term {
                0
            } else if name.starts_with(&term) {
                1
            } else if name.contains(&term) {
                2
            } else {
                3
            };
            (
                rank,
                !matches!(i.kind.as_str(), "Movie" | "Series"),
                i.position() == 0,
                name.len(),
            )
        })
}

/// Insert a query into the ten most recent distinct terms. Returns whether it changed.
pub fn remember_search(terms: &mut Vec<String>, term: &str) -> bool {
    let term = term.trim();
    if term.is_empty() || terms.first().is_some_and(|s| s == term) {
        return false;
    }
    let folded = term.to_lowercase();
    terms.retain(|s| s.to_lowercase() != folded);
    terms.insert(0, term.to_owned());
    terms.truncate(10);
    true
}

#[cfg(test)]
mod tests {
    use super::{Item, best_title, remember_search};

    fn item(id: &str, kind: &str, name: &str) -> Item {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": name, "Type": kind })).unwrap()
    }

    #[test]
    fn best_match_prefers_an_exact_show_over_an_episode_or_partial_title() {
        let hits = [
            item("episode", "Episode", "Fallout"),
            item("movie", "Movie", "The Fallout"),
            item("show", "Series", "Fallout"),
        ];
        assert_eq!(best_title("  FALLOUT ", hits.iter()).unwrap().id, "show");
        let people = [item("person", "Person", "Fallout")];
        assert!(best_title("fallout", people.iter()).is_none());
    }

    #[test]
    fn recent_searches_keep_the_ten_latest_distinct_queries() {
        let mut terms = Vec::new();
        for number in 0..12 {
            remember_search(&mut terms, &format!("Title {number}"));
        }
        assert!(remember_search(&mut terms, "  TITLE 2  "));
        assert_eq!(terms[0], "TITLE 2");
        assert_eq!(terms[1], "Title 11");
        assert_eq!(terms.len(), 10);
        assert!(!remember_search(&mut terms, "TITLE 2"));
        assert!(!remember_search(&mut terms, "   "));
    }
}
