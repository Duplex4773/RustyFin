//! Bounded offline catalog snapshots. Use the profile directory of the catalog owner.
use super::{
    CatalogQuery, Item, Page, Server, Shelf,
    federation::{HomeFeed, home_shelves},
};
use crate::preferences;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub const MAX_VIEWS: usize = 32;
const MAX_TITLES: usize = 2048;
const CATALOG_CACHE_AGE: Duration = Duration::from_secs(60 * 60);

fn cache_root(profile: &Path) -> PathBuf {
    profile.join("offline-catalog-v1")
}

fn cached_items(profile: &Path, file: &str, owner: &str) -> Vec<Item> {
    let mut items: Vec<Item> =
        preferences::load(&cache_root(profile).join(file)).unwrap_or_default();
    restore_origins(&mut items, owner);
    items
}

fn restore_origins(items: &mut [Item], owner: &str) {
    for item in items {
        item.origin = Some(owner.to_owned());
    }
}

fn without_server_paths(mut item: Item) -> Item {
    for source in item.media_sources.iter_mut().flatten() {
        source.path = None;
    }
    item.current_program = None;
    item
}

fn query_key(query: &CatalogQuery) -> String {
    format!(
        "browse-{}",
        serde_json::to_string(query).expect("catalog query is serializable")
    )
}

/// A saved Browse query or title-detail result scoped to one Jellyfin address.
#[derive(Clone, Copy)]
pub enum View<'a> {
    Catalog(&'a CatalogQuery),
    Title(&'a str),
    Seasons(&'a str),
    Children {
        item: &'a str,
        season: Option<&'a str>,
    },
}

impl View<'_> {
    fn key(self) -> String {
        match self {
            Self::Catalog(query) => query_key(query),
            Self::Title(item) => format!("title-{item}"),
            Self::Seasons(item) => format!("seasons-{item}"),
            Self::Children { item, season } => {
                format!("children-{item}-{}", season.unwrap_or_default())
            }
        }
    }
}

fn cache_file(profile: &Path, key: &str) -> PathBuf {
    cache_root(profile).join(format!("view-{}.json", preferences::item_key(key)))
}

fn catalog_file(profile: &Path, query: &CatalogQuery) -> PathBuf {
    cache_root(profile).join(format!(
        "catalog-{}.json",
        preferences::item_key(&query_key(query)),
    ))
}

pub fn library_query(library: &Item) -> CatalogQuery {
    CatalogQuery {
        kind: library.catalog_kind().unwrap_or("Folder"),
        library: Some(library.id.clone()),
        ..Default::default()
    }
}

pub fn cache_library(server: &Server, profile: &Path, query: &CatalogQuery) -> Result<()> {
    let path = catalog_file(profile, query);
    if path
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .is_some_and(|time| time.elapsed().is_ok_and(|age| age < CATALOG_CACHE_AGE))
    {
        return Ok(());
    }
    let mut items = Vec::new();
    while items.len() < MAX_TITLES {
        let limit = (MAX_TITLES - items.len()).min(192);
        let page = server.catalog(query, None, items.len(), limit)?;
        if page.items.is_empty() {
            anyhow::ensure!(
                items.len() >= page.total_record_count,
                "Incomplete library page."
            );
            break;
        }
        items.extend(page.items.into_iter().take(limit).map(without_server_paths));
        if items.len() >= page.total_record_count {
            break;
        }
    }
    preferences::save(&path, &items)
}

pub fn cached_catalog(profile: &Path, query: &CatalogQuery, owner: &str) -> Option<Page> {
    let visited = cached_page(profile, View::Catalog(query), owner);
    if query.filters.watch_later {
        return visited;
    }
    let base = CatalogQuery {
        library: query.library.clone(),
        kind: query.kind,
        favorites: query.favorites,
        ..Default::default()
    };
    let path = catalog_file(profile, &base);
    let seeded = if path.is_file() {
        preferences::load::<Vec<Item>>(&path).ok()
    } else {
        None
    }
    .or_else(|| legacy_seed(profile, &base))
    .or_else(|| cached_page(profile, View::Catalog(&base), owner).map(|page| page.items));
    let Some(mut items) = seeded else {
        return visited;
    };
    if query != &base {
        query.filter_cached(&mut items);
    }
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.id.clone()));
    if visited
        .as_ref()
        .is_some_and(|page| page.items.len() >= items.len())
    {
        return visited;
    }
    // Keep updated user data and metadata from pages the viewer loaded more recently.
    if let Some(page) = visited {
        let mut recent: std::collections::HashMap<_, _> = page
            .items
            .into_iter()
            .map(|item| (item.id.clone(), item))
            .collect();
        for item in &mut items {
            if let Some(update) = recent.remove(&item.id) {
                *item = update;
            }
        }
    }
    restore_origins(&mut items, owner);
    Some(Page {
        total_record_count: items.len(),
        items,
    })
}

fn home_file(feed: HomeFeed) -> Option<&'static str> {
    match feed {
        HomeFeed::Resume => Some("home-resume.json"),
        HomeFeed::NextUp => Some("home-next-up.json"),
        HomeFeed::RecentTv => Some("home-recent-tv.json"),
        HomeFeed::RecentMovies => Some("home-recent-movies.json"),
        _ => None,
    }
}

pub fn remember_home_feed(server: &Server, feed: HomeFeed, items: &[Item]) {
    let (Ok(profile), Some(file)) = (server.profile_path(), home_file(feed)) else {
        return;
    };
    let items: Vec<_> = items
        .iter()
        .take(24)
        .cloned()
        .map(without_server_paths)
        .collect();
    let _ = preferences::save(&cache_root(&profile).join(file), &items);
}

pub fn cached_home(
    profile: &Path,
    owner: &str,
    prefs: &crate::preferences::HomePreferences,
) -> Vec<Shelf> {
    let items = HomeFeed::ALL.map(|feed| {
        home_file(feed).map_or_else(Vec::new, |file| cached_items(profile, file, owner))
    });
    let mut shelves = home_shelves(
        std::iter::once(items.each_ref().map(Vec::as_slice)),
        false,
        |item| !prefs.dismissed.iter().any(|title| title.contains(item)),
    );
    shelves.retain(|shelf| !shelf.items.is_empty() && prefs.shelf_visible(shelf.kind));
    let order = prefs.layout.shelf_order();
    shelves.sort_by_key(|shelf| order.iter().position(|&kind| kind == shelf.kind));
    shelves
}

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    total: usize,
    items: BTreeMap<usize, Item>,
}

/// Merge the visited part of a view. Call this after a successful online request.
pub fn remember_page(profile: &Path, view: View<'_>, offset: usize, page: &Page) {
    let _ = write_page(profile, view, offset, page);
}

fn write_page(profile: &Path, view: View<'_>, offset: usize, page: &Page) -> Result<()> {
    let root = cache_root(profile);
    fs::create_dir_all(&root)?;
    // Readers see a complete snapshot. Serialize concurrent read/merge/prune operations.
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("views.lock"))?;
    lock.lock()?;
    let path = cache_file(profile, &view.key());
    let mut cache: Snapshot = preferences::load(&path).unwrap_or_default();
    if cache.total != page.total_record_count
        || (offset == 0
            && page.items.iter().enumerate().any(|(index, item)| {
                cache
                    .items
                    .get(&index)
                    .is_some_and(|saved| saved.id != item.id)
            }))
    {
        cache.items.clear();
    }
    cache.total = page.total_record_count;
    let end = offset
        .saturating_add(page.items.len().min(MAX_TITLES))
        .min(cache.total);
    cache
        .items
        .retain(|index, _| *index < cache.total && !(*index >= offset && *index < end));
    cache.items.extend(
        (offset..end).zip(
            page.items
                .iter()
                .take(MAX_TITLES)
                .cloned()
                .map(without_server_paths),
        ),
    );
    while cache.items.len() > MAX_TITLES {
        cache.items.pop_last();
    }
    preferences::save(&path, &cache)?;
    prune_views(profile, &path);
    Ok(())
}

fn prune_views(profile: &Path, current: &Path) {
    let Ok(files) = fs::read_dir(cache_root(profile)) else {
        return;
    };
    let mut files = files
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let path = entry.path();
            if path == current
                || !name.starts_with("view-")
                || !name.ends_with(".json")
                || !entry.file_type().ok()?.is_file()
            {
                return None;
            }
            Some((entry.metadata().ok()?.modified().ok()?, path))
        })
        .collect::<Vec<(std::time::SystemTime, PathBuf)>>();
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().skip(MAX_VIEWS - 1) {
        let _ = fs::remove_file(path);
    }
}

/// Restore locally stored results and reattach the active address-specific item origin.
pub fn cached_page(profile: &Path, view: View<'_>, owner: &str) -> Option<Page> {
    let path = cache_file(profile, &view.key());
    let mut items = if path.is_file() {
        preferences::load::<Snapshot>(&path)
            .ok()
            .map(|snapshot| snapshot.items.into_values().collect())
    } else {
        None
    }
    .or_else(|| legacy_page(profile, view))?;
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.id.clone()));
    restore_origins(&mut items, owner);
    Some(Page {
        total_record_count: items.len(),
        items,
    })
}

pub fn remember_title(profile: &Path, item: &Item) {
    remember_page(
        profile,
        View::Title(&item.id),
        0,
        &Page {
            items: vec![item.clone()],
            total_record_count: 1,
        },
    );
}

/// Save the authenticated account's list for offline library navigation.
pub fn remember_libraries(profile: &Path, items: &[Item]) {
    let items: Vec<_> = items.iter().cloned().map(without_server_paths).collect();
    let _ = preferences::save(&cache_root(profile).join("libraries.json"), &items);
}

pub fn cached_libraries(profile: &Path, owner: &str) -> Vec<Item> {
    cached_items(profile, "libraries.json", owner)
}

fn read_legacy<T: serde::de::DeserializeOwned>(
    profile: &Path,
    category: &str,
    key: &str,
) -> Option<T> {
    let path = profile
        .join("android-catalog-v1")
        .join(format!("{category}-{}.json", preferences::item_key(key)));
    serde_json::from_reader(fs::File::open(path).ok()?).ok()
}

#[derive(Deserialize)]
struct LegacyDetails {
    item: Item,
    children: Vec<Item>,
}

fn legacy_seed(profile: &Path, base: &CatalogQuery) -> Option<Vec<Item>> {
    let query = CatalogQuery {
        favorites: false,
        ..base.clone()
    };
    let key = serde_json::to_string(&query).ok()?;
    let mut items: Vec<Item> = read_legacy(profile, "base", &key).or_else(|| {
        read_legacy::<Snapshot>(profile, "view", &key)
            .map(|snapshot| snapshot.items.into_values().collect())
    })?;
    if base.favorites {
        items
            .retain(|item| item.user_data.as_ref().and_then(|data| data.is_favorite) == Some(true));
    }
    Some(items)
}

fn legacy_page(profile: &Path, view: View<'_>) -> Option<Vec<Item>> {
    let children = |item: &str| {
        read_legacy::<LegacyDetails>(profile, "detail", item).map(|detail| detail.children)
    };
    match view {
        View::Catalog(query) => {
            let key = serde_json::to_string(query).ok()?;
            let snapshot: Snapshot = read_legacy(profile, "view", &key)?;
            Some(snapshot.items.into_values().collect())
        }
        View::Title(item) => {
            let detail: LegacyDetails = read_legacy(profile, "detail", item)?;
            Some(vec![detail.item])
        }
        View::Seasons(item) => children(item).map(|children| {
            children
                .into_iter()
                .filter(|item| item.kind == "Season")
                .collect()
        }),
        View::Children {
            item,
            season: Some(season),
        } => children(season).or_else(|| {
            children(item).map(|episodes| {
                episodes
                    .into_iter()
                    .filter(|ep| ep.season_id.as_deref() == Some(season))
                    .collect()
            })
        }),
        View::Children { item, season: None } => children(item).map(|children| {
            children
                .into_iter()
                .filter(|item| item.kind != "Season")
                .collect()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str) -> Item {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": name,
            "Type": "Movie",
            "MediaSources": [{"Id": "cut", "Path": "sensitive server location"}],
        }))
        .unwrap()
    }

    #[test]
    fn disk_snapshot_keeps_loaded_pages_and_restores_only_their_owner() {
        let temp = tempfile::tempdir().unwrap();
        let east = temp.path().join("east");
        let west = temp.path().join("west");
        let query = CatalogQuery::default();
        let view = View::Catalog(&query);
        remember_page(
            &east,
            view,
            0,
            &Page {
                items: vec![item("same", "East title")],
                total_record_count: 3,
            },
        );
        remember_page(
            &east,
            view,
            2,
            &Page {
                items: vec![item("other", "East third")],
                total_record_count: 3,
            },
        );
        remember_page(
            &west,
            view,
            0,
            &Page {
                items: vec![item("same", "West title")],
                total_record_count: 1,
            },
        );
        let page = cached_page(&east, view, "east").unwrap();
        assert_eq!(page.total_record_count, 2);
        assert_eq!(page.items[0].name, "East title");
        assert_eq!(page.items[1].name, "East third");
        assert!(
            page.items
                .iter()
                .all(|i| i.origin.as_deref() == Some("east"))
        );
        assert!(
            page.items[0].media_sources.as_ref().unwrap()[0]
                .path
                .is_none()
        );
        let page = cached_page(&west, view, "west").unwrap();
        assert_eq!(page.items[0].name, "West title");
        assert_eq!(page.items[0].origin.as_deref(), Some("west"));
    }

    #[test]
    fn offline_catalog_uses_saved_titles_beyond_the_visited_page_and_supports_filters() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path();
        let mut query = CatalogQuery {
            library: Some("movies".into()),
            ..Default::default()
        };
        let mut second = item("b", "Second");
        second.production_year = Some(2023);
        let mut first = item("a", "First");
        first.production_year = Some(2024);
        preferences::save(&catalog_file(profile, &query), &[first.clone(), second]).unwrap();
        first.name = "First updated".into();
        remember_page(
            profile,
            View::Catalog(&query),
            0,
            &Page {
                items: vec![first],
                total_record_count: 2,
            },
        );

        let page = cached_catalog(profile, &query, "west").unwrap();
        assert_eq!(page.total_record_count, 2);
        assert_eq!(page.items[0].name, "First updated");
        assert_eq!(page.items[1].origin.as_deref(), Some("west"));

        query.filters.year = Some(2023);
        let filtered = cached_catalog(profile, &query, "west").unwrap();
        assert_eq!(filtered.total_record_count, 1);
        assert_eq!(filtered.items[0].id, "b");
    }

    #[test]
    fn discover_restores_a_saved_feed_for_its_own_account() {
        let temp = tempfile::tempdir().unwrap();
        let east = temp.path().join("east");
        let west = temp.path().join("west");
        preferences::save(
            &cache_root(&east).join("home-recent-movies.json"),
            &[item("a", "Saved film")],
        )
        .unwrap();
        let prefs = Default::default();
        assert!(cached_home(&west, "west", &prefs).is_empty());
        let shelves = cached_home(&east, "east", &prefs);
        assert_eq!(shelves.len(), 1);
        assert_eq!(shelves[0].items[0].origin.as_deref(), Some("east"));
        assert_eq!(shelves[0].items[0].name, "Saved film");
    }

    #[test]
    fn reads_phone_views_and_details_while_offline_on_upgrade() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path();
        let base = CatalogQuery::default();
        let key = preferences::item_key(&serde_json::to_string(&base).unwrap());
        let file = profile
            .join("android-catalog-v1")
            .join(format!("base-{key}.json"));
        preferences::save(&file, &[item("a", "Phone film")]).unwrap();
        let detail = profile
            .join("android-catalog-v1")
            .join(format!("detail-{}.json", preferences::item_key("a")));
        preferences::save(
            &detail,
            &serde_json::json!({"item":item("a", "Phone details"),"children":[]}),
        )
        .unwrap();

        let page = cached_catalog(profile, &base, "east").unwrap();
        assert_eq!(page.items[0].name, "Phone film");
        assert_eq!(page.items[0].origin.as_deref(), Some("east"));
        let page = cached_page(profile, View::Title("a"), "east").unwrap();
        assert_eq!(page.items[0].name, "Phone details");
        remember_title(profile, &item("a", "Refreshed title"));
        let page = cached_page(profile, View::Title("a"), "east").unwrap();
        assert_eq!(page.items[0].name, "Refreshed title");
    }
}
