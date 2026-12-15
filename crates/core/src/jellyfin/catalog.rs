use super::{Item, Page, Server, Stream, download_accounts, read};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io::Read};

pub const PAGE_SIZE: usize = 36;
pub const LIBRARY_PAGE_SIZE: usize = 90;
const FIELDS: &str = "Overview,Genres,MediaSources,MediaStreams,ProviderIds";
const COLLECTION_FIELDS: &str = "Overview,Genres,MediaSources,MediaStreams,ProviderIds,People";
const MOVING_PICTURES: &str = "Movie,Series,Episode,Video,Audio,MusicAlbum,MusicArtist,MusicVideo";

fn collection_release(item: &Item) -> (Option<u32>, Option<&str>) {
    let date = item
        .premiere_date
        .as_deref()
        .and_then(|value| value.get(..10))
        .filter(|date| {
            let bytes = date.as_bytes();
            bytes[4] == b'-'
                && bytes[7] == b'-'
                && bytes
                    .iter()
                    .enumerate()
                    .all(|(i, byte)| i == 4 || i == 7 || byte.is_ascii_digit())
                && !matches!(&date[..4], "0000" | "0001")
        });
    let year = date
        .and_then(|date| date[..4].parse().ok())
        .or(item.production_year)
        .filter(|year| *year > 1);
    (year, date)
}

fn release_key(item: &Item) -> (u32, &str, &str, &str) {
    let (year, date) = collection_release(item);
    (
        year.unwrap_or(u32::MAX),
        date.unwrap_or("~"),
        item.sort_name.as_deref().unwrap_or(&item.name),
        &item.id,
    )
}

pub fn catalog_initial(sort_name: Option<&str>, name: &str) -> char {
    sort_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(name)
        .trim_start()
        .chars()
        .next()
        .filter(char::is_ascii_alphabetic)
        .map_or('#', |c| c.to_ascii_uppercase())
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Art {
    pub origin: Option<String>,
    pub owner: String,
    pub kind: ArtKind,
    pub max_width: u16,
    tag: String,
}

impl Art {
    pub fn cache_key(&self, profile: &str) -> Option<String> {
        if self.tag.is_empty() {
            return None;
        }
        let variant =
            serde_json::to_string(&(profile, &self.owner, self.kind, self.max_width, &self.tag))
                .ok()?;
        Some(crate::preferences::item_key(&variant))
    }
}

impl super::Person {
    pub fn portrait(&self, origin: Option<&str>) -> Option<Art> {
        Some(Art {
            origin: origin.map(str::to_owned),
            owner: self.id.clone(),
            kind: ArtKind::Poster,
            max_width: 240,
            tag: self.primary_image_tag.clone()?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
pub enum ArtKind {
    Poster,
    LargePoster,
    Thumb,
    Backdrop,
    SmallBackdrop,
    Chapter(usize),
    Logo,
}

impl Item {
    /// Match the timeline to the order returned by `Server::collection_lineup`.
    pub fn collection_year(&self) -> Option<u32> {
        collection_release(self).0
    }

    /// Backdrop for a selected title, falling back to its landscape thumbnail.
    pub fn background_art(&self) -> Option<Art> {
        self.art(ArtKind::Backdrop)
            .or_else(|| self.art(ArtKind::Thumb))
    }

    pub fn art(&self, kind: ArtKind) -> Option<Art> {
        let max_width = match kind {
            ArtKind::Poster | ArtKind::Chapter(_) => 320,
            ArtKind::LargePoster => 640,
            ArtKind::Thumb | ArtKind::SmallBackdrop => 480,
            ArtKind::Logo => 960,
            ArtKind::Backdrop => 1440,
        };
        let local_tag = |name| self.image_tags.as_ref()?.get(name);
        let own = |tag: &String| {
            Some(Art {
                origin: self.origin.clone(),
                owner: self.id.clone(),
                kind,
                max_width,
                tag: tag.clone(),
            })
        };
        let inherited = |id: &Option<String>, tag: Option<&String>| {
            Some(Art {
                origin: self.origin.clone(),
                owner: id.clone()?,
                kind,
                max_width,
                tag: tag?.clone(),
            })
        };
        match kind {
            ArtKind::Chapter(i) => own(self.chapters.as_ref()?.get(i)?.image_tag.as_ref()?),
            ArtKind::Poster | ArtKind::LargePoster => {
                if self.kind == "Audio"
                    && let Some(art) =
                        inherited(&self.album_id, self.album_primary_image_tag.as_ref())
                {
                    return Some(art);
                }
                if self.kind == "Episode"
                    && let Some(art) =
                        inherited(&self.series_id, self.series_primary_image_tag.as_ref())
                {
                    return Some(art);
                }
                own(local_tag("Primary")?)
            }
            ArtKind::Thumb => own(local_tag("Primary")?),
            ArtKind::Backdrop | ArtKind::SmallBackdrop => self
                .backdrop_image_tags
                .as_ref()
                .and_then(|t| t.first())
                .and_then(own)
                .or_else(|| {
                    inherited(
                        &self.parent_backdrop_item_id,
                        self.parent_backdrop_image_tags.as_ref()?.first(),
                    )
                }),
            ArtKind::Logo => local_tag("Logo").and_then(own).or_else(|| {
                inherited(
                    &self.parent_logo_item_id,
                    self.parent_logo_image_tag.as_ref(),
                )
            }),
        }
    }

    pub fn landscape(&self) -> Option<Art> {
        if self.kind == "Episode" {
            self.art(ArtKind::Thumb)
                .or_else(|| self.art(ArtKind::SmallBackdrop))
        } else {
            self.art(ArtKind::SmallBackdrop)
                .or_else(|| self.art(ArtKind::Thumb))
        }
    }

    pub fn position(&self) -> u64 {
        self.user_data
            .as_ref()
            .and_then(|u| u.playback_position_ticks)
            .unwrap_or(0)
    }

    pub fn playable(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "Movie" | "Episode" | "Video" | "Trailer" | "MusicVideo" | "Audio"
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShelfKind {
    Continue,
    RecentTv,
    RecentMovies,
    BecauseYouWatched,
    HdrShowcase,
    ContinueCollection,
    Under90,
    TopUnwatched,
    LiveNow,
    TopPicks,
    MoviePicks,
    SeriesPicks,
    LovedPicks,
    LikedPicks,
    Creators,
    CoreTheme,
    BlendTheme,
    DiscoveryTheme,
    Rewatch,
}

impl ShelfKind {
    pub const ALL: [Self; 19] = [
        Self::Continue,
        Self::RecentTv,
        Self::RecentMovies,
        Self::BecauseYouWatched,
        Self::HdrShowcase,
        Self::ContinueCollection,
        Self::Under90,
        Self::TopUnwatched,
        Self::LiveNow,
        Self::TopPicks,
        Self::MoviePicks,
        Self::SeriesPicks,
        Self::LovedPicks,
        Self::LikedPicks,
        Self::Creators,
        Self::CoreTheme,
        Self::BlendTheme,
        Self::DiscoveryTheme,
        Self::Rewatch,
    ];

    pub fn ranked(self) -> bool {
        matches!(
            self,
            Self::BecauseYouWatched
                | Self::TopPicks
                | Self::MoviePicks
                | Self::SeriesPicks
                | Self::LovedPicks
                | Self::LikedPicks
                | Self::Creators
                | Self::CoreTheme
                | Self::BlendTheme
                | Self::DiscoveryTheme
                | Self::Rewatch
        )
    }

    pub fn contextual(self) -> bool {
        matches!(
            self,
            Self::BecauseYouWatched | Self::CoreTheme | Self::BlendTheme | Self::DiscoveryTheme
        )
    }

    pub fn optional(self) -> bool {
        !matches!(self, Self::Continue | Self::RecentTv | Self::RecentMovies)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Continue => "Continue Watching",
            Self::RecentTv => "Recently Added TV",
            Self::RecentMovies => "Recently Added Movies",
            Self::BecauseYouWatched => "Because You Watched",
            Self::HdrShowcase => "4K HDR Showcase",
            Self::ContinueCollection => "Continue a Collection",
            Self::Under90 => "Under 90 Minutes",
            Self::TopUnwatched => "Top Rated Unwatched",
            Self::LiveNow => "Live Now",
            Self::TopPicks => "Top Picks",
            Self::MoviePicks => "Top Picks in Movies",
            Self::SeriesPicks => "Top Picks in TV",
            Self::LovedPicks => "Based on What You Loved",
            Self::LikedPicks => "Based on What You Liked",
            Self::Creators => "From Your Favourite Creators",
            Self::CoreTheme => "Favourite Genre",
            Self::BlendTheme => "Genre Mix",
            Self::DiscoveryTheme => "Explore a Theme",
            Self::Rewatch => "Watch It Again",
        }
    }

    pub fn art(self, item: &Item) -> Option<Art> {
        match self {
            // Keep landscape thumbnails sharp at high Windows display scales.
            Self::Continue => Some(Art {
                max_width: 720,
                ..item.landscape()?
            }),
            Self::LiveNow => item
                .current_program
                .as_deref()
                .and_then(Item::landscape)
                .map(|mut art| {
                    art.origin.clone_from(&item.origin);
                    art
                })
                .or_else(|| item.landscape()),
            _ => item.art(ArtKind::Poster),
        }
    }
}

pub struct Shelf {
    pub custom_heading: Option<String>,
    pub kind: ShelfKind,
    pub items: Vec<Item>,
}

impl Shelf {
    pub fn heading(&self) -> String {
        if let Some(heading) = &self.custom_heading {
            return heading.clone();
        }
        if self.kind == ShelfKind::BecauseYouWatched
            && let Some(reason) = self.items.first().and_then(|i| i.shelf_context.as_deref())
            && self
                .items
                .iter()
                .all(|i| i.shelf_context.as_deref() == Some(reason))
        {
            format!("Because You Watched {reason}")
        } else {
            self.kind.title().to_owned()
        }
    }
}

// Jellyfin can return an in-progress episode in both Resume and NextUp.
// Keep the in-progress episode even when NextUp points to another episode of the same show.
pub(super) fn continue_watching(resume: Vec<Item>, next: Vec<Item>) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut unique = |i: &Item| seen.insert(i.series_id.as_ref().unwrap_or(&i.id).clone());
    let mut resume = resume
        .into_iter()
        .filter(|i| i.position() > 0 && unique(i))
        .peekable();
    let first_is_episode = resume.peek().is_none_or(|i| i.kind == "Episode");
    let (episodes, films): (Vec<_>, _) = resume.partition(|i| i.kind == "Episode");
    let (first, third) = if first_is_episode {
        (episodes, films)
    } else {
        (films, episodes)
    };
    let mut next = next.into_iter().filter(|i| {
        i.kind == "Episode"
            && i.user_data.as_ref().and_then(|u| u.played) != Some(true)
            && unique(i)
    });
    let (mut first, mut third) = (first.into_iter(), third.into_iter());
    let mut queue = Vec::new();
    loop {
        let size = queue.len();
        queue.extend(first.next());
        queue.extend(next.next());
        queue.extend(third.next());
        if queue.len() == size {
            return queue;
        }
    }
}

#[cfg(test)]
mod discover_tests {
    use super::*;
    use serde_json::json;

    fn entry(id: &str, series: Option<&str>, position: u64, played: bool) -> Item {
        serde_json::from_value(json!({
            "Id": id, "Name": id, "Type": if series.is_some() {"Episode"} else {"Movie"},
            "SeriesId": series, "UserData": {"PlaybackPositionTicks":position, "Played":played}
        }))
        .unwrap()
    }

    #[test]
    fn resumes_win_over_next_up_for_the_same_series() {
        let queue = continue_watching(
            vec![
                entry("paused", Some("series"), 98, false),
                entry("movie", None, 35, false),
            ],
            vec![
                entry("paused", Some("series"), 98, false),
                entry("later", Some("series"), 0, false),
                entry("seen", Some("other"), 0, true),
                entry("next", Some("other"), 0, false),
            ],
        );
        assert_eq!(
            queue
                .iter()
                .map(|i| (i.id.as_str(), i.position()))
                .collect::<Vec<_>>(),
            [("paused", 98), ("next", 0), ("movie", 35)]
        );
    }

    #[test]
    fn next_up_also_works_without_an_unfinished_title() {
        let queue = continue_watching(vec![], vec![entry("next", Some("show"), 0, false)]);
        assert_eq!(queue[0].id, "next");
        assert!(continue_watching(vec![], vec![]).is_empty());
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowseFilters {
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub under_minutes: Option<u32>,
    pub uhd: bool,
    pub hdr: bool,
    pub watch_later: bool,
}

// Persist only the known Jellyfin query tokens accepted by the two deserializers.
type QueryToken = &'static str;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogQuery {
    #[serde(deserialize_with = "catalog_kind")]
    pub kind: QueryToken,
    pub filters: BrowseFilters,
    #[serde(deserialize_with = "catalog_sort")]
    pub sort: QueryToken,
    pub descending: bool,
    pub favorites: bool,
    pub unwatched: bool,
    pub initial: Option<char>,
    pub library: Option<String>,
}

impl Item {
    pub fn catalog_kind(&self) -> Option<&'static str> {
        match self.collection_type.as_deref()? {
            "movies" => Some("Movie"),
            "tvshows" => Some("Series"),
            "music" => Some("MusicAlbum"),
            "musicvideos" => Some("MusicVideo"),
            "boxsets" => Some("BoxSet"),
            "playlists" => Some("Playlist"),
            "homevideos" => Some("Folder"),
            _ => None,
        }
    }
}

fn catalog_kind<'de, D: serde::Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    let value = String::deserialize(d)?;
    Ok([
        "Movie",
        "Series",
        "Episode",
        "MusicAlbum",
        "MusicArtist",
        "Audio",
        "MusicVideo",
        "Folder",
        "BoxSet",
        "Playlist",
        CatalogQuery::favourites().kind,
    ]
    .into_iter()
    .find(|k| *k == value)
    .unwrap_or("Movie"))
}
fn catalog_sort<'de, D: serde::Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    let value = String::deserialize(d)?;
    Ok(["SortName", "CommunityRating", "DateCreated"]
        .into_iter()
        .find(|k| *k == value)
        .unwrap_or("SortName"))
}
impl Default for CatalogQuery {
    fn default() -> Self {
        Self {
            kind: "Movie",
            filters: Default::default(),
            sort: "SortName",
            descending: false,
            favorites: false,
            unwatched: false,
            initial: None,
            library: None,
        }
    }
}

impl CatalogQuery {
    pub fn watch_later() -> Self {
        Self {
            kind: Self::favourites().kind,
            filters: BrowseFilters {
                watch_later: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    pub fn local_filters(&self) -> bool {
        self.filters.under_minutes.is_some()
            || self.filters.uhd
            || self.filters.hdr
            || self.filters.watch_later
    }

    fn matches_file(&self, item: &Item) -> bool {
        let f = &self.filters;
        if let Some(limit) = f.under_minutes
            && !item
                .run_time_ticks
                .is_some_and(|n| n > 0 && n < u64::from(limit) * 600_000_000)
        {
            return false;
        }
        if !f.uhd && !f.hdr {
            return true;
        }
        let matches = |s: &Stream| {
            s.kind == "Video"
                && !s.is_attached_pic
                && (!f.uhd || s.width.unwrap_or(0) >= 3800 || s.height.unwrap_or(0) >= 2160)
                && (!f.hdr
                    || s.is_dolby_vision()
                    || s.range().is_some_and(|r| {
                        r.starts_with("HDR") || matches!(r.as_str(), "PQ" | "HLG")
                    })
                    || s.color_transfer
                        .as_deref()
                        .is_some_and(|t| matches!(t, "smpte2084" | "arib-std-b67")))
        };
        item.media_sources
            .iter()
            .flatten()
            .flat_map(|s| s.media_streams.iter().flatten())
            .chain(item.media_streams.iter().flatten())
            .any(matches)
    }

    /// Apply the supported Browse query to titles from the same cached library.
    pub fn filter_cached(&self, items: &mut Vec<Item>) {
        items.retain(|item| {
            (!self.unwatched || item.user_data.as_ref().and_then(|data| data.played) != Some(true))
                && self.filters.genre.as_ref().is_none_or(|genre| {
                    item.genres
                        .iter()
                        .flatten()
                        .any(|value| value.eq_ignore_ascii_case(genre))
                })
                && self
                    .filters
                    .year
                    .is_none_or(|year| item.production_year == Some(year))
                && self.initial.is_none_or(|initial| {
                    catalog_initial(item.sort_name.as_deref(), &item.name) == initial
                })
                && self.matches_file(item)
        });
        match self.sort {
            "CommunityRating" => items.sort_by(|a, b| {
                a.community_rating
                    .unwrap_or(0.)
                    .total_cmp(&b.community_rating.unwrap_or(0.))
            }),
            "DateCreated" => items.sort_by(|a, b| a.date_created.cmp(&b.date_created)),
            _ => items.sort_by_cached_key(|item| {
                item.sort_name
                    .as_deref()
                    .unwrap_or(&item.name)
                    .to_lowercase()
            }),
        }
        if self.descending {
            items.reverse();
        }
    }
    pub fn favourites() -> Self {
        Self {
            kind: "Movie,Series,Episode,Video,BoxSet,Audio,MusicAlbum,MusicArtist,MusicVideo",
            favorites: true,
            ..Default::default()
        }
    }
}

impl Server {
    pub fn similar_titles(&self, id: &str) -> Result<Vec<Item>> {
        self.similar_with_fields(
            id,
            "MediaSources,MediaStreams,DateLastMediaAdded,ProviderIds,Genres,Overview",
        )
    }

    pub(super) fn similar_with_fields(&self, id: &str, fields: &str) -> Result<Vec<Item>> {
        let page: Page = read(self.get(&["Items", id, "Similar"]).query(&[
            ("userId", self.user_id()?),
            ("limit", "24"),
            ("fields", fields),
        ]))?;
        let origin = self.identity().map(|account| account.key());
        let mut seen = HashSet::from([id.to_owned()]);
        Ok(page
            .items
            .into_iter()
            .filter(|item| {
                matches!(item.kind.as_str(), "Movie" | "Series") && seen.insert(item.id.clone())
            })
            .map(|mut item| {
                item.origin = origin.clone();
                item
            })
            .collect())
    }
    pub(super) fn user_id(&self) -> Result<&str> {
        Ok(&self
            .account
            .as_ref()
            .context("Sign in to browse Jellyfin.")?
            .user)
    }

    pub fn host(&self) -> &str {
        self.base.host_str().unwrap_or("Jellyfin")
    }

    pub fn libraries(&self) -> Result<Vec<Item>> {
        self.libraries_with_timeout(std::time::Duration::from_secs(20))
    }

    pub fn libraries_with_timeout(&self, timeout: std::time::Duration) -> Result<Vec<Item>> {
        let started = std::time::Instant::now();
        let page: Page = read(
            self.get(&["UserViews"])
                .query(&[("userId", self.user_id()?)])
                .timeout(timeout),
        )?;
        // Older vaults contain only an address and user. Use the authenticated
        // account response before linking its existing download directory.
        if let Some(account) = self.identity()
            && !download_accounts::bound(&self.config.storage.data, account)?
            && let Some(remaining) = timeout.checked_sub(started.elapsed())
            && !remaining.is_zero()
        {
            #[derive(Deserialize)]
            #[serde(rename_all = "PascalCase")]
            struct CurrentUser {
                id: String,
                server_id: String,
            }
            if let Ok(user) = read::<CurrentUser>(self.get(&["Users", "Me"]).timeout(remaining))
                && user.id == account.user
            {
                download_accounts::bind(&self.config.storage.data, account, &user.server_id)?;
            }
        }
        Ok(page
            .items
            .into_iter()
            .filter(|i| {
                matches!(
                    i.collection_type.as_deref(),
                    None | Some(
                        "movies"
                            | "tvshows"
                            | "mixed"
                            | "homevideos"
                            | "boxsets"
                            | "playlists"
                            | "music"
                            | "musicvideos"
                    )
                )
            })
            .collect())
    }

    pub fn browse_genres(&self) -> Result<Vec<String>> {
        let mut genres = std::collections::BTreeSet::new();
        let mut offset = 0;
        loop {
            let page: Page = read(self.get(&["Genres"]).query(&[
                ("userId", self.user_id()?),
                ("startIndex", &offset.to_string()),
                ("limit", "200"),
                ("sortBy", "SortName"),
            ]))?;
            let count = page.items.len();
            genres.extend(
                page.items
                    .into_iter()
                    .map(|i| i.name)
                    .filter(|name| !name.trim().is_empty()),
            );
            offset += count;
            if count == 0 || offset >= page.total_record_count {
                break;
            }
        }
        Ok(genres.into_iter().collect())
    }
    pub fn combined_shortlist(q: &CatalogQuery, servers: &[Self]) -> Result<(Page, Vec<String>)> {
        let mut titles = Vec::new();
        let mut failures = Vec::new();
        for server in servers {
            match server.filtered_catalog(q) {
                Ok(page) => titles.extend(page.items),
                Err(e) => failures.push(format!("{}: {e}", server.host())),
            }
        }
        anyhow::ensure!(
            failures.is_empty() || failures.len() < servers.len(),
            "{}",
            failures.join("; ")
        );
        titles.sort_by_cached_key(|i| i.sort_name.as_deref().unwrap_or(&i.name).to_lowercase());
        match q.sort {
            "DateCreated" => titles.sort_by(|a, b| a.date_created.cmp(&b.date_created)),
            "CommunityRating" => titles.sort_by(|a, b| {
                a.community_rating
                    .unwrap_or(0.)
                    .total_cmp(&b.community_rating.unwrap_or(0.))
            }),
            _ => {}
        }
        if q.descending {
            titles.reverse();
        }
        Ok((
            Page {
                total_record_count: titles.len(),
                items: titles,
            },
            failures,
        ))
    }

    pub fn filtered_catalog(&self, q: &CatalogQuery) -> Result<Page> {
        let later = if q.filters.watch_later {
            Some(self.watch_later()?)
        } else {
            None
        };
        let mut items = Vec::new();
        let mut start = 0;
        if !later.as_ref().is_some_and(|ids| ids.is_empty()) {
            loop {
                let mut request = self.catalog_request(q, None, start, 200)?.query(&[(
                    "fields",
                    "Overview,Genres,MediaSources,MediaStreams,ProviderIds,SortName,DateCreated",
                )]);
                if let Some(ids) = later.as_ref().filter(|set| set.len() <= 100) {
                    request = request
                        .query(&[("ids", ids.iter().cloned().collect::<Vec<_>>().join(","))]);
                }
                let page: Page = read(request)?;
                let count = page.items.len();
                anyhow::ensure!(
                    count > 0 || start >= page.total_record_count,
                    "Jellyfin returned an empty page before the end of the library."
                );
                start += count;
                items.extend(page.items.into_iter().filter(|i| {
                    q.matches_file(i) && later.as_ref().is_none_or(|ids| ids.contains(&i.id))
                }));
                if count == 0 || start >= page.total_record_count {
                    break;
                }
            }
        }
        self.identify_items(&mut items);
        Ok(Page {
            total_record_count: items.len(),
            items,
        })
    }

    pub fn catalog(
        &self,
        q: &CatalogQuery,
        search: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<Page> {
        let mut page: Page = read(self.catalog_request(q, search, offset, limit)?.query(&[(
            "fields",
            "Overview,Genres,MediaSources,ProviderIds,SortName,DateCreated",
        )]))?;
        self.identify_items(&mut page.items);
        Ok(page)
    }

    /// Read only sort labels for the alphabet rail, in exactly the order of the poster grid.
    pub fn catalog_letters(&self, q: &CatalogQuery, offset: usize) -> Result<(Vec<char>, usize)> {
        let (entries, total) = self.catalog_index(q, offset)?;
        Ok((
            entries.into_iter().map(|(_, letter)| letter).collect(),
            total,
        ))
    }

    /// Lightweight membership and alphabet index for the exact filtered query.
    pub fn catalog_index(
        &self,
        q: &CatalogQuery,
        offset: usize,
    ) -> Result<(Vec<(String, char)>, usize)> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Entry {
            id: String,
            name: String,
            sort_name: Option<String>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Entries {
            items: Vec<Entry>,
            total_record_count: usize,
        }
        let entries: Entries = read(self.catalog_request(q, None, offset, 512)?.query(&[
            ("fields", "SortName"),
            ("enableImages", "false"),
            ("enableUserData", "false"),
        ]))?;
        Ok((
            entries
                .items
                .into_iter()
                .map(|i| (i.id, catalog_initial(i.sort_name.as_deref(), &i.name)))
                .collect(),
            entries.total_record_count,
        ))
    }

    fn catalog_request(
        &self,
        q: &CatalogQuery,
        search: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<reqwest::blocking::RequestBuilder> {
        let folders = search.is_none() && q.kind == "Folder";
        let order = if q.descending {
            "Descending"
        } else {
            "Ascending"
        };
        let mut request = self.get(&["Items"]).query(&[
            ("userId", self.user_id()?),
            ("recursive", if folders { "false" } else { "true" }),
            ("limit", &limit.to_string()),
            ("startIndex", &offset.to_string()),
        ]);
        request = if folders {
            request.query(&[
                ("sortBy", format!("IsFolder,{}", q.sort)),
                ("sortOrder", format!("Ascending,{order}")),
            ])
        } else {
            request.query(&[
                (
                    "includeItemTypes",
                    if search.is_some() {
                        MOVING_PICTURES
                    } else {
                        q.kind
                    },
                ),
                ("sortBy", q.sort),
                ("sortOrder", order),
            ])
        };
        if let Some(genre) = &q.filters.genre {
            request = request.query(&[("genres", genre)]);
        }
        if let Some(year) = q.filters.year {
            request = request.query(&[("years", year)]);
        }
        if let Some(term) = search {
            request = request.query(&[("searchTerm", term)]);
        }
        if let Some(id) = &q.library {
            request = request.query(&[("parentId", id)]);
        }
        if let Some(c) = q.initial {
            request = request.query(&[("nameStartsWith", c.to_string())]);
        }
        if q.unwatched {
            request = request.query(&[("isPlayed", "false")]);
        }
        if q.favorites {
            request = request.query(&[("filters", "IsFavorite")]);
        }
        Ok(request)
    }

    pub fn home_items(
        &self,
        feed: super::federation::HomeFeed,
        cancelled: &std::sync::atomic::AtomicBool,
        sport_only: bool,
        prefs: &crate::preferences::HomePreferences,
    ) -> Result<super::federation::HomePayload> {
        use super::federation::{HomeFeed, HomePayload};
        let user = self.user_id()?;
        let query = [("userId", user), ("fields", FIELDS), ("limit", "12")];
        let request = match feed {
            HomeFeed::Resume => self.get(&["UserItems", "Resume"]).query(&query).query(&[
                ("mediaTypes", "Video"),
                ("includeItemTypes", "Movie,Episode,Video"),
            ]),
            HomeFeed::NextUp => self.get(&["Shows", "NextUp"]).query(&query),
            HomeFeed::RecentTv => self.get(&["Items"]).query(&[
                ("userId", user),
                ("recursive", "true"),
                ("includeItemTypes", "Series"),
                ("sortBy", "DateLastContentAdded,DateCreated"),
                ("sortOrder", "Descending"),
                (
                    "fields",
                    "DateLastMediaAdded,DateCreated,Genres,Overview,ProviderIds",
                ),
                ("limit", "24"),
            ]),
            HomeFeed::RecentMovies => {
                return read(self.get(&["Items", "Latest"]).query(&[
                    ("userId", user),
                    ("includeItemTypes", "Movie"),
                    ("groupItems", "false"),
                    (
                        "fields",
                        "DateCreated,Genres,People,Overview,MediaSources,MediaStreams,ProviderIds",
                    ),
                    ("limit", "24"),
                ]))
                .map(HomePayload::Items);
            }
            HomeFeed::Discovery(kind) => {
                return self
                    .discovery_items(kind, cancelled, sport_only)
                    .map(HomePayload::Items);
            }
            HomeFeed::Featured => {
                return self
                    .featured_candidates(&prefs.featured, cancelled)
                    .map(HomePayload::Items);
            }
            HomeFeed::Ranked(kind) => {
                return self
                    .recommendation_rows(kind, prefs, cancelled)
                    .map(HomePayload::Rows);
            }
        };
        Ok(HomePayload::Items(read::<Page>(request)?.items))
    }

    pub fn set_user_flag(&self, id: &str, favorite: bool, value: bool) -> Result<super::UserData> {
        let path = if favorite {
            "UserFavoriteItems"
        } else {
            "UserPlayedItems"
        };
        let method = if value {
            reqwest::Method::POST
        } else {
            reqwest::Method::DELETE
        };
        read(
            self.request(method, &[path, id])
                .query(&[("userId", self.user_id()?)]),
        )
    }

    pub fn set_personal_rating(&self, id: &str, likes: Option<bool>) -> Result<super::UserData> {
        let path = ["UserItems", id, "Rating"];
        let request = match likes {
            Some(value) => self
                .request(reqwest::Method::POST, &path)
                .query(&[("likes", value)]),
            None => self.request(reqwest::Method::DELETE, &path),
        };
        let data: super::UserData = read(request.query(&[("userId", self.user_id()?)]))?;
        anyhow::ensure!(
            data.thumb() == likes,
            "The server did not save the requested rating."
        );
        Ok(data)
    }

    pub fn series_target(&self, series: &str) -> Result<Option<Item>> {
        let user = self.user_id()?;
        let mut resume: Page = read(self.get(&["UserItems", "Resume"]).query(&[
            ("userId", user),
            ("parentId", series),
            ("includeItemTypes", "Episode"),
            ("mediaTypes", "Video"),
            ("fields", FIELDS),
            ("limit", "12"),
        ]))?;
        self.identify_items(&mut resume.items);
        let from_series = |item: &Item| item.series_id.as_deref() == Some(series);
        let resumed = continue_watching(
            resume.items.into_iter().filter(from_series).collect(),
            vec![],
        );
        if let Some(episode) = resumed.into_iter().next() {
            return Ok(Some(episode));
        }
        let mut next: Page = read(self.get(&["Shows", "NextUp"]).query(&[
            ("userId", user),
            ("seriesId", series),
            ("fields", FIELDS),
            ("limit", "1"),
        ]))?;
        self.identify_items(&mut next.items);
        Ok(
            continue_watching(vec![], next.items.into_iter().filter(from_series).collect())
                .into_iter()
                .next(),
        )
    }

    pub fn seasons(&self, series: &str) -> Result<Vec<Item>> {
        let mut page: Page = read(
            self.get(&["Shows", series, "Seasons"])
                .query(&[("userId", self.user_id()?)]),
        )?;
        self.identify_items(&mut page.items);
        Ok(page.items)
    }

    fn episode_request(
        &self,
        series: &str,
        season: Option<&str>,
    ) -> reqwest::blocking::RequestBuilder {
        let request = self.get(&["Shows", series, "Episodes"]);
        match season {
            Some(id) => request.query(&[("seasonId", id)]),
            None => request,
        }
    }

    pub fn season_episodes(&self, series: &str, season: Option<&str>) -> Result<Vec<Item>> {
        self.season_episode_items(series, season, true)
    }

    /// Read the season in the same order and with the same membership as `children`.
    pub fn season_episode_index(&self, series: &str, season: &str) -> Result<Vec<Item>> {
        self.season_episode_items(series, Some(season), false)
    }

    fn season_episode_items(
        &self,
        series: &str,
        season: Option<&str>,
        exclude_missing: bool,
    ) -> Result<Vec<Item>> {
        let user = self.user_id()?;
        let mut items = Vec::new();
        loop {
            let mut request = self.episode_request(series, season).query(&[
                ("userId", user),
                ("fields", "Overview"),
                ("startIndex", &items.len().to_string()),
                ("limit", &PAGE_SIZE.to_string()),
            ]);
            if exclude_missing {
                request = request.query(&[("isMissing", "false")]);
            }
            let page: Page = read(request)?;
            let last = page.items.is_empty();
            items.extend(page.items);
            if last || items.len() >= page.total_record_count {
                self.identify_items(&mut items);
                return Ok(items);
            }
        }
    }

    pub fn children_page(
        &self,
        parent: &Item,
        season: Option<&str>,
        offset: usize,
        target: Option<&Item>,
    ) -> Result<(Page, usize)> {
        let first = self.children(parent, season, offset)?;
        let Some(target) = target else {
            return Ok((first, offset));
        };
        let contains = |p: &Page| p.items.iter().any(|i| i.id == target.id);
        if !contains(&first) && !first.items.is_empty() {
            let mut start = offset + first.items.len();
            while start < first.total_record_count {
                let page = self.children(parent, season, start)?;
                if contains(&page) {
                    return Ok((page, start));
                }
                if page.items.is_empty() {
                    break;
                }
                start += page.items.len();
            }
        }
        Ok((first, offset))
    }

    pub fn children(&self, item: &Item, season: Option<&str>, offset: usize) -> Result<Page> {
        let fields = if item.kind == "BoxSet" {
            COLLECTION_FIELDS
        } else {
            FIELDS
        };
        let mut request = match item.kind.as_str() {
            "Series" => self.episode_request(&item.id, season),
            "Person" => self.get(&["Items"]).query(&[
                ("personIds", item.id.as_str()),
                ("recursive", "true"),
                ("includeItemTypes", "Movie,Series,Episode,MusicVideo"),
            ]),
            "MusicArtist" => self.get(&["Items"]).query(&[
                ("artistIds", item.id.as_str()),
                ("recursive", "true"),
                ("includeItemTypes", "MusicAlbum"),
                ("sortBy", "ProductionYear,SortName"),
            ]),
            "MusicAlbum" => self.get(&["Items"]).query(&[
                ("parentId", item.id.as_str()),
                ("includeItemTypes", "Audio"),
                ("sortBy", "ParentIndexNumber,IndexNumber"),
            ]),
            "Playlist" => self.get(&["Playlists", &item.id, "Items"]),
            _ => self
                .get(&["Items"])
                .query(&[("parentId", item.id.as_str()), ("sortBy", "SortName")]),
        };
        request = request.query(&[
            ("userId", self.user_id()?),
            ("fields", fields),
            ("startIndex", &offset.to_string()),
            ("limit", &PAGE_SIZE.to_string()),
        ]);
        let mut page: Page = read(request)?;
        self.identify_items(&mut page.items);
        Ok(page)
    }

    /// Fetch all collection members from this server and order them by release.
    pub fn collection_lineup(&self, collection: &Item) -> Result<Page> {
        anyhow::ensure!(
            collection.kind == "BoxSet",
            "This item is not a collection."
        );
        if let Some(origin) = collection.origin.as_deref() {
            anyhow::ensure!(
                Some(origin) == self.identity().map(|account| account.key()).as_deref(),
                "This collection belongs to another Jellyfin account."
            );
        }
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut offset = 0;
        loop {
            let page = self.children(collection, None, offset)?;
            let count = page.items.len();
            items.extend(
                page.items
                    .into_iter()
                    .filter(|item| seen.insert(item.id.clone())),
            );
            offset += count;
            if count == 0 || offset >= page.total_record_count {
                break;
            }
        }
        items.sort_by(|a, b| release_key(a).cmp(&release_key(b)));
        Ok(Page {
            total_record_count: items.len(),
            items,
        })
    }

    pub fn match_tmdb(&self, name: &str, id: u64, movie: bool) -> Result<Vec<Item>> {
        let page: Page = read(self.get(&["Items"]).query(&[
            ("userId", self.user_id()?),
            ("searchTerm", name),
            ("recursive", "true"),
            ("includeItemTypes", if movie { "Movie" } else { "Series" }),
            ("fields", "ProviderIds,Overview"),
            ("collapseBoxSetItems", "false"),
        ]))?;
        let id = id.to_string();
        Ok(page
            .items
            .into_iter()
            .filter(|i| {
                i.provider_ids
                    .iter()
                    .flatten()
                    .any(|(k, v)| k.eq_ignore_ascii_case("Tmdb") && v == &id)
            })
            .collect())
    }
    pub(super) fn search_group(
        &self,
        kinds: &str,
        term: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Page> {
        let request = if kinds == "Person" {
            self.get(&["Persons"])
        } else {
            self.get(&["Items"]).query(&[
                ("recursive", "true"),
                ("includeItemTypes", kinds),
                ("fields", FIELDS),
            ])
        };
        read(request.query(&[
            ("userId", self.user_id()?),
            ("searchTerm", term),
            ("startIndex", &offset.to_string()),
            ("limit", &limit.to_string()),
        ]))
    }

    pub fn queue(
        &self,
        query: Option<&CatalogQuery>,
        parent: Option<&Item>,
        shuffle: bool,
    ) -> Result<Vec<Item>> {
        use rand::seq::SliceRandom;
        if let Some(q) = query.filter(|q| q.filters != BrowseFilters::default()) {
            let mut items = Vec::new();
            for i in self.filtered_catalog(q)?.items {
                if i.playable() {
                    items.push(i);
                } else if matches!(i.kind.as_str(), "Series" | "MusicAlbum" | "BoxSet") {
                    items.extend(self.queue(None, Some(&i), false)?);
                }
            }
            if shuffle {
                items.shuffle(&mut rand::rng());
            }
            return Ok(items);
        }
        let mut items = Vec::new();
        let mut offset = 0;
        loop {
            let mut request = match parent {
                Some(i) if i.kind == "Playlist" => self.get(&["Playlists", &i.id, "Items"]),
                _ => {
                    let kind = match query.map(|q| q.kind) {
                        Some("Movie") => "Movie",
                        Some("Series" | "Episode") => "Episode",
                        Some("MusicAlbum" | "Audio" | "MusicArtist") => "Audio",
                        _ => "Movie,Episode,Video,MusicVideo,Audio",
                    };
                    let mut req = self.get(&["Items"]).query(&[
                        ("recursive", "true"),
                        ("includeItemTypes", kind),
                        ("collapseBoxSetItems", "false"),
                        ("sortBy", "SortName"),
                        ("sortOrder", "Ascending"),
                    ]);
                    if let Some(q) = query {
                        if let Some(id) = &q.library {
                            req = req.query(&[("parentId", id)]);
                        }
                        if q.favorites {
                            req = req.query(&[("filters", "IsFavorite")]);
                        }
                        if q.unwatched {
                            req = req.query(&[("isPlayed", "false")]);
                        }
                        if let Some(c) = q.initial {
                            req = req.query(&[("nameStartsWith", c.to_string())]);
                        }
                    }
                    if let Some(i) = parent {
                        if i.kind == "MusicArtist" {
                            req = req.query(&[("artistIds", &i.id)]);
                        } else if i.kind == "Series" {
                            req = self
                                .get(&["Shows", &i.id, "Episodes"])
                                .query(&[("isMissing", "false")]);
                        } else {
                            req = req.query(&[("parentId", &i.id)]);
                        }
                    }
                    req
                }
            };
            request = request.query(&[
                ("userId", self.user_id()?),
                ("startIndex", &offset.to_string()),
                ("limit", "200"),
            ]);
            let page: Page = read(request)?;
            let n = page.items.len();
            items.extend(page.items.into_iter().filter(Item::playable));
            offset += n;
            if n == 0 || offset >= page.total_record_count {
                break;
            }
        }
        if shuffle {
            items.shuffle(&mut rand::rng());
        }
        self.identify_items(&mut items);
        Ok(items)
    }

    pub fn instant_mix(&self, id: &str) -> Result<Vec<Item>> {
        let mut page: Page = read(
            self.get(&["Items", id, "InstantMix"])
                .query(&[("userId", self.user_id()?), ("limit", "100")]),
        )?;
        self.identify_items(&mut page.items);
        Ok(page.items.into_iter().filter(Item::playable).collect())
    }
    pub fn artwork(&self, art: &Art) -> Result<Vec<u8>> {
        let (kind, format) = match art.kind {
            ArtKind::Poster | ArtKind::LargePoster | ArtKind::Thumb => ("Primary", "jpg"),
            ArtKind::SmallBackdrop | ArtKind::Backdrop => ("Backdrop", "jpg"),
            ArtKind::Chapter(_) => ("Chapter", "jpg"),
            ArtKind::Logo => ("Logo", "png"),
        };
        let index = match art.kind {
            ArtKind::Chapter(i) => Some(i.to_string()),
            _ => None,
        };
        let mut path = vec!["Items", art.owner.as_str(), "Images", kind];
        if let Some(i) = index.as_deref() {
            path.push(i);
        }
        let response = self
            .get(&path)
            .query(&[
                ("maxWidth", art.max_width.to_string().as_str()),
                ("tag", &art.tag),
                ("format", format),
            ])
            .send()?
            .error_for_status()?;
        let mut bytes = Vec::new();
        response.take(12 * 1024 * 1024).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod advanced_view_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn saved_view_filters_require_one_matching_video_and_known_runtime() {
        let mut q = CatalogQuery {
            unwatched: true,
            descending: true,
            sort: "DateCreated",
            library: Some("films".into()),
            ..Default::default()
        };
        q.filters = BrowseFilters {
            genre: Some("Science Fiction".into()),
            year: Some(2020),
            under_minutes: Some(120),
            uhd: true,
            hdr: true,
            watch_later: false,
        };
        let reopened: CatalogQuery =
            serde_json::from_value(serde_json::to_value(&q).unwrap()).unwrap();
        assert!(q == reopened);
        let check = |runtime: Option<u64>, streams: Vec<serde_json::Value>| {
            let editions = streams
                .into_iter()
                .map(|s| json!({"MediaStreams":[s]}))
                .collect::<Vec<_>>();
            let item = serde_json::from_value(
                json!({"Id":"f","Name":"Film","RunTimeTicks":runtime,"MediaSources":editions}),
            )
            .unwrap();
            reopened.matches_file(&item)
        };
        let under = Some(119 * 600_000_000);
        let video = |width, range| json!({"Type":"Video","Width":width,"VideoRange":range});
        assert!(check(under, vec![video(3840, "HDR10")]));
        assert!(!check(
            under,
            vec![video(3840, "SDR"), video(1920, "HDR10")]
        ));
        assert!(!check(Some(120 * 600_000_000), vec![video(3840, "HDR10")]));
        assert!(!check(None, vec![video(3840, "HDR10")]));
        assert!(!check(under, vec![]));
    }
}
