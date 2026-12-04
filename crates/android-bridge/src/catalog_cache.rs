use rustyfin_core::{
    jellyfin::{
        CatalogQuery, Item, Page,
        failure::{FailureKind, classify},
        offline::Download,
    },
    preferences,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const MAX_VIEWS: usize = 16;
const MAX_TITLES: usize = 2048;
const MAX_DETAILS: usize = 128;

pub(super) fn unreachable(error: &anyhow::Error) -> bool {
    match classify(error) {
        FailureKind::Connection | FailureKind::Timeout | FailureKind::Server => true,
        // An already connected HTTP transport can close before returning a status.
        FailureKind::Other => error
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|request| request.status().is_none() && request.is_request()),
        _ => false,
    }
}

fn directory(profile: &Path) -> PathBuf {
    profile.join("android-catalog-v1")
}

fn path(profile: &Path, category: &str, key: &str) -> PathBuf {
    directory(profile).join(format!("{category}-{}.json", preferences::item_key(key)))
}

fn catalogue_path(profile: &Path, query: &CatalogQuery) -> PathBuf {
    path(
        profile,
        "view",
        &serde_json::to_string(query).expect("catalogue query is serializable"),
    )
}

fn summary(mut item: Item) -> Item {
    item.media_sources = None;
    item.media_streams = None;
    item.trickplay = None;
    item.current_program = None;
    item.people = None;
    item
}

fn restore_origin(item: &mut Item, origin: &str) {
    item.origin = Some(origin.into());
}

fn prune(current: &Path, category: &str, max_files: usize) {
    let Some(parent) = current.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let mut entries = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let file = entry.path();
            if file == current
                || !name.starts_with(category)
                || !name.ends_with(".json")
                || !entry.file_type().ok()?.is_file()
            {
                return None;
            }
            Some((entry.metadata().ok()?.modified().ok()?, file))
        })
        .collect::<Vec<_>>();
    entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, file) in entries.into_iter().skip(max_files - 1) {
        let _ = fs::remove_file(file);
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    total: usize,
    items: BTreeMap<usize, Item>,
}

pub(super) fn remember_page(profile: &Path, query: &CatalogQuery, offset: usize, page: &Page) {
    let file = catalogue_path(profile, query);
    let mut snapshot: Snapshot = preferences::load(&file).unwrap_or_default();
    if snapshot.total != page.total_record_count
        || (offset == 0
            && page.items.iter().enumerate().any(|(index, item)| {
                snapshot
                    .items
                    .get(&index)
                    .is_some_and(|cached| cached.id != item.id)
            }))
    {
        snapshot.items.clear();
    }
    snapshot.total = page.total_record_count;
    snapshot.items.extend(
        page.items
            .iter()
            .cloned()
            .enumerate()
            .filter_map(|(index, item)| {
                let index = offset.checked_add(index)?;
                (index < snapshot.total && index < MAX_TITLES).then(|| (index, summary(item)))
            }),
    );
    if preferences::save(&file, &snapshot).is_ok() {
        prune(&file, "view-", MAX_VIEWS);
    }
}

pub(super) fn cached_page(
    profile: &Path,
    query: &CatalogQuery,
    origin: &str,
    offset: usize,
    page_size: usize,
) -> Option<Page> {
    let file = catalogue_path(profile, query);
    if !file.is_file() {
        return None;
    }
    let snapshot: Snapshot = preferences::load(&file).ok()?;
    let total = snapshot
        .items
        .keys()
        .enumerate()
        .take_while(|(index, key)| index == *key)
        .count();
    let items = snapshot
        .items
        .into_values()
        .take(total)
        .skip(offset)
        .take(page_size)
        .map(|mut item| {
            restore_origin(&mut item, origin);
            item
        })
        .collect();
    Some(Page {
        items,
        total_record_count: total,
    })
}

#[derive(Deserialize, Serialize)]
pub(super) struct CachedDetails {
    pub item: Item,
    pub children: Vec<Item>,
}

pub(super) fn remember_details(profile: &Path, item: &Item, children: &[Item]) {
    let file = path(profile, "detail", &item.id);
    let details = CachedDetails {
        item: summary(item.clone()),
        children: children
            .iter()
            .take(MAX_TITLES)
            .cloned()
            .map(summary)
            .collect(),
    };
    if preferences::save(&file, &details).is_ok() {
        prune(&file, "detail-", MAX_DETAILS);
    }
}

fn read_details(file: &Path) -> Option<CachedDetails> {
    serde_json::from_reader(fs::File::open(file).ok()?).ok()
}

pub(super) fn remember_more_children(profile: &Path, id: &str, children: &[Item]) {
    let file = path(profile, "detail", id);
    let Some(mut details) = read_details(&file) else {
        return;
    };
    let remaining = MAX_TITLES.saturating_sub(details.children.len());
    details
        .children
        .extend(children.iter().take(remaining).cloned().map(summary));
    let mut seen = std::collections::HashSet::new();
    details
        .children
        .retain(|child| seen.insert(child.id.clone()));
    let _ = preferences::save(&file, &details);
}

fn find_summary(profile: &Path, id: &str) -> Option<Item> {
    for entry in fs::read_dir(directory(profile)).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.ends_with(".json") {
            continue;
        }
        let item = if name.starts_with("view-") {
            let Ok(snapshot) = preferences::load::<Snapshot>(&entry.path()) else {
                continue;
            };
            snapshot.items.into_values().find(|item| item.id == id)
        } else if name.starts_with("detail-") {
            read_details(&entry.path())
                .and_then(|details| details.children.into_iter().find(|item| item.id == id))
        } else {
            None
        };
        if item.is_some() {
            return item;
        }
    }
    None
}

pub(super) fn cached_details(profile: &Path, origin: &str, id: &str) -> Option<CachedDetails> {
    let file = path(profile, "detail", id);
    let cached = read_details(&file);
    let downloads: Vec<_> = Download::list(profile)
        .unwrap_or_default()
        .into_iter()
        .filter(|d| super::offline::playable(d, profile))
        .collect();
    let saved = downloads
        .iter()
        .find(|d| d.item.id == id)
        .and_then(|d| d.item_with_progress(profile).ok());
    let mut details = match cached {
        Some(details) => details,
        None => CachedDetails {
            item: find_summary(profile, id).or_else(|| saved.clone())?,
            children: Vec::new(),
        },
    };
    if let Some(saved) = saved {
        details.item.user_data = saved.user_data;
    }
    let show_episodes = match details.item.kind.as_str() {
        "Season" => true,
        "Series" => !details.children.iter().any(|child| child.kind == "Season"),
        _ => false,
    };
    if show_episodes {
        let mut seen = HashSet::new();
        for download in downloads
            .iter()
            .filter(|d| super::offline::belongs_to(d, id))
        {
            if !seen.insert(&download.item.id) {
                continue;
            }
            let episode = download
                .item_with_progress(profile)
                .unwrap_or_else(|_| download.item.clone());
            if let Some(child) = details
                .children
                .iter_mut()
                .find(|child| child.id == episode.id)
            {
                *child = summary(episode);
            } else {
                details.children.push(summary(episode));
            }
        }
        details
            .children
            .sort_by_key(|item| (item.parent_index_number, item.index_number));
    }
    restore_origin(&mut details.item, origin);
    for child in &mut details.children {
        restore_origin(child, origin);
    }
    Some(details)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyfin_core::{
        jellyfin::{Account, ClientConfig, Server},
        preferences::StorageRoots,
    };
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::Duration,
    };

    fn probe_error(response: &'static [u8]) -> anyhow::Error {
        let root = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let account = Account::decode_from_vault(
            &serde_json::to_vec(&json!({
                "server": address, "device": "fixture", "user": "west", "token": "fixture",
            }))
            .unwrap(),
        )
        .unwrap();
        let server = Server::restore(
            account,
            ClientConfig {
                device_name: "Android fixture".into(),
                installation_id: "fixture".into(),
                app_version: "1".into(),
                storage: StorageRoots {
                    data: root.path().join("profiles"),
                    cache: root.path().join("cache"),
                },
            },
        )
        .unwrap();
        let reply = thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            connection
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            for line in BufReader::new(&connection).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            connection.write_all(response).unwrap();
        });
        let error = server
            .libraries_with_timeout(Duration::from_secs(4))
            .err()
            .expect("expected a failed probe");
        reply.join().unwrap();
        error
    }

    #[test]
    fn a_closed_connection_is_offline_but_rejected_credentials_are_not() {
        let error = probe_error(b"");
        assert!(
            unreachable(&error),
            "HTTP connection closed before a response ({:?})",
            classify(&error)
        );
        let error = probe_error(
            b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(classify(&error), FailureKind::Unauthorized);
        assert!(!unreachable(&error));
    }

    fn item(id: &str) -> Item {
        serde_json::from_value(json!({
            "Id": id,
            "Name": "Fixture title",
            "Type": "Movie",
            "MediaSources": [{"Id": "source", "Path": "https://fixture.invalid/private"}]
        }))
        .unwrap()
    }

    #[test]
    fn remembers_contiguous_account_pages_without_media_paths() {
        let folder = tempfile::tempdir().unwrap();
        let west = folder.path().join("west");
        let east = folder.path().join("east");
        let query = CatalogQuery::default();
        for (offset, id) in ["one", "two"].into_iter().enumerate() {
            remember_page(
                &west,
                &query,
                offset,
                &Page {
                    items: vec![item(id)],
                    total_record_count: 4,
                },
            );
        }
        let page = cached_page(&west, &query, "west", 1, 36).unwrap();
        assert_eq!(page.total_record_count, 2);
        assert_eq!(page.items[0].id, "two");
        assert_eq!(page.items[0].origin.as_deref(), Some("west"));
        assert!(page.items[0].media_sources.is_none());
        assert!(cached_page(&east, &query, "east", 0, 36).is_none());
        assert!(
            !fs::read_to_string(catalogue_path(&west, &query))
                .unwrap()
                .contains("fixture.invalid")
        );
    }

    #[test]
    fn opens_cached_children_after_an_offline_restart() {
        let folder = tempfile::tempdir().unwrap();
        remember_details(folder.path(), &item("parent"), &[item("first")]);
        remember_more_children(folder.path(), "parent", &[item("first"), item("second")]);
        let parent = cached_details(folder.path(), "west", "parent").unwrap();
        assert_eq!(parent.children.len(), 2);
        let child = cached_details(folder.path(), "west", "second").unwrap();
        assert_eq!(child.item.origin.as_deref(), Some("west"));
        assert!(child.item.media_sources.is_none());
    }
}
