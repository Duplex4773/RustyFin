use super::*;
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

const SHELF_LIMIT: usize = 24;
const MOVIE_FIELDS: &str = "MediaSources,ProviderIds";

// Filter each page before taking the shelf limit. A qualifying second edition
// may belong to a title whose default edition Jellyfin indexes as HD.
fn collect_pages(
    cancelled: &AtomicBool,
    mut page: impl FnMut(usize) -> Result<Page>,
    mut select: impl FnMut(Item) -> Result<Option<Item>>,
) -> Result<Vec<Item>> {
    let mut result = Vec::new();
    let mut offset = 0;
    loop {
        ensure!(
            !cancelled.load(Ordering::Relaxed),
            "Shelf request was superseded."
        );
        let page = page(offset)?;
        offset += page.items.len();
        let done = page.items.is_empty() || offset >= page.total_record_count;
        for item in page.items {
            ensure!(
                !cancelled.load(Ordering::Relaxed),
                "Shelf request was superseded."
            );
            if let Some(item) = select(item)? {
                result.push(item);
                if result.len() == SHELF_LIMIT {
                    return Ok(result);
                }
            }
        }
        if done {
            return Ok(result);
        }
    }
}

fn unwatched(item: &Item) -> bool {
    item.user_data
        .as_ref()
        .is_some_and(|u| u.played == Some(false) && u.played_percentage.unwrap_or_default() <= 0.)
        && item.position() == 0
}

impl Server {
    fn shelf_query(&self, kinds: &str) -> Result<RequestBuilder> {
        Ok(self.get(&["Items"]).query(&[
            ("userId", self.user_id()?),
            ("includeItemTypes", kinds),
            ("recursive", "true"),
            ("collapseBoxSetItems", "false"),
            ("enableUserData", "true"),
        ]))
    }

    pub(super) fn discovery_items(
        &self,
        kind: ShelfKind,
        cancelled: &AtomicBool,
        sport_only: bool,
    ) -> Result<Vec<Item>> {
        match kind {
            ShelfKind::BecauseYouWatched => self.because_you_watched(),
            ShelfKind::ContinueCollection => self.continue_collections(cancelled),
            ShelfKind::LiveNow => {
                let now = Utc::now();
                let result = collect_pages(
                    cancelled,
                    |offset| self.channels(false, offset),
                    |channel| {
                        let sports = channel.current_program.as_ref().and_then(|p| p.is_sports)
                            == Some(true);
                        Ok(
                            ((!sport_only || sports) && channel.live_minutes_left(now).is_some())
                                .then_some(channel),
                        )
                    },
                );
                match result {
                    Err(e)
                        if e.downcast_ref::<reqwest::Error>().and_then(|e| e.status())
                            == Some(reqwest::StatusCode::FORBIDDEN) =>
                    {
                        Ok(Vec::new())
                    }
                    other => other,
                }
            }
            ShelfKind::HdrShowcase | ShelfKind::TopUnwatched | ShelfKind::Under90 => collect_pages(
                cancelled,
                |offset| {
                    let mut req = self.shelf_query("Movie")?.query(&[
                        ("fields", MOVIE_FIELDS),
                        ("limit", "96"),
                        ("startIndex", &offset.to_string()),
                    ]);
                    if kind == ShelfKind::HdrShowcase {
                        req = req.query(&[
                            ("sortBy", "DateCreated,SortName"),
                            ("sortOrder", "Descending,Ascending"),
                        ]);
                    } else {
                        req = req.query(&[
                            ("isPlayed", "false"),
                            ("sortBy", "CommunityRating,SortName"),
                            ("sortOrder", "Descending,Ascending"),
                        ]);
                    }
                    read(req)
                },
                |mut item| {
                    let include = match kind {
                        ShelfKind::HdrShowcase => {
                            item.showcase_source = item
                                .media_sources
                                .iter()
                                .flatten()
                                .filter(|s| s.uhd_disc())
                                .max_by_key(|s| (s.bitrate, s.size))
                                .map(|s| s.id.clone());
                            item.showcase_source.is_some()
                        }
                        ShelfKind::Under90 => {
                            unwatched(&item)
                                && item
                                    .run_time_ticks
                                    .is_some_and(|t| (1..90 * 600_000_000).contains(&t))
                        }
                        _ => {
                            unwatched(&item)
                                && item.community_rating.is_some_and(|v| v > 0. && v <= 10.)
                        }
                    };
                    Ok((item.kind == "Movie" && include).then_some(item))
                },
            ),
            _ => unreachable!("core shelves use their own Jellyfin feeds"),
        }
    }

    fn because_you_watched(&self) -> Result<Vec<Item>> {
        let history: Page = read(self.shelf_query("Episode,Movie")?.query(&[
            ("isPlayed", "true"),
            ("sortBy", "DatePlayed"),
            ("sortOrder", "Descending"),
            ("limit", "1"),
        ]))?;
        let Some(seed) = history.items.first() else {
            return Ok(Vec::new());
        };
        let (id, name, kind) = if seed.kind == "Episode" {
            let Some(pair) = seed.series_id.as_deref().zip(seed.series_name.as_deref()) else {
                return Ok(Vec::new());
            };
            (pair.0, pair.1, "Series")
        } else {
            (seed.id.as_str(), seed.name.as_str(), "Movie")
        };

        let prepare = |items: Vec<Item>, reason: &str| {
            items
                .into_iter()
                .filter(|i| i.kind == kind && i.id != id && unwatched(i))
                .take(SHELF_LIMIT)
                .map(|mut i| {
                    i.shelf_context = Some(reason.to_owned());
                    i
                })
                .collect::<Vec<_>>()
        };
        if kind == "Movie" {
            #[derive(Deserialize)]
            #[serde(rename_all = "PascalCase")]
            struct Group {
                recommendation_type: String,
                baseline_item_name: Option<String>,
                items: Vec<Item>,
            }
            let groups: Vec<Group> = read(self.get(&["Movies", "Recommendations"]).query(&[
                ("userId", self.user_id()?),
                ("fields", MOVIE_FIELDS),
                ("categoryLimit", "5"),
                ("itemLimit", "24"),
            ]))?;
            for group in groups {
                if group.recommendation_type == "SimilarToRecentlyPlayed"
                    && let Some(reason) = group.baseline_item_name.filter(|s| !s.is_empty())
                {
                    let matches = prepare(group.items, &reason);
                    if !matches.is_empty() {
                        return Ok(matches);
                    }
                }
            }
        }
        Ok(prepare(self.similar_titles(id)?, name))
    }

    fn continue_collections(&self, cancelled: &AtomicBool) -> Result<Vec<Item>> {
        let mut seen = HashSet::new();
        collect_pages(
            cancelled,
            |offset| {
                read(self.shelf_query("BoxSet")?.query(&[
                    ("startIndex", offset.to_string().as_str()),
                    ("limit", "96"),
                    ("sortBy", "SortName"),
                ]))
            },
            |collection| {
                let mut offset = 0;
                let mut seen_watched = false;
                loop {
                    ensure!(
                        !cancelled.load(Ordering::Relaxed),
                        "Shelf request was superseded."
                    );
                    let page: Page = read(self.get(&["Items"]).query(&[
                        ("userId", self.user_id()?),
                        ("parentId", &collection.id),
                        ("fields", MOVIE_FIELDS),
                        ("enableUserData", "true"),
                        ("sortBy", "PremiereDate,SortName"),
                        ("sortOrder", "Ascending"),
                        ("startIndex", &offset.to_string()),
                        ("limit", "96"),
                    ]))?;
                    offset += page.items.len();
                    let done = page.items.is_empty() || offset >= page.total_record_count;
                    for mut film in page.items.into_iter().filter(|i| i.kind == "Movie") {
                        match film.user_data.as_ref().and_then(|u| u.played) {
                            Some(true) => seen_watched = true,
                            Some(false) if seen_watched => {
                                film.shelf_context = Some(collection.name);
                                return Ok(seen.insert(film.id.clone()).then_some(film));
                            }
                            _ => {}
                        }
                    }
                    if done {
                        return Ok(None);
                    }
                }
            },
        )
    }
}

impl Item {
    pub(crate) fn apply_showcase_choice(&self, choice: &mut MediaChoice) {
        if self.showcase_source.is_some() && choice.source != self.showcase_source {
            *choice = MediaChoice {
                source: self.showcase_source.clone(),
                ..MediaChoice::default()
            };
        }
    }
    pub(crate) fn live_minutes_left(&self, now: DateTime<Utc>) -> Option<i64> {
        let program = self.current_program.as_deref()?;
        let start = DateTime::parse_from_rfc3339(program.start_date.as_deref()?).ok()?;
        let end = DateTime::parse_from_rfc3339(program.end_date.as_deref()?).ok()?;
        (start <= now && end > now).then(|| ((end.timestamp() - now.timestamp() + 59) / 60).max(1))
    }
}

impl Source {
    pub(super) fn uhd_disc(&self) -> bool {
        if !self.supports_direct_play || self.id.is_empty() {
            return false;
        }
        let path = self
            .path
            .as_deref()
            .unwrap_or("")
            .replace('\\', "/")
            .to_ascii_lowercase();
        let file = path.rsplit('/').next().unwrap_or("");
        let label = format!("{} {file}", self.name.as_deref().unwrap_or("")).to_ascii_lowercase();
        let tokens: Vec<_> = label
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();
        // Check the enclosing release folder for conflicting provenance too.
        // Only the edition name or file itself can positively identify a remux.
        let parent = path.rsplit('/').nth(1).unwrap_or_default();
        if tokens
            .iter()
            .copied()
            .chain(parent.split(|c: char| !c.is_ascii_alphanumeric()))
            .any(|s| {
                matches!(
                    s,
                    "web"
                        | "webdl"
                        | "webrip"
                        | "webmux"
                        | "hdtv"
                        | "bdrip"
                        | "brrip"
                        | "x265"
                        | "x264"
                        | "encode"
                        | "encoded"
                        | "hybrid"
                        | "upscale"
                        | "upscaled"
                )
            })
        {
            return false;
        }
        let disc = [self.video_type.as_deref(), self.iso_type.as_deref()]
            .into_iter()
            .flatten()
            .any(|s| s.eq_ignore_ascii_case("bluray"))
            || path == "bdmv/index.bdmv"
            || path.ends_with("/bdmv/index.bdmv")
            || path.rsplit_once('/').is_some_and(|(dir, file)| {
                (dir == "bdmv/stream" || dir.ends_with("/bdmv/stream")) && file.ends_with(".m2ts")
            });
        let bluray = tokens.contains(&"bluray") || tokens.windows(2).any(|w| w == ["blu", "ray"]);
        let remux = tokens.contains(&"bdremux") || (bluray && tokens.contains(&"remux"));
        (disc || remux)
            && self.media_streams.iter().flatten().any(|s| {
                s.kind == "Video"
                    && !s.is_external
                    && !s.is_attached_pic
                    && s.width == Some(3840)
                    && s.bit_depth.is_none_or(|depth| depth == 10)
                    && s.dv_profile != Some(5)
                    && s.codec
                        .as_deref()
                        .is_some_and(|c| ["hevc", "h265"].iter().any(|v| c.eq_ignore_ascii_case(v)))
                    && (s.is_dolby_vision()
                        || s.range().is_some_and(|v| {
                            matches!(v.as_str(), "HDR10" | "HDR10+" | "HDR" | "PQ")
                        })
                        || s.color_transfer
                            .as_deref()
                            .is_some_and(|v| v.eq_ignore_ascii_case("smpte2084")))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc() -> Source {
        serde_json::from_value(json!({
            "Id":"disc", "SupportsDirectPlay":true, "Path":"G:/Films/Feature.2160p.BluRay.REMUX.mkv",
            "MediaStreams":[{"Type":"Video","Width":3840,"Height":1606,"Codec":"hevc","VideoRangeType":"HDR10"}]
        })).unwrap()
    }

    #[test]
    fn showcase_requires_positive_disc_evidence_and_rejects_conflicting_labels() {
        let original = disc();
        assert!(original.uhd_disc());
        for file in [
            "Feature.UHD.BDREMUX.mkv",
            "Feature.Blu-Ray.Remux.mkv",
            "F/BDMV/STREAM/00001.m2ts",
        ] {
            assert!(
                Source {
                    path: Some(file.into()),
                    ..original.clone()
                }
                .uhd_disc(),
                "{file}"
            );
        }
        for file in [
            "Feature.WEB-DL.mkv",
            "Feature.BluRay.REMUX.WEBRip.mkv",
            "Feature.BluRay.Remux.x265.mkv",
            "Feature.BluRay.mkv",
            "Feature.2160p.Remux.mkv",
            "Feature.mkv",
            "BluRay/REMUX/Feature.mkv",
            "BDMV/Feature.mkv",
        ] {
            assert!(
                !Source {
                    path: Some(file.into()),
                    ..original.clone()
                }
                .uhd_disc(),
                "{file}"
            );
        }
        let iso = Source {
            video_type: Some("Iso".into()),
            iso_type: Some("BluRay".into()),
            path: Some("movie.iso".into()),
            ..original.clone()
        };
        assert!(iso.uhd_disc());
        assert!(
            !Source {
                name: Some("WEB-DL hybrid".into()),
                ..iso
            }
            .uhd_disc()
        );
        assert!(
            !Source {
                supports_direct_play: false,
                ..original
            }
            .uhd_disc()
        );
    }

    #[test]
    fn showcase_checks_one_real_video_stream_and_pins_edition_specific_tracks() {
        let mut source = disc();
        let mut streams = source.media_streams.take().unwrap();
        let hd_hdr = Stream {
            width: Some(1920),
            ..streams[0].clone()
        };
        streams[0].video_range_type = Some("SDR".into());
        streams.push(hd_hdr);
        let cover = Stream {
            width: Some(3840),
            is_attached_pic: true,
            ..streams[1].clone()
        };
        streams.push(cover);
        source.media_streams = Some(streams);
        assert!(!source.uhd_disc());
        let mut item: Item =
            serde_json::from_value(json!({"Id":"movie","Name":"Feature"})).unwrap();
        item.showcase_source = Some("disc".into());
        let mut choice = MediaChoice {
            source: Some("web".into()),
            audio: Some(4),
            subtitle: Some(8),
        };
        item.apply_showcase_choice(&mut choice);
        assert_eq!(choice.source.as_deref(), Some("disc"));
        assert!(choice.audio.is_none() && choice.subtitle.is_none());
        choice.subtitle = Some(-1);
        item.apply_showcase_choice(&mut choice);
        assert_eq!(choice.subtitle, Some(-1));
    }
}
