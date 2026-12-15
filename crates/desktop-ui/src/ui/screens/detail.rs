use super::*;

pub(super) fn detail_tool(item: &Item, name: &'static str, glyph: &'static str) -> Stateful<Div> {
    if matches!(item.kind.as_str(), "Movie" | "Series") {
        pill(name, name, Some(glyph), false)
    } else {
        glyph_button(name, glyph)
    }
}

fn feedback_icon(
    name: &'static str,
    glyph: &'static str,
    selected: bool,
    hint: &'static str,
    focus: &FocusHandle,
) -> Stateful<Div> {
    let button = artwork_control(icon_button_surface(name, icon(glyph, 17.)))
        .track_focus(focus)
        .tab_stop(true)
        .when(selected, |b| {
            b.bg(rgb(TEXT))
                .text_color(rgb(BG))
                .hover(|b| b.bg(rgb(0xe9ecf1)))
        })
        .focus(|b| {
            b.border_2()
                .border_color(rgb(if selected { MUTED } else { FOCUS }))
        })
        .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx));
    accessibility::switch(button, name.into(), selected, Some(focus.clone()))
}

pub(super) fn episode_timing(ep: &Item) -> (Option<String>, Option<f32>) {
    let Some(duration) = ep.run_time_ticks.filter(|n| *n > 0) else {
        return (None, None);
    };
    let position = ep.position().min(duration);
    if position == 0 {
        (
            Some(format!("{} min", duration.div_ceil(600_000_000))),
            None,
        )
    } else {
        (
            Some(format!(
                "{} min left",
                (duration - position).div_ceil(600_000_000)
            )),
            Some(position as f32 / duration as f32),
        )
    }
}

struct Synopsis<'a> {
    text: &'a str,
    width: Pixels,
    font_size: f32,
    line_height: Pixels,
    preview_lines: usize,
    expanded_height: Pixels,
}

fn detail_copy_scrim(reading_edge: f32, width: f32) -> Div {
    let extent = reading_edge + (width * 0.22).clamp(160., 420.);
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(extent))
        .bg(linear_gradient(
            90.,
            linear_color_stop(rgba(0x000000bf), reading_edge / extent),
            linear_color_stop(transparent_black(), 1.),
        ))
}

impl Synopsis<'_> {
    fn needs_disclosure(&self, w: &Window) -> bool {
        let runs = [TextRun {
            len: self.text.len(),
            font: font(UI_FONT),
            color: rgb(BODY).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        w.text_system()
            .shape_text(
                self.text.to_owned().into(),
                w.rem_size() * (self.font_size / 16.),
                &runs,
                Some(self.width),
                Some(self.preview_lines + 1),
            )
            .map_or(true, |lines| {
                lines
                    .iter()
                    .map(|line| line.wrap_boundaries().len() + 1)
                    .sum::<usize>()
                    > self.preview_lines
            })
    }
}

impl Library {
    fn detail_feedback(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let current = item.user_data.as_ref().and_then(|d| d.thumb());
        let favourite = item.user_data.as_ref().and_then(|d| d.is_favorite) == Some(true);
        let [up, down, heart] = &self.feedback_focus;
        let mut group = div().flex_none().flex().items_center().gap_2();
        for (likes, name, glyph, focus) in [
            (true, "Thumbs up", "\u{e8e1}", up),
            (false, "Thumbs down", "\u{e8e0}", down),
        ] {
            let selected = current == Some(likes);
            let hint = if selected { "Clear your rating" } else { name };
            group = group.child(
                feedback_icon(name, glyph, selected, hint, focus)
                    .on_click(cx.listener(move |s, _, w, cx| s.toggle_thumb(likes, w, cx))),
            );
        }
        group.child(
            feedback_icon(
                "Favourite",
                if favourite { "\u{eb52}" } else { "\u{eb51}" },
                favourite,
                if favourite {
                    "Remove from favourites"
                } else {
                    "Add to favourites"
                },
                heart,
            )
            .on_click(cx.listener(|s, _, w, cx| s.toggle_flag(true, w, cx))),
        )
    }

    fn detail_actions_row(
        &self,
        item: &Item,
        primary: Option<Stateful<Div>>,
        tools: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.state.detail_panel == Some(DetailPanel::More);
        let scroll = &self.state.detail_actions_scroll;
        let overflow = scroll.max_offset().x > px(0.5);
        let more = named_pill(
            "detail-more",
            if open { "Less" } else { "More" },
            Some(if open { "\u{e711}" } else { MORE }),
            PillStyle::Glass,
            if open {
                "Hide more actions"
            } else {
                "Show more actions"
            },
        )
        .w(px(86.))
        .flex_none()
        .track_focus(&self.more_focus)
        .aria_expanded(open)
        .on_click(cx.listener(|s, _, w, cx| s.toggle_detail_panel(DetailPanel::More, w, cx)));
        let rail = div()
            .id("detail-action-rail")
            .track_scroll(scroll)
            .min_w_0()
            .flex_1()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .flex()
            .items_center()
            .h(px(42.))
            .gap_2()
            .when(open, |row| {
                row.children(
                    self.secondary_actions(item, cx)
                        .into_iter()
                        .enumerate()
                        .map(|(index, button)| {
                            let button = button.when_some(
                                self.state.detail_extra_focus.get(index),
                                |b, (focus, _)| b.track_focus(focus),
                            );
                            reveal_panel(
                                div().flex_none().child(button),
                                ("detail-inline-action", index),
                                point(px(-18.), px(0.)),
                                cx,
                            )
                        }),
                )
            })
            .child(tools);
        let measured = scroll.clone();
        div()
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .gap_2()
            .children(primary.map(|button| button.flex_none()))
            .child(more)
            .child(rail)
            .when(overflow, |row| {
                row.child(
                    div().flex().flex_none().gap_1().children(
                        [
                            ("Scroll title actions left", PREV, 1.),
                            ("Scroll title actions right", NEXT, -1.),
                        ]
                        .into_iter()
                        .map(|(name, glyph, direction)| {
                            let scroll = scroll.clone();
                            glyph_button(name, glyph)
                                .size(px(28.))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    let offset = scroll.offset();
                                    let step = (scroll.bounds().size.width * 0.7).max(px(64.));
                                    scroll.set_offset(point(
                                        (offset.x + step * direction)
                                            .clamp(-scroll.max_offset().x, px(0.)),
                                        offset.y,
                                    ));
                                    cx.notify();
                                }))
                        }),
                    ),
                )
            })
            .child(
                canvas(
                    move |_, w, _| {
                        if (measured.max_offset().x > px(0.5)) != overflow {
                            w.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size(px(0.)),
            )
    }

    fn synopsis_layout<'a>(&self, item: &'a Item, w: &Window) -> Option<Synopsis<'a>> {
        let text = item.overview.as_deref()?.trim();
        if text.is_empty() {
            return None;
        }
        let width = f32::from(w.viewport_size().width);
        let height = (f32::from(w.viewport_size().height) * 0.54).clamp(280., 760.);
        let has_backdrop =
            self.theme_backdrop().is_some() || self.artwork.detail_has_backdrop(item, w);
        let compact = !has_backdrop || height < 340.;
        let poster_width = if has_backdrop
            && self
                .state
                .catalog_cover
                .as_ref()
                .is_some_and(|cover| cover.keep_poster)
        {
            (height * 0.32).clamp(78., 174.)
        } else if has_backdrop {
            0.
        } else {
            104.
        };
        Some(Synopsis {
            text,
            width: px((width * 0.60)
                .clamp(480., 870.)
                .min((width - 2. * CONTENT_GUTTER - poster_width - 16.).max(80.))),
            font_size: if compact { 14. } else { 16. },
            line_height: px(if compact { 20. } else { 24. }),
            preview_lines: if compact { 4 } else { 5 },
            expanded_height: px((height * 0.35).clamp(114., 220.)),
        })
    }

    fn detail_synopsis(&self, synopsis: Synopsis<'_>, w: &Window, cx: &mut Context<Self>) -> Div {
        let disclose = synopsis.needs_disclosure(w);
        let expanded = disclose && self.state.synopsis_expanded;
        let text = label(synopsis.text.to_owned(), synopsis.font_size, BODY)
            .line_height(synopsis.line_height)
            .when(!expanded, |text| {
                text.line_clamp(synopsis.preview_lines).text_ellipsis()
            });
        div()
            .w(synopsis.width)
            .max_w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(if expanded {
                div()
                    .id("expanded-synopsis")
                    .w_full()
                    .max_h(synopsis.expanded_height)
                    .overflow_y_scroll()
                    .child(text)
                    .into_any_element()
            } else {
                text.into_any_element()
            })
            .when(disclose, |copy| {
                copy.child(
                    pill(
                        "detail-synopsis",
                        if expanded { "Read less" } else { "Read more" },
                        None,
                        PillStyle::Glass,
                    )
                    .h(px(25.))
                    .px_2()
                    .track_focus(&self.synopsis_focus)
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.state.synopsis_expanded = !s.state.synopsis_expanded;
                        s.synopsis_focus.focus(w, cx);
                        cx.notify();
                    })),
                )
            })
    }

    pub(super) fn cinematic_header(&self, item: &Item, w: &Window, cx: &mut Context<Self>) -> Div {
        let viewport_width = w.viewport_size().width;
        let nav = NavSize::for_width(viewport_width);
        let width = f32::from(viewport_width);
        let height = (f32::from(w.viewport_size().height) * 0.54).clamp(280., 760.);
        let has_backdrop =
            self.theme_backdrop().is_some() || self.artwork.detail_has_backdrop(item, w);
        let inset = CONTENT_GUTTER;
        let compact = !has_backdrop || height < 340.;
        let is_series = item.kind == "Series";
        let target = self.state.series_target.as_ref();
        let mut meta = Vec::new();
        if let Some(year) = item.production_year {
            meta.push(year.to_string());
        }
        if let Some(rating) = &item.official_rating {
            meta.push(rating.clone());
        }
        if let Some(genres) = &item.genres {
            meta.extend(genres.iter().take(2).cloned());
        }
        if is_series {
            let seasons = self
                .state
                .seasons
                .iter()
                .filter(|s| s.index_number != Some(0))
                .count();
            if seasons > 0 {
                meta.push(format!(
                    "{seasons} season{}",
                    if seasons == 1 { "" } else { "s" }
                ));
            }
        } else if let Some(ticks) = item.run_time_ticks.filter(|t| *t > 0) {
            meta.push(format!("{} min", ticks.div_ceil(600_000_000)));
        }
        let mut scores = score_badges(item.into(), self.imdb_score()).peekable();
        let metadata = (!meta.is_empty() || scores.peek().is_some()).then(|| {
            div()
                .max_w_full()
                .flex()
                .items_center()
                .gap_2()
                .when(!meta.is_empty(), |d| {
                    d.child(
                        metadata_label(meta.join("   ·   "), 14., BODY)
                            .min_w_0()
                            .truncate(),
                    )
                })
                .children(scores)
        });

        let mut primary = None;
        let mut actions = div().flex_none().flex().items_center().gap_2();
        let mut episode_context = None;
        if let Some(ep) = target.filter(|_| is_series) {
            let (time, progress) = episode_timing(ep);
            let episode_title = self.episode_display_name(ep);
            let caption = episode_heading(ep, episode_title);
            let play_label = episode_button_text(ep);
            let button = named_pill(
                "resume-series",
                play_label.clone(),
                Some(PLAY),
                PillStyle::Primary,
                format!("{play_label}, {caption}"),
            );
            episode_context = Some(
                div()
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.eyebrow(if ep.position() > 0 {
                        "CONTINUE WATCHING"
                    } else {
                        "NEXT EPISODE"
                    }))
                    .child(
                        title(caption, if compact { 18. } else { 22. })
                            .line_clamp(2)
                            .text_ellipsis(),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(progress, |row, fraction| {
                                row.child(
                                    div()
                                        .w(px((width * 0.15).clamp(80., 200.)))
                                        .h(px(4.))
                                        .rounded_full()
                                        .bg(rgba(0xffffff55))
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(fraction))
                                                .rounded_full()
                                                .bg(self.cinema_accent()),
                                        ),
                                )
                            })
                            .children(time.map(|time| metadata_label(time, 13., BODY)))
                            .children(
                                self.formats
                                    .for_item(ep)
                                    .and_then(|formats| format_strip::strip(&formats, false)),
                            ),
                    ),
            );
            let ep = ep.clone();
            primary = Some(
                button
                    .h(px(42.))
                    .px_5()
                    .when(
                        self.keyboard
                            && self.focus.is_focused(w)
                            && self.state.series_focus == SeriesFocus::Hero,
                        |b| b.border_2().border_color(rgb(MUTED)),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.play_item(ep.clone(), w, cx))),
            );
        } else if is_series && self.state.series_target_error {
            actions = actions
                .child(
                    label("Next Up unavailable", 14., MUTED)
                        .relative()
                        .children(accessibility::status("Next Up unavailable")),
                )
                .child(
                    pill("retry-next-up", "Retry Next Up", Some(REFRESH), false)
                        .on_click(cx.listener(|s, _, w, cx| s.load_series_target(false, w, cx))),
                );
        } else if !is_series {
            primary = Some(
                self.play_button(item, cx)
                    .when(self.keyboard && self.focus.is_focused(w), |b| {
                        b.border_2().border_color(rgb(MUTED))
                    }),
            );
            let sources = item.media_sources.as_deref().unwrap_or_default();
            let selected = item.detail_source(self.state.choice.source.as_deref());
            if sources.len() > 1 {
                let name = selected
                    .map(|s| s.name())
                    .unwrap_or_else(|| "Choose edition".into());
                let button = div()
                    .id("edition-picker")
                    .track_focus(&self.edition_focus)
                    .tab_stop(true)
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(34.))
                    .px_3()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(ACTIVE)))
                    .focus(|d| d.border_2().border_color(rgb(TEXT)))
                    .max_w(px((width * 0.23).clamp(130., 280.)))
                    .min_w_0()
                    .child(label(name.clone(), 13., TEXT).min_w_0().truncate())
                    .bg(rgb(SURFACE))
                    .child(icon("\u{e70d}", 11.).text_color(rgb(MUTED)));
                actions = actions.child(tip(button, format!("Choose edition · {name}")).on_click(
                    cx.listener(|s, _, w, cx| s.toggle_detail_panel(DetailPanel::Editions, w, cx)),
                ));
            }
            episode_context = format_strip::strip(
                &item.file_formats(self.state.choice.source.as_deref()),
                false,
            );
        }
        if !self.is_offline(Some(item)) {
            actions = actions.child(self.detail_feedback(item, cx));
        }
        let wordmark_width = (width * 0.4).clamp(210., 470.);
        let poster_width = (height * 0.32).clamp(78., 174.);
        let catalog_poster = self
            .state
            .catalog_cover
            .as_ref()
            .filter(|cover| has_backdrop && cover.keep_poster)
            .and_then(|_| self.detail_catalog_poster(item, poster_width));
        let synopsis = self.synopsis_layout(item, w);
        let reading_width = synopsis
            .as_ref()
            .map_or(px(wordmark_width * 1.65), |synopsis| {
                synopsis.width.max(px(wordmark_width * 1.65))
            });
        let copy = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(if compact { 8. } else { 12. }))
            .child(self.wordmark(
                item,
                wordmark_width,
                if has_backdrop {
                    (height * 0.22).clamp(50., 145.)
                } else {
                    64.
                },
            ))
            .children(metadata)
            .children(self.downloaded_badge(item))
            .children(synopsis.map(|synopsis| self.detail_synopsis(synopsis, w, cx)))
            .children(episode_context)
            .child(self.detail_actions_row(item, primary, actions, cx));
        let copy = self.settle_cover_copy(copy, w);
        let back = glyph_button("Back", BACK)
            .size(px(36.))
            .rounded_full()
            .bg(rgba(GLASS_WHITE_SOFT))
            .border_1()
            .border_color(rgba(GLASS_EDGE))
            .hover(|d| d.bg(rgba(GLASS_FILL)))
            .on_click(cx.listener(|s, _, w, cx| s.back(w, cx)));
        let finish = self
            .artwork
            .glass
            .hero_finish(self.prefs.home.featured.background);
        let hero = div().relative().w_full().bg(rgb(ARTWORK_HERO_BG));
        let hero = if has_backdrop {
            let copy_left = inset + catalog_poster.as_ref().map_or(0., |_| poster_width + 16.);
            let reading_edge = (copy_left + f32::from(reading_width)).min(width);
            hero.min_h(px(height + nav.height()))
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(
                    self.settle_cover_artwork(
                        div()
                            .absolute()
                            .inset_0()
                            .child(self.marquee_backdrop(
                                item,
                                w,
                                size(px(width), px(height + nav.height())),
                                cx,
                            ))
                            .children(self.theme_backdrop().map(|image| {
                                img(image)
                                    .absolute()
                                    .inset_0()
                                    .size_full()
                                    .object_fit(ObjectFit::Cover)
                            })),
                        w,
                    ),
                )
                .child(finish)
                .child(detail_copy_scrim(reading_edge, width))
                .child(
                    div()
                        .relative()
                        .pt(px(nav.height() + nav.top_inset() + 24.))
                        .px(px(inset))
                        .child(back),
                )
                .child(div().flex_1().min_h(px(12.)))
                .child(
                    div()
                        .relative()
                        .px(px(inset))
                        .pb(px(if compact { 16. } else { 26. }))
                        .flex()
                        .items_end()
                        .gap_4()
                        .children(catalog_poster)
                        .child(copy),
                )
        } else {
            hero.child(finish)
                .pt(px(nav.height() + nav.top_inset() + 24.))
                .px(px(inset))
                .pb_4()
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .child(back)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_4()
                        .children(
                            self.detail_catalog_poster(item, 104.)
                                .or_else(|| {
                                    self.artwork.get(item.art(ArtKind::Poster)).map(|poster| {
                                        div().flex_none().child(
                                            img(poster)
                                                .w(px(104.))
                                                .h(px(156.))
                                                .rounded_md()
                                                .object_fit(ObjectFit::Cover),
                                        )
                                    })
                                })
                                .or_else(|| {
                                    (matches!(item.kind.as_str(), "Series" | "Movie" | "BoxSet")
                                        && item
                                            .art(ArtKind::Poster)
                                            .as_ref()
                                            .is_none_or(|k| self.artwork.failed(k)))
                                    .then(|| {
                                        catalog_poster::title_cover(item, 104., 156.)
                                            .w(px(104.))
                                            .flex_none()
                                    })
                                }),
                        )
                        .child(copy),
                )
        };
        let mut head = div().child(
            div()
                .id("detail-hero-bounds")
                .track_scroll(&self.state.detail_hero)
                .child(hero),
        );
        match self.state.detail_panel {
            Some(DetailPanel::Editions) => {
                head = head.child(reveal_panel(
                    div()
                        .track_focus(&self.detail_panel_focus)
                        .tab_stop(false)
                        .child(self.edition_choices(item, cx).px(px(inset)).py_3()),
                    "detail-editions-reveal",
                    point(px(0.), px(-4.)),
                    cx,
                ))
            }
            Some(DetailPanel::More) | None => {}
        }
        head
    }

    fn toggle_detail_panel(&mut self, panel: DetailPanel, w: &mut Window, cx: &mut Context<Self>) {
        self.state.detail_panel = (self.state.detail_panel != Some(panel)).then_some(panel);
        self.state.info_open = false;
        self.state.detail_extra_focus.clear();
        self.state
            .detail_actions_scroll
            .set_offset(Point::default());
        if self.state.detail_panel == Some(DetailPanel::More) {
            if let Screen::Detail(item, _) = &self.state.screen {
                let count = self.secondary_actions(item, cx).len();
                self.state.detail_extra_focus = (0..count)
                    .map(|index| {
                        let focus = cx.focus_handle();
                        let reveal = cx.on_focus(&focus, w, move |s, _, cx| {
                            s.state.detail_actions_scroll.scroll_to_item(index);
                            cx.notify();
                        });
                        (focus, reveal)
                    })
                    .collect();
            }
            self.more_focus.focus(w, cx);
        } else if self.state.detail_panel.is_some() {
            let view = cx.weak_entity();
            w.on_next_frame(move |w, cx| {
                let _ = view.update(cx, |s, cx| {
                    if s.state.detail_panel == Some(panel) {
                        s.detail_current_focus.focus(w, cx);
                        cx.notify();
                    }
                });
            });
        } else {
            self.detail_launcher(panel).focus(w, cx);
        }
        cx.notify();
    }

    pub(in crate::ui) fn detail_launcher(&self, panel: DetailPanel) -> &FocusHandle {
        match panel {
            DetailPanel::More => &self.more_focus,
            DetailPanel::Editions => &self.edition_focus,
        }
    }

    pub(in crate::ui) fn detail_action_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Screen::Detail(item, _) = &self.state.screen else {
            return false;
        };
        if !matches!(item.kind.as_str(), "Movie" | "Series") || self.state.editor.is_some() {
            return false;
        }
        // Keep server pagination for long seasons. A single page of episodes
        // (or a film without a result page) can still span several screens.
        if matches!(key, "pageup" | "pagedown")
            && !self.state.info_open
            && self.state.detail_panel.is_none()
            && self.state.organizer.is_none()
            && self
                .state
                .page
                .as_ref()
                .is_none_or(|page| page.total_record_count <= self.state.screen.page_size())
        {
            let scroll = &self.state.scroll;
            let nav = NavSize::for_width(w.viewport_size().width);
            let step = (scroll.bounds().size.height - px(nav.clearance() + 24.)).max(px(0.));
            let offset = scroll.offset();
            let delta = if key == "pagedown" { -step } else { step };
            let y = (offset.y + delta).clamp(-scroll.max_offset().y, px(0.));
            self.state.wheel_motion = None;
            scroll.set_offset(point(offset.x, y));
            return true;
        }
        if let Some(panel) = self.state.detail_panel {
            if matches!(key, "left" | "right" | "up" | "down") {
                if matches!(key, "left" | "up") {
                    w.focus_prev(cx);
                } else {
                    w.focus_next(cx);
                }
                let inside = match panel {
                    DetailPanel::More => {
                        self.more_focus.is_focused(w)
                            || self
                                .state
                                .detail_extra_focus
                                .iter()
                                .any(|(focus, _)| focus.is_focused(w))
                    }
                    DetailPanel::Editions => self.detail_panel_focus.contains_focused(w, cx),
                };
                if !inside {
                    self.state.detail_panel = None;
                    self.state.detail_extra_focus.clear();
                    self.detail_launcher(panel).focus(w, cx);
                }
                return true;
            }
            return key == "enter" && self.focus.is_focused(w);
        }
        if self.state.info_open
            || self.state.series_focus != SeriesFocus::Hero
            || !matches!(key, "left" | "right")
        {
            return false;
        }
        let editions =
            item.kind == "Movie" && item.media_sources.as_ref().is_some_and(|v| v.len() > 1);
        let order: Vec<_> = std::iter::once(&self.focus)
            .chain(std::iter::once(&self.more_focus))
            .chain(editions.then_some(&self.edition_focus))
            .chain(&self.feedback_focus)
            .chain(
                self.synopsis_layout(item, w)
                    .is_some_and(|synopsis| synopsis.needs_disclosure(w))
                    .then_some(&self.synopsis_focus),
            )
            .collect();
        let Some(index) = order.iter().position(|f| f.is_focused(w)) else {
            return false;
        };
        let next = if key == "right" {
            (index + 1).min(order.len() - 1)
        } else {
            index.saturating_sub(1)
        };
        order[next].focus(w, cx);
        self.keyboard = true;
        true
    }

    pub(in crate::ui) fn select_season(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Screen::Detail(_, season) = &mut self.state.screen else {
            return;
        };
        if season.as_deref() != Some(id) {
            self.state.next_episode_page = None;
            *season = Some(id.to_owned());
            self.state.offset = 0;
            self.state.selection = 0;
            self.state.page = None;
            self.state.hovered_episode = None;
            self.load(w, cx);
        }
    }

    pub(in crate::ui) fn series_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Screen::Detail(item, season) = &self.state.screen else {
            return false;
        };
        if item.kind != "Series" || self.state.detail_panel.is_some() || self.state.editor.is_some()
        {
            return false;
        }
        match (self.state.series_focus, key) {
            (SeriesFocus::Hero, "enter") => {
                if let Some(ep) = self.state.series_target.clone() {
                    self.play_item(ep, w, cx);
                }
            }
            (SeriesFocus::Hero, "down") if !self.state.seasons.is_empty() => {
                self.state.series_focus = SeriesFocus::Seasons;
                self.state.reveal_row(0, w);
            }
            (SeriesFocus::Seasons, "up") | (SeriesFocus::Episodes, "up")
                if self.state.series_focus == SeriesFocus::Seasons || self.state.selection == 0 =>
            {
                self.state.series_focus = if self.state.series_focus == SeriesFocus::Episodes
                    && !self.state.seasons.is_empty()
                {
                    SeriesFocus::Seasons
                } else {
                    SeriesFocus::Hero
                };
                if self.state.series_focus == SeriesFocus::Hero {
                    self.state.scroll.set_offset(point(px(0.), px(0.)));
                } else {
                    self.state.reveal_row(0, w);
                }
            }
            (SeriesFocus::Seasons, "left" | "right") => {
                if let Some(i) = self
                    .state
                    .seasons
                    .iter()
                    .position(|s| Some(&s.id) == season.as_ref())
                {
                    let next = if key == "left" {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(self.state.seasons.len() - 1)
                    };
                    let id = self.state.seasons[next].id.clone();
                    self.select_season(&id, w, cx);
                }
            }
            (SeriesFocus::Hero | SeriesFocus::Seasons, "down")
            | (SeriesFocus::Seasons, "enter") => {
                if self
                    .state
                    .page
                    .as_ref()
                    .is_some_and(|p| !p.items.is_empty())
                {
                    self.state.series_focus = SeriesFocus::Episodes;
                    self.state.reveal_row(self.state.selection + 1, w);
                }
            }
            (SeriesFocus::Hero, "up" | "left" | "right") => {}
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::episode_timing;
    use crate::jellyfin::Item;

    #[test]
    fn episode_card_uses_the_saved_position_and_handles_missing_runtime() {
        let mut ep: Item = serde_json::from_value(serde_json::json!({
            "Id":"e", "Name":"Episode", "RunTimeTicks": 3_600_000_000_u64,
            "UserData":{"PlaybackPositionTicks":900_000_000}
        }))
        .unwrap();
        assert_eq!(episode_timing(&ep), (Some("5 min left".into()), Some(0.25)));
        ep.run_time_ticks = Some(1);
        assert_eq!(episode_timing(&ep), (Some("0 min left".into()), Some(1.)));
        ep.user_data = None;
        assert_eq!(episode_timing(&ep), (Some("1 min".into()), None));
        ep.run_time_ticks = None;
        assert_eq!(episode_timing(&ep), (None, None));
    }
}
