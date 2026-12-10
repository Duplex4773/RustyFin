//! Ready downloads grouped for the library independently of transfer activity.
use crate::jellyfin::{Item, offline::Download};
use std::collections::{BTreeMap, HashSet};

pub struct DownloadGroup<'a> {
    pub title: Item,
    pub copies: Vec<&'a Download>,
}

impl DownloadGroup<'_> {
    pub fn is_movie(&self) -> bool {
        self.title.kind == "Movie"
    }

    pub fn is_show(&self) -> bool {
        matches!(self.title.kind.as_str(), "Series" | "Episode")
    }

    /// Multiple editions of an episode count as one title.
    pub fn title_count(&self) -> usize {
        self.copies
            .iter()
            .map(|download| download.item.id.as_str())
            .collect::<HashSet<_>>()
            .len()
    }
}

/// Pass only confirmed complete copies, using a worker's latest file scan if applicable.
pub fn group_ready_downloads<'a>(
    ready: impl IntoIterator<Item = &'a Download>,
) -> Vec<DownloadGroup<'a>> {
    let mut groups = BTreeMap::new();
    for download in ready {
        let item = &download.item;
        let (id, kind) = item
            .series_id
            .as_deref()
            .map_or((item.id.as_str(), item.kind.as_str()), |id| (id, "Series"));
        let key = (item.origin.as_deref(), id, kind);
        let group = groups.entry(key).or_insert_with(|| DownloadGroup {
            title: if item.series_id.is_some() {
                let mut series: Item = serde_json::from_value(serde_json::json!({
                    "Id": id,
                    "Name": item.series_name.as_deref().unwrap_or(&item.name),
                    "Type": "Series",
                    "ImageTags": item.series_primary_image_tag.as_ref().map(|tag| {
                        serde_json::json!({ "Primary": tag })
                    }),
                }))
                .expect("a saved episode can identify its series");
                series.origin.clone_from(&item.origin);
                series
            } else {
                item.clone()
            },
            copies: Vec::new(),
        });
        group.copies.push(download);
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by_cached_key(|group| group.title.name.to_lowercase());
    for group in &mut groups {
        group.copies.sort_by_key(|&download| {
            let item = &download.item;
            (
                item.parent_index_number.unwrap_or(u32::MAX),
                item.index_number.unwrap_or(u32::MAX),
                item.id.as_str(),
                !matches!(
                    download.quality,
                    crate::jellyfin::offline::DownloadQuality::Original
                ),
                download.queued,
            )
        });
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(id: &str, origin: &str, number: u32, queued: u64) -> Download {
        let mut download: Download = serde_json::from_value(serde_json::json!({
            "item": {
                "Id": id, "Name": id, "Type": "Episode", "SeriesId": "series",
                "SeriesName": "Series", "ParentIndexNumber": 1, "IndexNumber": number
            },
            "source": {"Id": "source"}, "format": "mkv", "queued": queued
        }))
        .unwrap();
        download.item.origin = Some(origin.into());
        download
    }

    #[test]
    fn groups_keep_owners_separate_and_count_episodes_once() {
        let records = [
            episode("second", "west", 2, 1),
            episode("first", "west", 1, 3),
            episode("second", "east", 2, 2),
            episode("first", "west", 1, 4),
        ];
        let groups = group_ready_downloads(&records);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].title.origin.as_deref(), Some("east"));
        assert_eq!(groups[0].title_count(), 1);
        let west = &groups[1];
        assert_eq!(west.title.origin.as_deref(), Some("west"));
        assert_eq!(west.title.id, "series");
        assert!(west.is_show());
        assert_eq!(west.title_count(), 2);
        assert_eq!(
            west.copies
                .iter()
                .map(|copy| copy.item.id.as_str())
                .collect::<Vec<_>>(),
            ["first", "first", "second"]
        );
    }
}
