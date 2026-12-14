use super::*;
use crate::jellyfin::offline::{Download, DownloadQuality};
use crate::ui::downloads::DownloadFile;
use std::{path::Path, rc::Rc, sync::Arc};

fn download_size(bytes: Option<u64>, estimated: bool) -> String {
    let Some(bytes) = bytes else {
        return "Size unavailable".into();
    };
    let (value, unit) = if bytes >= 1 << 30 {
        (bytes as f64 / (1u64 << 30) as f64, "GiB")
    } else {
        (bytes as f64 / (1u64 << 20) as f64, "MiB")
    };
    format!("{}{value:.1} {unit}", if estimated { "~ " } else { "" })
}

impl Library {
    pub(super) fn open_download_quality(
        &mut self,
        item: Item,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choice = self.state.choice.clone();
        let codec = self.prefs.download_transcode_codec;
        if item.kind == "Audio" || !self.owns_download_scope(&item) {
            self.enqueue_download(item, choice, DownloadQuality::Original, codec, w, cx);
            return;
        }
        let Some(source) = item.detail_source(choice.source.as_deref()) else {
            self.message = "The selected edition is unavailable.".into();
            cx.notify();
            return;
        };
        let qualities: Vec<_> = DownloadQuality::ALL
            .into_iter()
            .filter(|quality| quality.is_available_for_codec(&item, &choice, codec))
            .map(|quality| {
                let size = download_size(
                    quality.estimate_bytes_with_codec(&item, source, codec),
                    quality != DownloadQuality::Original
                        || source.size.is_none_or(|size| size == 0),
                );
                (quality, size)
            })
            .collect();
        if qualities.is_empty() {
            self.message = "There is no downloadable copy of the selected edition.".into();
            cx.notify();
            return;
        }
        self.show_download_quality(
            item.name.clone(),
            qualities,
            codec,
            w,
            cx,
            move |s, quality, w, cx| {
                s.enqueue_download(item.clone(), choice.clone(), quality, codec, w, cx);
            },
        );
    }

    pub(super) fn open_series_download_quality(
        &mut self,
        series: Item,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if !self.owns_download_scope(&series) {
            self.message = "Switch to this title’s Jellyfin profile to download it.".into();
            cx.notify();
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        let cancel = self.downloads.cancel.clone();
        let plan_title = series.clone();
        let codec = self.prefs.download_transcode_codec;
        self.retryable_work(
            w,
            cx,
            move || {
                rustyfin_core::downloads::SeriesDownloadPlan::prepare(&server, &plan_title, &cancel)
            },
            move |s, plan, w, cx| {
                let count = plan.episode_count();
                let summary = format!(
                    "{} · {count} {}",
                    series.name,
                    if count == 1 { "episode" } else { "episodes" }
                );
                let choices = plan
                    .quality_estimates(codec)
                    .into_iter()
                    .map(|(quality, estimate)| (quality, download_size(estimate, true)))
                    .collect();
                let plan = Arc::new(plan);
                s.show_download_quality(
                    summary,
                    choices,
                    codec,
                    w,
                    cx,
                    move |s, quality, w, cx| {
                        s.enqueue_series_download(&series, plan.clone(), quality, codec, w, cx);
                    },
                );
                Ok(())
            },
        );
    }

    fn show_download_quality(
        &self,
        summary: String,
        qualities: Vec<(DownloadQuality, String)>,
        codec: crate::jellyfin::TranscodeCodec,
        w: &mut Window,
        cx: &mut Context<Self>,
        select: impl Fn(&mut Self, DownloadQuality, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let owner = cx.weak_entity();
        let select = Rc::new(select);
        w.defer(cx, move |w, cx| {
            if w.has_active_dialog(cx) {
                return;
            }
            w.open_dialog(cx, move |dialog, _, _| {
                let mut choices = div().flex().flex_col().gap_2();
                for (index, (quality, size)) in qualities.iter().enumerate() {
                    let (quality, owner, select) = (*quality, owner.clone(), select.clone());
                    let subtitle = if quality == DownloadQuality::Original {
                        size.clone()
                    } else {
                        format!("{} · {size}", codec.label())
                    };
                    choices = choices.child(
                        pill(("download-quality", index), format!("{} · {subtitle}", quality.label()), None, false)
                            .on_click(move |_, w, cx| {
                                w.close_dialog(cx);
                                let _ = owner.update(cx, |s, cx| select(s, quality, w, cx));
                            })
                    );
                }
                dialog.centered().bg(rgb(SURFACE)).title("Download quality")
                    .child(label(summary.clone(), 15., TEXT))
                    .child(choices)
                    .child(label("Original keeps the source video and audio. Other options use Jellyfin conversion and save stereo AAC when audio is present.", 13., MUTED))
            });
        });
    }

    fn offline_spotlight(&self, download: &Download, w: &Window, cx: &mut Context<Self>) -> Div {
        let item = &download.item;
        let compact = w.viewport_size().height < px(760.);
        let (time, fraction) = detail::episode_timing(item);
        let accent = self.cinema_accent();
        let backdrop = self.artwork.get(item.landscape());
        let poster = if backdrop.is_none() {
            self.downloads.cover(item).map(Path::to_path_buf)
        } else {
            None
        };
        let target = download.clone();
        let name = download_name(download, true);
        let resume = resume_at(item);
        let action = named_pill(
            "continue-offline",
            resume.clone(),
            Some(PLAY),
            PillStyle::Primary,
            format!("{resume}, {name}"),
        )
        .on_click(cx.listener(move |s, _, w, cx| s.play_download(target.clone(), w, cx)));
        let details = if item.kind == "Episode" && item.series_name.is_some() {
            download_name(download, false)
        } else {
            download_quality(download)
        };
        let progress = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(action)
            .children(time.map(|value| metadata_label(value, 13., TEXT)))
            .when_some(fraction, |d, f| {
                d.child(
                    div()
                        .rounded_full()
                        .w(px(90.))
                        .h(px(4.))
                        .bg(rgba(0xffffff40))
                        .child(div().h_full().w(relative(f)).rounded_full().bg(accent)),
                )
            });
        let heading = item.series_name.as_ref().unwrap_or(&item.name);
        let copy = div()
            .flex_1()
            .min_w_0()
            .max_w(relative(if compact { 0.85 } else { 0.66 }))
            .flex()
            .flex_col()
            .gap(px(if compact { 4. } else { 8. }))
            .child(self.eyebrow("CONTINUE OFFLINE"))
            .child(
                title(heading.clone(), if compact { 19. } else { 28. })
                    .line_height(px(if compact { 24. } else { 33. }))
                    .line_clamp(2)
                    .text_ellipsis(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(metadata_label(details, 14., TEXT).min_w_0().truncate())
                    .children(self.saved_format(download)),
            )
            .child(progress);
        div()
            .relative()
            .flex_none()
            .mx(px(CONTENT_GUTTER))
            .mb_3()
            .rounded(px(14.))
            .bg(linear_gradient(
                110.,
                linear_color_stop(rgb(0x0b0d12), 0.),
                linear_color_stop(rgb(BG).blend(Rgba { a: 0.24, ..accent }), 1.),
            ))
            .border_1()
            .border_color(rgba(GLASS_EDGE))
            .children(backdrop.map(series::saved_backdrop))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_5()
                    .py(px(if compact { 12. } else { 22. }))
                    .when_some(poster, |d, cover| {
                        d.child(
                            img(cover)
                                .w(px(if compact { 72. } else { 98. }))
                                .h(px(if compact { 108. } else { 147. }))
                                .rounded(px(7.))
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .child(copy),
            )
    }

    pub(super) fn saved_format(&self, download: &Download) -> Option<Div> {
        if !self.prefs.appearance.show_technical_badges {
            return None;
        }
        format_strip::strip(&crate::ui::downloads::copy_formats(download), true)
    }

    pub(super) fn download_view(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let mut toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .bg(rgba(0x06080cb0))
            .rounded_full()
            .p_1()
            .border_1()
            .border_color(rgba(REST_EDGE));
        for (index, (category, name)) in DownloadCategory::ALL.into_iter().enumerate() {
            toolbar = toolbar.child(
                pill(
                    ("download-category", index),
                    name,
                    None,
                    self.state.download_category == category,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.state.download_category != category {
                        s.state.download_category = category;
                        s.state.selection = 0;
                        s.state.wall = Default::default();
                        s.load_wall(w, cx);
                        cx.notify();
                    }
                })),
            );
        }
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px(px(CONTENT_GUTTER))
                    .py_4()
                    .child(page_heading("Downloaded library", 26.))
                    .when(
                        self.state.wall.pages.total != Some(0)
                            || self.state.download_category != DownloadCategory::All,
                        |d| d.child(toolbar),
                    ),
            )
            .when_some(
                self.state.wall.offline_resume.as_ref().filter(|download| {
                    self.owns_download_scope(&download.item)
                        && matches!(
                            self.downloads.file(&download.storage_key()),
                            Some(DownloadFile::Complete(_))
                        )
                }),
                |d, download| d.child(self.offline_spotlight(download, w, cx)),
            )
            .when_some(
                self.state.wall.pages.total.filter(|&count| count > 0),
                |d, count| {
                    d.child(
                        div()
                            .px(px(CONTENT_GUTTER))
                            .pb_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(ruled_heading("Ready to watch", 18.).flex_1())
                            .child(metadata_label(
                                {
                                    let files = self.state.wall.ready_files;
                                    format!(
                                        "{count} {}  ·  {files} {}",
                                        if count == 1 { "title" } else { "titles" },
                                        if files == 1 { "file" } else { "files" }
                                    )
                                },
                                13.,
                                BODY,
                            )),
                    )
                },
            )
            .child(if self.state.wall.pages.total == Some(0) {
                div().px(px(CONTENT_GUTTER)).child(self.empty_downloads(cx))
            } else {
                self.catalog_wall(&CatalogQuery::default(), w, cx)
            })
    }

    fn empty_downloads(&self, cx: &Context<Self>) -> Div {
        let (heading, kind) = match self.state.download_category {
            DownloadCategory::All => ("No downloads for this profile", None),
            DownloadCategory::Movies => ("No downloaded movies yet", Some("Movie")),
            DownloadCategory::Series => ("No downloaded shows yet", Some("Series")),
        };
        let mut actions = div();
        if self.is_offline(None) {
            let (message, retry) = if self.offline.sign_in_required {
                (
                    "Sign in again or choose another server to download titles.",
                    "Sign in again",
                )
            } else {
                (
                    "You’re offline. Reconnect or choose another server to download titles.",
                    "Reconnect",
                )
            };
            actions = actions
                .child(
                    pill("retry-downloads", retry, Some(REFRESH), true)
                        .on_click(cx.listener(|s, _, w, cx| s.retry_offline_connection(w, cx))),
                )
                .child(switch_server_action(cx));
            return empty_scene(heading, message, actions);
        }
        let mut found = false;
        for (format, caption) in [("Movie", "Browse movies"), ("Series", "Browse shows")] {
            if kind.is_some_and(|k| k != format) {
                continue;
            }
            if let Some(lib) = self
                .libraries
                .iter()
                .find(|lib| lib.catalog_kind() == Some(format))
            {
                let query = CatalogQuery {
                    kind: format,
                    library: Some(lib.id.clone()),
                    ..Default::default()
                };
                actions = actions.child(pill(caption, caption, None, !found).on_click(
                    cx.listener(move |s, _, w, cx| {
                        s.navigate(Screen::Library(Tab::Browse, query.clone()), w, cx)
                    }),
                ));
                found = true;
            }
        }
        if !found {
            actions = actions.child(discover_action(cx));
        }
        empty_scene(
            heading,
            "Choose Download on a movie or episode. Finished downloads appear here, even when you’re offline.",
            actions,
        )
    }

    pub(super) fn downloaded_title(&self, title_item: &Item, cx: &mut Context<Self>) -> Div {
        let mut copies: Vec<_> = self
            .downloads
            .records
            .iter()
            .filter(|d| {
                d.belongs_to(title_item)
                    && matches!(
                        self.downloads.file(&d.storage_key()),
                        Some(DownloadFile::Complete(_))
                    )
            })
            .collect();
        copies.sort_by_key(|d| (d.item.parent_index_number, d.item.index_number, d.queued));
        let poster = self
            .artwork
            .get(title_item.art(ArtKind::Poster))
            .map(img)
            .or_else(|| {
                self.downloads
                    .cover(title_item)
                    .map(Path::to_path_buf)
                    .map(img)
            });
        let heading = div()
            .flex()
            .items_center()
            .gap_4()
            .when_some(poster, |d, poster| {
                d.child(
                    poster
                        .w(px(80.))
                        .h(px(120.))
                        .object_fit(ObjectFit::Cover)
                        .rounded_lg(),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .child(page_heading(title_item.name.clone(), 30.))
                    .children(self.downloaded_badge(title_item))
                    .when_some(title_item.overview.as_ref(), |d, overview| {
                        d.child(label(overview.clone(), 15., BODY).pt_2().max_w(px(720.)))
                    }),
            );
        let mut body = div()
            .id("downloaded-title")
            .track_scroll(&self.state.scroll)
            .size_full()
            .overflow_y_scroll()
            .px(px(CONTENT_GUTTER))
            .py_5()
            .child(
                glyph_button("Back to downloaded library", BACK)
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            )
            .child(heading.mt_4().mb_4());
        if copies.is_empty() {
            return div().flex_1().min_w_0().min_h_0().child(
                body.child(self.empty("This title has no playable downloads on this device.")),
            );
        }
        if title_item.kind == "Series" || copies[0].item.album_id.is_some() {
            let first = copies[0].clone();
            let play_group = if title_item.kind == "Series" {
                "Play series"
            } else {
                "Play album"
            };
            body = body.child(
                pill("play-downloaded-group", play_group, Some(PLAY), true)
                    .on_click(cx.listener(move |s, _, w, cx| s.queue_offline_group(&first, w, cx))),
            );
        }
        for d in copies {
            let key = d.storage_key();
            let name = download_name(d, false);
            let spec = download_quality(d);
            let target = d.clone();
            let resume = self
                .downloads
                .profile
                .as_ref()
                .and_then(|profile| d.item_with_progress(profile).ok())
                .is_some_and(|item| item.position() > 0);
            let mut row = div()
                .mt_2()
                .p_3()
                .rounded_lg()
                .bg(rgb(SURFACE))
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.))
                        .child(label(name, 16., TEXT).font_weight(FontWeight::SEMIBOLD))
                        .child(metadata_label(spec, 13., MUTED)),
                )
                .child(
                    pill(
                        (ElementId::from("offline-play"), key.clone()),
                        if resume { "Resume" } else { "Play" },
                        Some(PLAY),
                        true,
                    )
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.play_download(target.clone(), w, cx)),
                    ),
                );
            if d.automatic() {
                let target = d.clone();
                row =
                    row.child(
                        pill(
                            (ElementId::from("pin-download"), key),
                            if d.pinned() { "Unpin" } else { "Keep offline" },
                            None,
                            d.pinned(),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.set_download_pinned(target.clone(), w, cx)
                        })),
                    );
            }
            if !self.is_offline(Some(&d.item))
                && self.prefs.video.transcoding.above_display
                && d.item.kind != "Audio"
            {
                let target = d.clone();
                row = row.child(
                    pill(
                        (ElementId::from("stream-download"), d.storage_key()),
                        "Stream from Jellyfin",
                        None,
                        false,
                    )
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.stream_download(target.clone(), w, cx)),
                    ),
                );
            }
            body = body.child(row.child(remove_download_button(d, cx.weak_entity())));
        }
        div().flex_1().min_w_0().min_h_0().child(body)
    }
}

pub(super) fn download_name(d: &Download, include_series: bool) -> String {
    let item = &d.item;
    let name = match (item.parent_index_number, item.index_number) {
        (Some(s), Some(e)) => format!("S{s} E{e} · {}", item.name),
        _ => item.name.clone(),
    };
    if include_series && let Some(series) = &item.series_name {
        format!("{series} · {name}")
    } else {
        name
    }
}

pub(super) fn download_quality(d: &Download) -> String {
    d.transcode_codec().map_or_else(
        || format!("{} · {}", d.quality.label(), d.format),
        |codec| format!("{} · {}", d.quality.label(), codec.label()),
    )
}

pub(super) fn remove_download_button(d: &Download, owner: WeakEntity<Library>) -> Stateful<Div> {
    let target = d.clone();
    pill((ElementId::from("remove-local"), d.storage_key()), "Remove download", None, false).on_click(
        move |_, w, cx| {
            let target = target.clone();
            let _ = owner.update(cx, |s, cx| {
                s.downloads.set_activity_open(false);
                cx.notify();
                confirm_destructive(
                    "Remove this download?".into(),
                    format!(
                        "Remove the local copy of “{}” and any partial data. The title stays in your Jellyfin library.",
                        target.item.name
                    ),
                    "Remove download",
                    w,
                    cx,
                    move |s, w, cx| s.remove_download(target.clone(), w, cx),
                );
            });
        },
    )
}
