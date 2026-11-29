use super::*;
use std::collections::HashSet;

impl Account {
    pub fn key(&self) -> String {
        crate::preferences::item_key(&format!("{}\0{}", self.server, self.user))
    }
}

impl Server {
    /// Restore a saved account with the current host policy and its original device ID.
    pub fn restore_account(&self, account: Account) -> Result<Self> {
        let config = ClientConfig {
            installation_id: account.device.clone(),
            ..self.config.clone()
        };
        Server::restore(account, config)
    }

    pub fn source_server(
        &self,
        connected: &[Server],
        accounts: &[Account],
        origin: Option<&str>,
    ) -> Option<Self> {
        let Some(key) = origin else {
            return Some(self.clone());
        };
        std::iter::once(self)
            .chain(connected)
            .find(|s| s.identity().is_some_and(|a| a.key() == key))
            .cloned()
            .or_else(|| {
                self.restore_account(accounts.iter().find(|a| a.key() == key)?.clone())
                    .ok()
            })
    }

    pub fn identify_items(&self, items: &mut [Item]) {
        let origin = self.identity().map(AccountProfile::key);
        for item in items {
            item.origin.clone_from(&origin);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HomeFeed {
    Resume,
    NextUp,
    RecentTv,
    RecentMovies,
    Discovery(ShelfKind),
    Featured,
    Ranked(rustyfin_recommendations::MediaKind),
}

pub enum HomePayload {
    Items(Vec<Item>),
    Rows(Vec<Shelf>),
}

impl HomeFeed {
    pub const ALL: [Self; 13] = [
        Self::Resume,
        Self::NextUp,
        Self::RecentTv,
        Self::RecentMovies,
        Self::Discovery(ShelfKind::BecauseYouWatched),
        Self::Discovery(ShelfKind::HdrShowcase),
        Self::Discovery(ShelfKind::ContinueCollection),
        Self::Discovery(ShelfKind::Under90),
        Self::Discovery(ShelfKind::TopUnwatched),
        Self::Discovery(ShelfKind::LiveNow),
        Self::Featured,
        Self::Ranked(rustyfin_recommendations::MediaKind::Movie),
        Self::Ranked(rustyfin_recommendations::MediaKind::Series),
    ];

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|&feed| feed == self)
            .expect("registered home feed")
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Resume => "In progress",
            Self::NextUp => "Next Up",
            Self::RecentTv => ShelfKind::RecentTv.title(),
            Self::RecentMovies => ShelfKind::RecentMovies.title(),
            Self::Discovery(kind) => kind.title(),
            Self::Featured => "Featured on Discover",
            Self::Ranked(rustyfin_recommendations::MediaKind::Movie) => "Movie recommendations",
            Self::Ranked(rustyfin_recommendations::MediaKind::Series) => "TV recommendations",
        }
    }
}

pub fn home_shelves<'a>(
    sources: impl Iterator<Item = [&'a [Item]; HomeFeed::ALL.len()]>,
    federated: bool,
    include_watching: impl Fn(&Item) -> bool,
) -> Vec<Shelf> {
    let mut watching = Vec::new();
    let mut shows = Vec::new();
    let mut films = Vec::new();
    let sources: Vec<_> = sources.collect();
    for &[resume, next, tv, movies, ..] in &sources {
        // Remove hidden episodes before choosing one card per series, so a
        // different eligible episode can still appear.
        watching.extend(catalog::continue_watching(
            resume
                .iter()
                .filter(|i| include_watching(i))
                .cloned()
                .collect(),
            next.iter()
                .filter(|i| include_watching(i))
                .cloned()
                .collect(),
        ));
        shows.extend_from_slice(tv);
        films.extend_from_slice(movies);
    }
    let mut shelves = vec![
        Shelf {
            custom_heading: None,
            kind: ShelfKind::Continue,
            items: copies(watching),
        },
        Shelf {
            custom_heading: None,
            kind: ShelfKind::RecentTv,
            items: shows,
        },
        Shelf {
            custom_heading: None,
            kind: ShelfKind::RecentMovies,
            items: films,
        },
    ];
    for row in &mut shelves {
        if federated && row.kind != ShelfKind::Continue {
            row.items.sort_by_cached_key(|item| {
                let added = match row.kind {
                    ShelfKind::RecentTv => item
                        .date_last_media_added
                        .as_ref()
                        .or(item.date_created.as_ref()),
                    _ => item.date_created.as_ref(),
                };
                std::cmp::Reverse(added.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()))
            });
            if row.kind == ShelfKind::RecentTv {
                row.items = copies(std::mem::take(&mut row.items));
            }
        }
        row.items.truncate(24);
    }
    // A full feed from one account must leave room for the other accounts' results.
    for feed in HomeFeed::ALL {
        let HomeFeed::Discovery(kind) = feed else {
            continue;
        };
        let rows: Vec<_> = sources.iter().map(|feeds| feeds[feed.index()]).collect();
        let mut items = Vec::new();
        for index in 0..rows.iter().map(|r| r.len()).max().unwrap_or(0) {
            items.extend(rows.iter().filter_map(|r| r.get(index)).cloned());
        }
        if kind == ShelfKind::TopUnwatched {
            items.sort_by(|a, b| {
                b.community_rating
                    .partial_cmp(&a.community_rating)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        if federated && kind != ShelfKind::LiveNow {
            items = copies(items);
        }
        items.truncate(24);
        shelves.push(Shelf {
            kind,
            items,
            custom_heading: None,
        });
    }
    shelves.retain(|row| !row.items.is_empty());
    shelves
}

// Contextual slots choose one seed/recipe per refresh. Never put recommendations
// for one seed under the heading chosen by a different account or media kind.
pub fn ranked_shelves<'a>(sources: impl Iterator<Item = [&'a [Shelf]; 2]>) -> Vec<Shelf> {
    use super::recommendations::LIMIT;
    let sources: Vec<_> = sources.collect();
    let mut shelves = Vec::new();
    for kind in ShelfKind::ALL.into_iter().filter(|k| k.ranked()) {
        let rows = sources
            .iter()
            .map(|pair| pair.map(|rows| rows.iter().find(|r| r.kind == kind)));
        let mut heading = None;
        let mut feeds: [Vec<std::slice::Iter<'_, Item>>; 2] = Default::default();
        let has_ranked = rows
            .clone()
            .flatten()
            .flatten()
            .any(|r| r.custom_heading.is_none());
        for pair in rows {
            for (media, row) in pair.into_iter().enumerate() {
                let Some(row) = row else { continue };
                if kind.contextual() && heading.is_some() {
                    continue;
                }
                // A cold-start fallback has its own heading. Give actual Top Picks
                // priority if another connected catalogue produced them.
                if has_ranked && row.custom_heading.is_some() {
                    continue;
                }
                heading = row.custom_heading.clone();
                feeds[media].push(row.items.iter());
            }
        }
        let [movies, shows] = feeds.map(|mut accounts| {
            let mut items = Vec::new();
            loop {
                let start = items.len();
                items.extend(accounts.iter_mut().filter_map(Iterator::next).cloned());
                if items.len() == start {
                    break;
                }
            }
            copies(items)
        });
        let mut items = rustyfin_recommendations::interleave(movies, shows);
        items.truncate(LIMIT);
        if !items.is_empty() {
            shelves.push(Shelf {
                kind,
                custom_heading: heading,
                items,
            });
        }
    }
    shelves
}

// Jellyfin installations can have different subsets of provider IDs for the same title.
pub(super) fn copies(items: Vec<Item>) -> Vec<Item> {
    // Provider aliases can bridge two previously separate groups. Keep the earliest
    // ranked representative and its position, even when the bridge arrives in the reserve.
    fn root(parents: &mut [usize], mut i: usize) -> usize {
        while parents[i] != i {
            parents[i] = parents[parents[i]];
            i = parents[i];
        }
        i
    }
    let mut parents: Vec<_> = (0..items.len()).collect();
    let mut owners = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        for copy in std::iter::once(item).chain(&item.copies) {
            let local = format!(
                "local:{}:{}:{}",
                copy.kind,
                copy.origin.as_deref().unwrap_or(""),
                copy.id
            );
            let keys = copy
                .provider_ids
                .iter()
                .flatten()
                .filter_map(|(provider, id)| {
                    let provider = provider.to_ascii_lowercase();
                    (!id.is_empty() && matches!(provider.as_str(), "imdb" | "tmdb" | "tvdb"))
                        .then(|| format!("{}:{provider}:{id}", copy.kind))
                })
                .chain(std::iter::once(local));
            for key in keys {
                if let Some(&earlier) = owners.get(&key) {
                    let a = root(&mut parents, earlier);
                    let b = root(&mut parents, i);
                    parents[a.max(b)] = a.min(b);
                } else {
                    owners.insert(key, i);
                }
            }
        }
    }
    let mut groups: Vec<Option<Item>> = (0..items.len()).map(|_| None).collect();
    for (i, mut item) in items.into_iter().enumerate() {
        let slot = &mut groups[root(&mut parents, i)];
        if let Some(first) = slot {
            let editions = std::mem::take(&mut item.copies);
            for copy in std::iter::once(item).chain(editions) {
                if !std::iter::once(&*first)
                    .chain(&first.copies)
                    .any(|i| i.id == copy.id && i.origin == copy.origin)
                {
                    first.copies.push(copy);
                }
            }
        } else {
            *slot = Some(item);
        }
    }
    groups.into_iter().flatten().collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchGroup {
    Movies,
    Shows,
    Episodes,
    People,
    Music,
    Videos,
}

impl SearchGroup {
    pub const ALL: [Self; 6] = [
        Self::Movies,
        Self::Shows,
        Self::Episodes,
        Self::People,
        Self::Music,
        Self::Videos,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Movies => "Movies",
            Self::Shows => "Shows",
            Self::Episodes => "Episodes",
            Self::People => "People",
            Self::Music => "Music",
            Self::Videos => "Videos",
        }
    }

    pub fn on_server(
        self,
        server: &Server,
        term: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Page> {
        let kinds = match self {
            Self::Movies => "Movie",
            Self::Shows => "Series",
            Self::Episodes => "Episode",
            Self::People => "Person",
            Self::Music => "MusicAlbum,MusicArtist,Audio",
            Self::Videos => "Video,MusicVideo",
        };
        let mut page = server.search_group(kinds, term, offset, limit)?;
        server.identify_items(&mut page.items);
        Ok(page)
    }
}

pub fn combined_page(
    servers: &[Server],
    offset: usize,
    get: impl Fn(&Server, usize) -> Result<Page>,
) -> Result<(Page, Vec<String>)> {
    combined_page_limit(servers, offset, PAGE_SIZE, get)
}

fn combined_page_limit(
    servers: &[Server],
    offset: usize,
    limit: usize,
    get: impl Fn(&Server, usize) -> Result<Page>,
) -> Result<(Page, Vec<String>)> {
    let mut items = Vec::new();
    let mut total = 0usize;
    let mut failures = Vec::new();
    for server in servers {
        // The first request supplies both the server's total and the requested slice.
        let start = offset.saturating_sub(total);
        let page = match get(server, start) {
            Ok(p) => p,
            Err(_) => {
                failures.push(server.host().to_owned());
                continue;
            }
        };
        total += page.total_record_count;
        if items.len() < limit {
            let key = server.identity().map(AccountProfile::key);
            items.extend(
                page.items
                    .into_iter()
                    .take(limit - items.len())
                    .map(|mut i| {
                        i.origin = key.clone();
                        i
                    }),
            );
        }
    }
    ensure!(
        failures.len() < servers.len(),
        "No connected Jellyfin server answered the request."
    );
    Ok((
        Page {
            items,
            total_record_count: total,
        },
        failures,
    ))
}

pub fn connections(primary: &Server, accounts: &[Account]) -> Vec<Server> {
    let mut active = HashSet::new();
    if let Some(a) = primary.identity() {
        active.insert(a.server.clone());
    }
    accounts
        .iter()
        .filter(|a| active.insert(a.server.clone()))
        .filter_map(|a| primary.restore_account(a.clone()).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_ids_merge_copies_but_distinct_kinds_stay_separate() {
        let fixture = |id, kind, providers| {
            serde_json::from_value(
                json!({"Id":id,"Name":"Fixture","Type":kind,"ProviderIds":providers}),
            )
            .unwrap()
        };
        let items = copies(vec![
            fixture("a", "Movie", json!({"Imdb":"tt1"})),
            fixture("b", "Movie", json!({"Tmdb":"42"})),
            fixture("c", "Series", json!({"Tmdb":"42"})),
            fixture("d", "Movie", json!({"imdb":"tt1","tmdb":"42"})),
            fixture("e", "Movie", json!({})),
        ]);
        assert_eq!(
            items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["a", "c", "e"]
        );
        assert_eq!(items[0].copies.len(), 2);
    }
}
