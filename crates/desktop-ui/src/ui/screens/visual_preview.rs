use super::*;

fn side_width(width: f32, height: f32) -> f32 {
    if width < 1000. || height < 600. {
        return 0.;
    }
    (width * 0.36).clamp(365., 835.)
}

impl Library {
    pub(super) fn poster_gallery_available(&self, w: &Window) -> bool {
        let size = w.viewport_size();
        matches!(&self.state.screen, Screen::Library(Tab::Browse,q) if !q.favorites && matches!(q.kind, "Series"|"Movie"|"Folder"|"Video"|"Episode"|""))
            && !self.state.screen.collection_gallery()
            && side_width(size.width.into(), size.height.into()) > 0.
    }

    pub(super) fn gallery_width(&self, w: &Window) -> f32 {
        if self.prefs.appearance.poster_gallery
            && !self.filters_open
            && self.poster_gallery_available(w)
        {
            let size = w.viewport_size();
            side_width(size.width.into(), size.height.into())
        } else {
            0.
        }
    }

    pub(super) fn poster_inspector(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let shell = div()
            .w(px(self.state.wall.gallery_width))
            .flex_none()
            .pr(px(CONTENT_GUTTER))
            .pt(px(POSTER_HEADROOM))
            .pb_4()
            .flex()
            .flex_col();
        let Some(item) = self.state.wall.item(self.state.selection) else {
            return shell;
        };
        let mut actions = div().flex().items_center().flex_wrap().gap_2();
        if (item.playable() || item.kind == "Series") && self.can_play_title(item) {
            let target = item.clone();
            let play = if item.position() > 0 {
                "Resume"
            } else {
                "Play"
            };
            let button = named_pill(
                "catalog-preview-play",
                play,
                Some(PLAY),
                PillStyle::Primary,
                format!("{play} {}", item.name),
            );
            actions = actions.child(
                accessibility::focus(button, &self.preview_play_focus)
                    .on_click(cx.listener(move |s, _, w, cx| s.play_item(target.clone(), w, cx))),
            );
        }
        let target = item.clone();
        let details = named_pill(
            "catalog-preview-details",
            "Details",
            None,
            PillStyle::Glass,
            format!("Details for {}", item.name),
        );
        actions = actions.child(
            accessibility::focus(details, &self.preview_details_focus)
                .on_click(cx.listener(move |s, _, w, cx| s.open_item(target.clone(), w, cx))),
        );
        if item.playable() || item.kind == "Series" {
            actions = actions.child(self.organize_button(item, cx));
        }
        shell.child(self.visual_preview(item, actions, false, w, cx))
    }

    // Search and the gallery use identical metadata, progress and missing-art handling.
    pub(super) fn visual_preview(
        &self,
        item: &Item,
        actions: Div,
        search: bool,
        w: &Window,
        cx: &App,
    ) -> Div {
        let height = f32::from(w.viewport_size().height);
        let compact = height < 730.;
        // Reserve room for the copy, without a large flat band on tall 4K windows.
        let image_fraction = if search {
            0.6
        } else {
            (1. - 325. / (height - 150.).max(1.)).clamp(0.57, 0.78)
        };
        let portrait = item.art(ArtKind::LargePoster);
        let landscape = preview_art(item, &self.state.screen, w);
        let image = self
            .artwork
            .get(landscape.clone())
            .or_else(|| self.artwork.get(item.landscape()))
            .or_else(|| self.artwork.get(portrait.clone()))
            .or_else(|| self.artwork.get(item.art(ArtKind::Poster)));
        let sample = self
            .artwork
            .preview(landscape.as_ref())
            .or_else(|| self.artwork.preview(item.landscape().as_ref()))
            .or_else(|| self.artwork.preview(portrait.as_ref()))
            .or_else(|| self.artwork.preview(item.art(ArtKind::Poster).as_ref()));
        let hue = sample
            .map(|p| p.tint)
            .unwrap_or_else(|| self.cinema_accent());
        let base = if self.prefs.appearance.oled_surfaces {
            rgb(0)
        } else {
            rgb(0x0b0d11)
        };
        let accent = if self.prefs.appearance.artwork_accent_colours {
            hue
        } else {
            self.cinema_accent()
        };
        let wash = base.blend(Rgba { a: 0.15, ..hue });
        let mut panel = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .when(!search, |d| {
                d.rounded_xl().border_1().border_color(rgba(0xffffff24))
            })
            .bg(wash)
            .flex()
            .flex_col()
            .justify_end();
        if let Some(image) = image {
            let size = image.size(0);
            let poster = size.width < size.height;
            let picture = div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, _| {
                            let mut fit = if poster {
                                ObjectFit::Contain
                            } else {
                                ObjectFit::Cover
                            }
                            .get_bounds(bounds, size);
                            if !poster && let Some(sample) = sample {
                                // Keep the focal point above the text fade, within the original image bounds.
                                let offset =
                                    |extent: Pixels, drawn: Pixels, focus: f32, anchor: f32| {
                                        (extent * anchor - drawn * focus)
                                            .clamp((extent - drawn).min(px(0.)), px(0.))
                                    };
                                fit.origin = bounds.origin
                                    + point(
                                        offset(
                                            bounds.size.width,
                                            fit.size.width,
                                            sample.focal.x,
                                            0.5,
                                        ),
                                        offset(
                                            bounds.size.height,
                                            fit.size.height,
                                            sample.focal.y,
                                            0.4,
                                        ),
                                    );
                            }
                            let radius = if search { px(0.) } else { px(11.) };
                            let _ = w.paint_image(bounds, fit, radius.into(), image, 0, false);
                        },
                    )
                    .size_full(),
                )
                .when(!poster, |d| {
                    d.child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(Rgba { a: 0., ..wash }, 0.40),
                        linear_color_stop(wash, 1.),
                    )))
                });
            let area = div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(relative(if poster {
                    image_fraction - 0.14
                } else {
                    image_fraction
                }));
            let art = if scrolling::animations_enabled(cx) {
                picture
                    .with_animation(
                        SharedString::from(format!(
                            "visual-{}-{}",
                            item.origin.as_deref().unwrap_or(""),
                            item.id
                        )),
                        Animation::new(Duration::from_millis(160)),
                        |d, p| d.opacity(0.45 + 0.55 * p),
                    )
                    .into_any_element()
            } else {
                picture.into_any_element()
            };
            panel = panel.child(area.child(art));
        } else {
            // Keep a deliberate, still composition when the server has no usable artwork.
            let radius = if search { 0. } else { 11. };
            panel = panel.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(relative(image_fraction))
                    .overflow_hidden()
                    .child(connection::tide(false, radius))
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(Rgba { a: 0., ..wash }, 0.24),
                        linear_color_stop(wash, 1.),
                    ))),
            );
        }
        let mut copy = div()
            .w_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(if compact { 7. } else { 11. }))
            .p(px(if compact { 15. } else { 21. }))
            .bg(linear_gradient(
                180.,
                linear_color_stop(Rgba { a: 0., ..base }, 0.),
                linear_color_stop(Rgba { a: 0.99, ..base }, 0.4),
            ));
        let size = if compact {
            23.
        } else if w.viewport_size().width > px(1500.) {
            36.
        } else {
            28.
        };
        let metadata = catalog_preview::metadata(item);
        let metadata = if !compact && let Some((kind, rest)) = metadata.split_once("   ·   ") {
            copy = copy.child(self.eyebrow(kind.to_uppercase()));
            rest.to_owned()
        } else {
            metadata
        };
        copy = copy
            .child(
                title(item.name.clone(), size)
                    .line_height(px(size * 1.2))
                    .line_clamp(2)
                    .text_ellipsis(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(metadata_label(metadata, 13., BODY).min_w_0().truncate())
                    .children(self.downloaded_badge(item))
                    .children(
                        self.card_formats(item)
                            .and_then(|f| format_strip::strip(&f, true)),
                    ),
            );
        if let Some(text) = item.overview.as_deref().filter(|s| !s.trim().is_empty()) {
            copy = copy.child(
                label(text.trim().to_owned(), 14., BODY)
                    .line_height(px(20.))
                    .line_clamp(if compact { 2 } else { 4 })
                    .text_ellipsis(),
            );
        }
        if let Some(total) = item
            .run_time_ticks
            .filter(|t| item.position() > 0 && item.position() < *t)
        {
            let left = (total - item.position()).div_ceil(600_000_000);
            copy = copy.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .h(px(3.))
                            .rounded_full()
                            .bg(rgba(0xffffff30))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(relative(item.position() as f32 / total as f32))
                                    .bg(accent),
                            ),
                    )
                    .child(metadata_label(format!("{left} min left"), 12., TEXT)),
            );
        }
        panel.child(copy.child(actions))
    }
}

#[cfg(test)]
mod tests {
    use super::side_width;
    #[test]
    fn gallery_leaves_room_for_posters_and_compact_fallback() {
        assert_eq!(side_width(900., 700.), 0.);
        assert_eq!(side_width(1600., 550.), 0.);
        for width in [1024., 1536., 3072., 3840.] {
            let side = side_width(width, 840.);
            assert!((365.0..=835.0).contains(&side) && width - side > 600.);
        }
    }
}
