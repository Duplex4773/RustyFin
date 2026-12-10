use super::{BrowseLibrary, TitleKey};
use rustyfin_core::{
    jellyfin::{CatalogQuery, Item, Page, catalog_cache as shared, offline::Download},
    preferences,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

use shared::View;

pub(super) fn browse(profile: &Path, query: &CatalogQuery, origin: &str) -> Option<Page> {
    let mut page = if query.favorites {
        let favorite = shared::cached_catalog(profile, query, origin);
        let standard = shared::cached_catalog(
            profile,
            &CatalogQuery {
                favorites: false,
                ..query.clone()
            },
            origin,
        );
        match (favorite, standard) {
            (Some(mut favorite), Some(standard)) => {
                let mut seen: HashSet<_> =
                    favorite.items.iter().map(|item| item.id.clone()).collect();
                favorite
                    .items
                    .extend(standard.items.into_iter().filter(|item| {
                        item.user_data.as_ref().and_then(|data| data.is_favorite) == Some(true)
                            && seen.insert(item.id.clone())
                    }));
                query.filter_cached(&mut favorite.items);
                favorite
            }
            (Some(favorite), None) => favorite,
            (None, Some(mut standard)) => {
                standard.items.retain(|item| {
                    item.user_data.as_ref().and_then(|data| data.is_favorite) == Some(true)
                });
                standard
            }
            (None, None) => return None,
        }
    } else {
        shared::cached_catalog(profile, query, origin)?
    };
    // Android exposes this compound Jellyfin sort in Browse.
    if query.sort == "ProductionYear,SortName" {
        page.items.sort_by(|a, b| {
            let order = a.production_year.cmp(&b.production_year);
            if query.descending {
                order.reverse()
            } else {
                order
            }
        });
    }
    page.total_record_count = page.items.len();
    Some(page)
}

fn child_view(item: &Item) -> View<'_> {
    match (item.kind.as_str(), item.series_id.as_deref()) {
        ("Season", Some(series)) => View::Children {
            item: series,
            season: Some(&item.id),
        },
        _ => View::Children {
            item: &item.id,
            season: None,
        },
    }
}

pub(super) fn remember_details(profile: &Path, item: &Item, children: Vec<Item>) -> Vec<Item> {
    shared::remember_title(profile, item);
    let view = if item.kind == "Series" && children.iter().any(|child| child.kind == "Season") {
        View::Seasons(&item.id)
    } else {
        child_view(item)
    };
    if matches!(
        item.kind.as_str(),
        "Series" | "Season" | "BoxSet" | "Person"
    ) {
        let page = Page {
            total_record_count: children.len(),
            items: children,
        };
        shared::remember_page(profile, view, 0, &page);
        return page.items;
    }
    children
}

fn children(profile: &Path, origin: &str, item: &Item) -> Vec<Item> {
    let seasons = (item.kind == "Series")
        .then(|| shared::cached_page(profile, View::Seasons(&item.id), origin))
        .flatten();
    seasons
        .filter(|page| !page.items.is_empty())
        .or_else(|| shared::cached_page(profile, child_view(item), origin))
        .map(|page| page.items)
        .unwrap_or_default()
}

fn visited_title(profile: &Path, key: &TitleKey) -> Option<Item> {
    shared::cached_page(profile, View::Title(&key.id), &key.origin)?
        .items
        .into_iter()
        .next()
}

pub(super) fn title(profile: &Path, key: &TitleKey, parent: Option<&TitleKey>) -> Option<Item> {
    visited_title(profile, key)
        .or_else(|| {
            let parent = parent.filter(|parent| parent.origin == key.origin)?;
            let parent = visited_title(profile, parent)?;
            children(profile, &key.origin, &parent)
                .into_iter()
                .find(|item| item.id == key.id)
        })
        .or_else(|| {
            BrowseLibrary::ALL.into_iter().find_map(|library| {
                shared::cached_catalog(profile, &library.query(), &key.origin)?
                    .items
                    .into_iter()
                    .find(|item| item.id == key.id)
            })
        })
        .or_else(|| legacy_summary(profile, &key.id))
        .map(|mut item| {
            item.origin = Some(key.origin.clone());
            item
        })
}

#[derive(Default, Deserialize)]
struct Snapshot {
    items: BTreeMap<usize, Item>,
}

#[derive(Deserialize)]
struct LegacyDetails {
    children: Vec<Item>,
}

fn read_details(file: &Path) -> Option<LegacyDetails> {
    serde_json::from_reader(fs::File::open(file).ok()?).ok()
}

fn legacy_summary(profile: &Path, id: &str) -> Option<Item> {
    for entry in fs::read_dir(profile.join("android-catalog-v1"))
        .ok()?
        .flatten()
    {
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
        } else if name.starts_with("base-") {
            let Ok(items) = preferences::load::<Vec<Item>>(&entry.path()) else {
                continue;
            };
            items.into_iter().find(|item| item.id == id)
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

pub(super) fn cached_details(
    profile: &Path,
    key: &TitleKey,
    parent: Option<&TitleKey>,
) -> Option<(Item, Vec<Item>)> {
    let records = Download::list(profile).unwrap_or_default();
    let saved = records
        .iter()
        .find(|download| {
            download.item.id == key.id
                && download.item.origin.as_ref() == Some(&key.origin)
                && download.playable_on_disk(profile)
        })
        .and_then(|download| download.item_with_progress(profile).ok());
    let mut item = title(profile, key, parent).or_else(|| saved.clone())?;
    let mut children = children(profile, &key.origin, &item);
    if let Some(saved) = saved {
        item.user_data = saved.user_data;
    }
    if item.kind == "Season"
        || (item.kind == "Series" && !children.iter().any(|child| child.kind == "Season"))
    {
        let mut seen = HashSet::new();
        for download in records
            .iter()
            .filter(|download| download.belongs_to(&item) && download.playable_on_disk(profile))
        {
            if !seen.insert(&download.item.id) {
                continue;
            }
            let mut episode = download
                .item_with_progress(profile)
                .unwrap_or_else(|_| download.item.clone());
            episode.origin = Some(key.origin.clone());
            if let Some(child) = children.iter_mut().find(|child| child.id == episode.id) {
                *child = episode;
            } else {
                children.push(episode);
            }
        }
        children.sort_by_key(|item| (item.parent_index_number, item.index_number));
    }
    Some((item, children))
}
