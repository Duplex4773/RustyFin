use super::*;
use crate::{jellyfin::offline::Download, ui::downloads::DownloadFile};
use gpui_component::{Selectable, popover::Popover};
use std::sync::atomic::Ordering;

use super::library_media::{download_name, download_quality};

#[derive(IntoElement)]
struct DownloadTrigger(Stateful<Div>);

impl Selectable for DownloadTrigger {
    fn selected(self, selected: bool) -> Self {
        Self(self.0.when(selected, |button| button.bg(rgb(SELECTED))))
    }

    fn is_selected(&self) -> bool {
        false
    }
}

impl RenderOnce for DownloadTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.0
    }
}

fn eta(remaining: u64, rate_mb: f64) -> String {
    if !rate_mb.is_finite() || rate_mb <= 0. || remaining == 0 {
        return String::new();
    }
    let seconds = (remaining as f64 / 1_000_000. / rate_mb).ceil() as u64;
    if seconds < 60 {
        format!(" · {seconds}s left")
    } else if seconds < 3600 {
        format!(" · {} min left", seconds.div_ceil(60))
    } else {
        format!(" · {}h {}m left", seconds / 3600, seconds / 60 % 60)
    }
}

fn megabytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1_000_000_000.)
    } else {
        format!("{:.1} MB", bytes as f64 / 1_000_000.)
    }
}

impl Library {
    pub(super) fn download_activity_trigger(
        &self,
        trigger: Stateful<Div>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let owner = cx.weak_entity();
        let content_owner = owner.clone();
        Popover::new("download-activity")
            .anchor(Anchor::TopRight)
            .offset(px(12.))
            .bg(rgb(SURFACE))
            .open(self.downloads.activity_open)
            .on_open_change(move |open, _, cx| {
                let _ = owner.update(cx, |s, cx| {
                    s.downloads.set_activity_open(*open);
                    if *open {
                        s.popup_menu = None;
                    }
                    cx.notify();
                });
            })
            .trigger(DownloadTrigger(trigger))
            .content(move |_, w, cx| {
                let Some(view) = content_owner.upgrade() else {
                    return div();
                };
                view.read(cx).download_activity(w, &content_owner)
            })
    }

    fn download_activity(&self, w: &Window, owner: &WeakEntity<Library>) -> Div {
        let mut transfers = Vec::new();
        let mut waiting = Vec::new();
        let mut completed = Vec::new();
        for d in &self.downloads.records {
            let key = d.storage_key();
            if self
                .downloads
                .active
                .as_ref()
                .is_some_and(|(id, _)| id == &key)
            {
                if self.is_offline(None) {
                    waiting.push(self.transfer_row(d, None, owner));
                } else {
                    transfers.push(self.transfer_row(d, None, owner));
                }
                continue;
            }
            match self.downloads.file(&key) {
                Some(DownloadFile::Complete(bytes)) => {
                    if !self.downloads.activity_cleared(&key, d) {
                        completed.push(self.completed_download(d, bytes, owner));
                    }
                }
                Some(file) => waiting.push(self.transfer_row(d, Some(file), owner)),
                None => {}
            }
        }
        completed.reverse();
        let close = owner.clone();
        let clear_owner = owner.clone();
        let library_owner = owner.clone();
        let empty = transfers.is_empty() && waiting.is_empty() && completed.is_empty();
        let mut list = div()
            .id("download-activity-list")
            .max_h((w.viewport_size().height - px(208.)).clamp(px(100.), px(440.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .when(!transfers.is_empty(), |d| {
                d.child(self.eyebrow("DOWNLOADING")).children(transfers)
            });
        if !waiting.is_empty() {
            list = list
                .child(self.eyebrow(format!("WAITING · {}", waiting.len())))
                .children(waiting);
        }
        if !completed.is_empty() {
            list = list
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(self.eyebrow(format!("COMPLETED · {}", completed.len())))
                        .child(
                            pill("clear-download-activity", "Clear history", None, false)
                                .h(px(28.))
                                .on_click(move |_, _, cx| {
                                    let _ = clear_owner
                                        .update(cx, |s, cx| s.clear_completed_activity(cx));
                                }),
                        ),
                )
                .child(
                    label("Clearing history keeps your downloaded files.", 12., BODY).flex_none(),
                )
                .children(completed);
        }
        div()
            .w(px(402.).min((w.viewport_size().width - px(48.)).max(px(230.))))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(page_heading("Downloads", 20.))
                    .child(
                        glyph_button("Close download activity", "\u{e711}").on_click(
                            move |_, _, cx| {
                                let _ = close.update(cx, |s, cx| {
                                    s.downloads.set_activity_open(false);
                                    cx.notify();
                                });
                            },
                        ),
                    ),
            )
            .when(!self.downloads.notice.is_empty(), |d| {
                d.child(label(self.downloads.notice.clone(), 13., BODY).line_clamp(3))
            })
            .when(empty, |d| {
                d.child(label("No recent download activity.", 14., MUTED).py_2())
            })
            .when(!empty, |d| d.child(list))
            .child(
                div()
                    .border_t_1()
                    .border_color(rgba(REST_EDGE))
                    .pt_3()
                    .child(
                        pill(
                            "open-downloaded-library",
                            "Open downloaded library",
                            None,
                            false,
                        )
                        .on_click(move |_, w, cx| {
                            let _ = library_owner
                                .update(cx, |s, cx| s.navigate(Screen::Downloads, w, cx));
                        }),
                    ),
            )
    }

    fn activity_title(&self, d: &Download) -> Div {
        let item = &d.item;
        let art = self
            .artwork
            .get(item.landscape())
            .map(img)
            .or_else(|| self.downloads.cover(item).map(|p| img(p.to_path_buf())));
        let name = item.series_name.as_ref().unwrap_or(&item.name);
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .flex_1()
            .when_some(art, |d, image| {
                d.child(
                    image
                        .flex_none()
                        .w(px(70.))
                        .h(px(46.))
                        .object_fit(ObjectFit::Cover)
                        .rounded_md(),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(3.))
                    .child(
                        label(name.clone(), 14., TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .max_w_full()
                            .truncate(),
                    )
                    .when(item.series_name.is_some(), |row| {
                        row.child(
                            metadata_label(download_name(d, false), 12., BODY)
                                .max_w_full()
                                .truncate(),
                        )
                    })
                    .children(self.saved_format(d)),
            )
    }

    fn transfer_row(
        &self,
        d: &Download,
        file: Option<DownloadFile>,
        owner: &WeakEntity<Library>,
    ) -> Div {
        let transfer = file
            .is_none()
            .then(|| self.downloads.active.as_ref().map(|(_, t)| t))
            .flatten();
        let mut fraction = None;
        let status = if self.is_offline(None) && matches!(file, None | Some(DownloadFile::Queued)) {
            "Waiting for connection".into()
        } else if let Some(t) = transfer {
            let received = t.received.load(Ordering::Relaxed);
            let total = t.total.load(Ordering::Relaxed);
            if received == 0 {
                "Preparing download…".into()
            } else if total == 0 {
                format!(
                    "{} · {:.1} MB/s",
                    megabytes(received),
                    self.downloads.rate_mb()
                )
            } else {
                let progress = (received as f64 / total as f64).min(1.);
                fraction = Some(progress);
                if received >= total {
                    format!("Finishing · {}", megabytes(total))
                } else {
                    format!(
                        "{:.1}% · {} / {} · {:.1} MB/s{}",
                        progress * 100.,
                        megabytes(received),
                        megabytes(total),
                        self.downloads.rate_mb(),
                        eta(total - received, self.downloads.rate_mb())
                    )
                }
            }
        } else {
            match file {
                Some(DownloadFile::Paused) => "Paused",
                Some(DownloadFile::FolderUnavailable) => "Download folder unavailable",
                Some(DownloadFile::Incomplete) => "Incomplete file",
                _ => "Queued",
            }
            .into()
        };
        let mut row = div()
            .flex_none()
            .rounded_lg()
            .bg(rgb(ACTIVE))
            .p_3()
            .child(div().flex().child(self.activity_title(d)))
            .child(label(status, 12., BODY).mt_1())
            .when_some(fraction, |d, fraction| {
                d.child(
                    div()
                        .mt_2()
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgba(GLASS_FILL))
                        .child(
                            div()
                                .h_full()
                                .w(relative(fraction as f32))
                                .rounded_full()
                                .bg(self.cinema_accent()),
                        ),
                )
            });
        let mut actions = div().flex().flex_wrap().items_center().gap_2().mt_2();
        let identity = (d.storage_key(), d.queued);
        if file.is_some() && self.downloads.cancel_confirmation.as_ref() == Some(&identity) {
            let (cancel_view, keep_view, target) = (owner.clone(), owner.clone(), d.clone());
            return row.child(
                actions
                    .child(label("Cancel this download?", 12., BODY))
                    .child(
                        pill(
                            (
                                ElementId::from("cancel-transfer-confirm"),
                                identity.0.clone(),
                            ),
                            "Yes, cancel",
                            None,
                            false,
                        )
                        .h(px(28.))
                        .on_click(move |_, w, cx| {
                            let _ = cancel_view.update(cx, |s, cx| {
                                s.confirm_transfer_cancellation(target.clone(), w, cx)
                            });
                        }),
                    )
                    .child(
                        pill(
                            (ElementId::from("cancel-transfer-keep"), identity.0),
                            "Keep download",
                            None,
                            false,
                        )
                        .h(px(28.))
                        .on_click(move |_, _, cx| {
                            let _ = keep_view.update(cx, |s, cx| {
                                s.downloads.cancel_confirmation = None;
                                cx.notify();
                            });
                        }),
                    ),
            );
        }
        let paused = file == Some(DownloadFile::Paused);
        if file.is_none() || matches!(file, Some(DownloadFile::Queued | DownloadFile::Paused)) {
            let target = d.clone();
            let view = owner.clone();
            actions = actions.child(
                pill(
                    (ElementId::from("pause-transfer"), d.storage_key()),
                    if paused { "Resume" } else { "Pause" },
                    None,
                    false,
                )
                .h(px(28.))
                .on_click(move |_, w, cx| {
                    let _ = view.update(cx, |s, cx| s.toggle_download(&target, !paused, w, cx));
                }),
            );
        }
        if file.is_some() {
            let view = owner.clone();
            actions = actions.child(
                pill(
                    (ElementId::from("cancel-transfer"), identity.0.clone()),
                    "Cancel download",
                    None,
                    false,
                )
                .h(px(28.))
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |s, cx| {
                        s.downloads.cancel_confirmation = Some(identity.clone());
                        cx.notify();
                    });
                }),
            );
        }
        row = row.child(actions);
        row
    }

    fn completed_download(&self, d: &Download, bytes: u64, owner: &WeakEntity<Library>) -> Div {
        let target = d.clone();
        let view = owner.clone();
        div()
            .flex_none()
            .rounded_lg()
            .p_2()
            .bg(rgb(ACTIVE))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().flex().child(self.activity_title(d)))
                    .child(label(
                        format!("{} · {}", download_quality(d), megabytes(bytes)),
                        12.,
                        MUTED,
                    )),
            )
            .child(
                pill(
                    (ElementId::from("play-completed-download"), d.storage_key()),
                    "Play",
                    Some(PLAY),
                    false,
                )
                .h(px(28.))
                .on_click(move |_, w, cx| {
                    let _ = view.update(cx, |s, cx| {
                        s.downloads.set_activity_open(false);
                        s.play_download(target.clone(), w, cx);
                    });
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::eta;
    #[test]
    fn transfer_estimates_require_measured_throughput() {
        assert_eq!(eta(1_000_000, 0.), "");
        assert_eq!(eta(1_000_000, f64::NAN), "");
        assert_eq!(eta(0, 1.), "");
        assert_eq!(eta(30_000_000, 2.), " · 15s left");
        assert_eq!(eta(61_000_000, 1.), " · 2 min left");
    }
}
