//! Search result selection and profile-local query history.
use super::{Item, Page, Server, federation::SearchGroup};
use anyhow::Result;
use std::collections::BTreeMap;

pub const SEARCH_BATCH: usize = 24;

/// Accept server/category responses independently so a slow server does not block the first results.
#[derive(Default)]
pub struct ProgressiveSearch {
    pending: usize,
    failures: BTreeMap<String, Vec<&'static str>>,
}

impl ProgressiveSearch {
    pub fn new(server_count: usize) -> Self {
        Self {
            pending: server_count.saturating_mul(SearchGroup::ALL.len()),
            ..Default::default()
        }
    }

    pub fn pending(&self) -> bool {
        self.pending > 0
    }

    pub fn failures(&self) -> &BTreeMap<String, Vec<&'static str>> {
        &self.failures
    }

    pub fn receive(
        &mut self,
        server: &Server,
        kind: SearchGroup,
        result: Result<Page>,
    ) -> Option<Page> {
        self.pending = self.pending.saturating_sub(1);
        match result {
            Ok(page) => (!page.items.is_empty()).then_some(page),
            Err(_) => {
                let host = server
                    .identity()
                    .map_or_else(|| server.host(), |account| &account.server);
                self.failures
                    .entry(host.to_owned())
                    .or_default()
                    .push(kind.label());
                None
            }
        }
    }
}

/// Return the promoted title only when it differs from the one already shown.
pub fn promoted_title<'a>(
    term: &str,
    current: Option<&'a Item>,
    candidate: Option<&'a Item>,
) -> Option<&'a Item> {
    let best = best_title(term, current.into_iter().chain(candidate))?;
    if current.is_some_and(|item| item.id == best.id && item.origin == best.origin) {
        return None;
    }
    Some(best)
}

impl SearchGroup {
    pub fn search_page(&self, server: &Server, term: &str, offset: usize) -> Result<(usize, Page)> {
        let page = self.on_server(server, term, offset, SEARCH_BATCH)?;
        if offset > 0 && page.items.is_empty() && page.total_record_count > 0 {
            let last = page.total_record_count.saturating_sub(SEARCH_BATCH);
            return Ok((last, self.on_server(server, term, last, SEARCH_BATCH)?));
        }
        Ok((offset, page))
    }
}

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
