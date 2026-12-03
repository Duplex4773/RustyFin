use super::*;
use crate::jellyfin::offline::DownloadQuality;
use std::sync::atomic::Ordering;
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
            .filter(|quality| quality.is_available_for(&item, &choice))
            .map(|quality| {
                let size = quality
                    .estimate_bytes_with_codec(&item, source, codec)
                    .map_or_else(
                        || "Size unavailable".into(),
                        |bytes| {
                            let (value, unit) = if bytes >= 1 << 30 {
                                (bytes as f64 / (1u64 << 30) as f64, "GiB")
                            } else {
                                (bytes as f64 / (1u64 << 20) as f64, "MiB")
                            };
                            let estimated =
                                quality != DownloadQuality::Original || source.size.is_none();
                            format!("{}{value:.1} {unit}", if estimated { "~ " } else { "" })
                        },
                    );
                (quality, size)
            })
            .collect();
        let owner = cx.weak_entity();
        w.defer(cx, move |w, cx| {
            if w.has_active_dialog(cx) {
                return;
            }
            w.open_dialog(cx, move |dialog, _, _| {
                let mut choices = div().flex().flex_col().gap_2();
                for (index, (quality, size)) in qualities.iter().enumerate() {
                    let (quality, target, choice, owner) = (*quality, item.clone(), choice.clone(), owner.clone());
                    let name = if quality == DownloadQuality::Original {
                        format!("{} · {size}", quality.label())
                    } else {
                        format!("{} · {} · {size}", quality.label(), codec.label())
                    };
                    choices = choices.child(
                        pill(("download-quality", index), name, None, false)
                            .on_click(move |_, w, cx| {
                                w.close_dialog(cx);
                                let _ = owner.update(cx, |s, cx| s.enqueue_download(target.clone(), choice.clone(), quality, codec, w, cx));
                            })
                    );
                }
                dialog.centered().bg(rgb(SURFACE)).title("Download quality")
                    .child(label(item.name.clone(), 15., TEXT))
                    .child(choices)
                    .child(label("1080p and 720p use a Jellyfin conversion. Paused conversions restart when resumed.", 13., MUTED))
            });
        });
    }

    pub(super) fn download_view(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div()
            .id("download-list")
            .track_scroll(&self.state.scroll)
            .size_full()
            .overflow_y_scroll()
            .py_5()
            .px(px(CONTENT_GUTTER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(
                        self.history.back.last().is_some_and(|entry| {
                            matches!(entry.screen, Screen::Settings(SettingsPage::Overview))
                        }),
                        |d| {
                            d.child(
                                glyph_button("Back to settings", BACK)
                                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                            )
                        },
                    )
                    .child(page_heading("Downloads", 26.)),
            );
        if !self.downloads.notice.is_empty() {
            body = body.child(label(self.downloads.notice.clone(), 14., TEXT).py_3());
        }
        if let Some(profile) = &self.downloads.profile {
            let mut any = false;
            for (i, d) in self.downloads.records.iter().enumerate() {
                if d.removed(profile) {
                    continue;
                }
                any = true;
                let active = self
                    .downloads
                    .active
                    .as_ref()
                    .filter(|(id, _)| *id == d.storage_key());
                let ready = d.ready(profile);
                let paused = d.paused(profile);
                let available = d.destination_available(profile);
                let status = if !available {
                    "Download folder unavailable".into()
                } else if ready {
                    format!("Available offline · {}", d.format)
                } else if let Some((_, transfer)) = active {
                    let done = transfer.received.load(Ordering::Relaxed);
                    let total = transfer.total.load(Ordering::Relaxed);
                    if total > 0 {
                        format!(
                            "{:.1}% · {} MiB",
                            100. * done as f64 / total as f64,
                            done / 1_048_576
                        )
                    } else {
                        format!("Downloaded {} MiB", done / 1_048_576)
                    }
                } else if paused {
                    "Paused".into()
                } else {
                    "Queued".into()
                };
                let mut row = div()
                    .mt_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(SURFACE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(
                        Some(d.dir(profile).join("cover.jpg")).filter(|p| p.is_file()),
                        |d, path| {
                            d.child(
                                img(path)
                                    .w(px(54.))
                                    .h(px(68.))
                                    .rounded_md()
                                    .object_fit(ObjectFit::Cover),
                            )
                        },
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(title(d.item.name.clone(), 16.).truncate())
                                    .when_some(d.transcode_codec(), |row, codec| {
                                        row.child(label(
                                            format!("{} · {}", d.quality.label(), codec.label()),
                                            13.,
                                            MUTED,
                                        ))
                                    })
                                    .when(d.quality == DownloadQuality::Original, |row| {
                                        row.children(super::format_strip::strip(
                                            &crate::jellyfin::formats::Formats::from_streams(
                                                d.source
                                                    .media_streams
                                                    .as_deref()
                                                    .unwrap_or_default(),
                                                d.item.kind == "Audio",
                                            ),
                                            true,
                                        ))
                                    }),
                            )
                            .child(label(status, 13., MUTED)),
                    );
                let target = d.clone();
                if ready {
                    row = row.child(
                        pill(("offline-play", i), "Play", Some(PLAY), true).on_click(
                            cx.listener(move |s, _, w, cx| s.play_download(target.clone(), w, cx)),
                        ),
                    );
                } else if available {
                    row = row.child(
                        pill(
                            ("download-pause", i),
                            if paused { "Resume" } else { "Pause" },
                            None,
                            false,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.toggle_download(&target, !paused, w, cx)
                        })),
                    );
                }
                if ready && (d.item.series_id.is_some() || d.item.album_id.is_some()) {
                    let group = d.clone();
                    row = row.child(
                        pill(
                            ("play-local-group", i),
                            if group.item.album_id.is_some() {
                                "Play album"
                            } else {
                                "Play series"
                            },
                            None,
                            false,
                        )
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.queue_offline_group(&group, w, cx)),
                        ),
                    );
                }
                if ready
                    && !self.is_offline(Some(&d.item))
                    && self.prefs.video.transcoding.above_display
                    && d.item.kind != "Audio"
                {
                    let target = d.clone();
                    row = row.child(
                        pill(("stream-download", i), "Stream from Jellyfin", None, false).on_click(
                            cx.listener(move |s, _, w, cx| {
                                s.stream_download(target.clone(), w, cx)
                            }),
                        ),
                    );
                }
                if d.automatic() {
                    let target = d.clone();
                    row = row.child(
                        pill(
                            ("pin-download", i),
                            if d.pinned() { "Unpin" } else { "Keep offline" },
                            None,
                            d.pinned(),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.set_download_pinned(target.clone(), w, cx)
                        })),
                    );
                }
                if active.is_none() {
                    let target = d.clone();
                    row = row.child(
                        pill(("remove-local", i), "Remove download", None, false).on_click(
                            cx.listener(move |_, _, w, cx| {
                                let target = target.clone();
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
                            }),
                        ),
                    );
                }
                body = body.child(row);
            }
            if !any {
                body = body.child(self.empty("Choose Download on a title to watch it offline."));
            }
        }
        div().flex_1().min_w_0().min_h_0().child(body)
    }
}
