use super::*;

fn wash_start(shelves: &[Shelf], row: usize) -> f32 {
    let Some(visible) = shelves.get(..=row) else {
        return 1.;
    };
    if visible
        .iter()
        .any(|shelf| shelf.kind == ShelfKind::RecentMovies)
    {
        return 1.;
    }
    match (visible[0].kind, row) {
        (_, 0) => 0.,
        (ShelfKind::Continue, _) => 0.64,
        _ => 0.90,
    }
}

pub(super) fn marquee_size(w: &Window) -> Size<Pixels> {
    let width = w.viewport_size().width;
    // Keep a complete Continue Watching row reachable even on shorter windows.
    let viewport = w.viewport_size().height;
    let shelf = home::ShelfLayout::new(ShelfKind::Continue, f32::from(width) - 2. * CONTENT_GUTTER);
    let allowance = shelf.width * 9. / 16. + CARD_CAPTION_HEIGHT + 100.;
    let height = (viewport * HOME_HERO_FRACTION)
        .min(viewport - px(allowance))
        .max(px(NavSize::for_width(width).clearance() + 224.));
    size(width, height)
}

pub(in crate::ui) fn illustrated_pager(w: &Window, count: usize) -> bool {
    count > 1 && w.viewport_size().width >= px(940.) && marquee_size(w).height >= px(398.)
}

pub(in crate::ui) fn marquee_art(item: &Item, w: &Window) -> Option<crate::jellyfin::Art> {
    let mut art = background(item)?;
    let banner = marquee_size(w);
    let physical_width = f32::from(banner.width.min(banner.height * 2.95)) * w.scale_factor();
    art.max_width = if physical_width > 2560. {
        3840
    } else if physical_width > 1440. {
        2560
    } else {
        1440
    };
    Some(art)
}

pub(super) fn startup_screen(motion: bool) -> Div {
    let caption = "Loading Discover…";
    let mark = div().w(px(32.)).h(px(2.)).rounded_full().bg(rgb(0xeda36f));
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .child(crate::navigation_icons::wordmark(160., 40.))
        .child(if motion {
            mark.with_animation(
                "discover-startup-pulse",
                Animation::new(Duration::from_millis(1100)).repeat(),
                |mark, t| mark.opacity(0.65 + 0.35 * (std::f32::consts::TAU * t).cos()),
            )
            .into_any_element()
        } else {
            mark.into_any_element()
        })
        .child(label(caption, 14., BODY))
        .children(accessibility::status(caption))
}

fn hero_metadata(item: &Item) -> String {
    let kind = if matches!(item.kind.as_str(), "Episode" | "Series") {
        "TV Show"
    } else {
        &item.kind
    };
    let mut parts = Vec::new();
    if let Some(rating) = item.community_rating.filter(|r| *r > 0.) {
        parts.push(format!("★ {rating:.1}"));
    }
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(genre) = item.genres.as_ref().and_then(|g| g.first()) {
        parts.push(genre.clone());
    }
    if parts.is_empty() {
        parts.push(kind.to_owned());
    }
    parts.join("  ·  ")
}

fn hero_summary(item: &Item) -> String {
    let overview = item.overview.as_deref().unwrap_or_default().trim();
    if item.kind != "Episode" {
        return overview.to_owned();
    }
    let episode = match (item.parent_index_number, item.index_number) {
        (Some(s), Some(e)) => format!("S{s}, E{e} · {}", item.name),
        _ => item.name.clone(),
    };
    if overview.is_empty() {
        episode
    } else {
        format!("{episode}   —   {overview}")
    }
}

fn circle(
    id: impl Into<ElementId>,
    name: &'static str,
    code: &'static str,
    size: f32,
) -> Stateful<Div> {
    artwork_control(tip(
        icon_button_surface(id, icon(code, 13.)).size(px(size)),
        name,
    ))
}

impl Library {
    pub(super) fn waiting_for_discover(&self, w: &Window) -> bool {
        if !matches!(self.state.screen, Screen::Discover)
            || self.adding_connection.is_some()
            || self.settings_overlay.is_some()
            || self.player.is_some()
            || !self.message.is_empty()
            || self.is_offline(None)
        {
            return false;
        }
        if self.server.is_none() {
            // Linux restores its desktop keyring asynchronously on launch.
            return cfg!(target_os = "linux") && self.busy;
        }
        if !self.offline.checked {
            return true;
        }
        if self.home.failures().next().is_some() {
            return false;
        }
        let featured = self.featured.get(self.hero);
        if featured.is_none()
            && self.home.loading()
            && (self.shelves.is_empty()
                || (!self.prefs.home.featured.modes.is_empty() && !self.home.featured_settled()))
        {
            return true;
        }
        let pending = |art: crate::jellyfin::Art| !self.artwork.settled(&art);
        if let Some(item) = featured
            && (marquee_art(item, w).is_some_and(pending)
                || (self.prefs.appearance.show_title_logos
                    && item.art(ArtKind::Logo).is_some_and(pending)))
        {
            return true;
        }
        self.shelves.first().is_some_and(|shelf| {
            let width = f32::from(w.viewport_size().width) - 2. * CONTENT_GUTTER;
            let columns =
                home::ShelfLayout::for_items(shelf.kind, width, shelf.items.len()).columns;
            shelf
                .items
                .iter()
                .take(columns)
                .filter_map(|i| shelf.kind.art(i))
                .any(pending)
        })
    }

    fn discover_toolbar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(page_heading("Discover", 22.))
            .child(div().flex_1())
            .child(self.home_tools(cx))
    }

    fn home_tools(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_1()
            .flex_none()
            .child(self.customise_home_button(cx))
            .when(!self.is_offline(None), |d| {
                d.child(
                    self.page_button(artwork_control(glyph_button("Refresh Home", REFRESH)), cx)
                        .on_click(cx.listener(|s, _, w, cx| s.refresh(w, cx))),
                )
            })
    }

    fn customise_home_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.page_button(
            artwork_control(pill(
                "customise-home",
                "Customise Home",
                Some("\u{e9e9}"),
                false,
            )),
            cx,
        )
        .on_click(cx.listener(|s, _, w, cx| {
            s.open_settings(SettingsPage::Home, w, cx);
        }))
    }

    pub(in crate::ui) fn activate_home_item(
        &mut self,
        kind: ShelfKind,
        item: Item,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(kind, ShelfKind::Continue | ShelfKind::LiveNow) {
            self.play_item(item, w, cx);
        } else {
            self.open_item(item, w, cx);
        }
    }

    pub(super) fn marquee_image(
        &self,
        item: &Item,
        w: &Window,
    ) -> Option<std::sync::Arc<RenderImage>> {
        self.artwork
            .get(marquee_art(item, w))
            .or_else(|| self.artwork.get(background(item)))
    }

    pub(super) fn marquee_backdrop(
        &self,
        item: &Item,
        w: &Window,
        banner: Size<Pixels>,
        cx: &App,
    ) -> Div {
        let base = div().absolute().inset_0().overflow_hidden();
        let Some(image) = self.marquee_image(item, w) else {
            return base;
        };
        let focal = self
            .artwork
            .preview(marquee_art(item, w).as_ref())
            .map_or(point(0.5, 0.5), |p| p.focal);
        let layer = Self::framed_layer(image, banner, focal, false);
        if !scrolling::animations_enabled(cx) {
            return base.child(layer);
        }
        base.child(layer.with_animation(
            SharedString::from(format!(
                "marquee-{}-{}",
                item.origin.as_deref().unwrap_or(""),
                item.id
            )),
            Animation::new(Duration::from_millis(230)),
            |d, t| d.opacity(0.35 + 0.65 * t),
        ))
    }

    pub(super) fn marquee_layer(image: std::sync::Arc<RenderImage>, banner: Size<Pixels>) -> Div {
        Self::framed_layer(image, banner, point(0.5, 0.5), false)
    }

    fn framed_layer(
        image: std::sync::Arc<RenderImage>,
        banner: Size<Pixels>,
        focal: Point<f32>,
        copy_right: bool,
    ) -> Div {
        let source = image.size(0);
        let aspect = source.width.0 as f32 / source.height.0.max(1) as f32;
        let transparent = ARTWORK_HERO_BG << 8;
        let opaque = transparent | 255;
        if aspect < 1.35 {
            // A poster can be the only available image. Keep the entire design visible.
            let fit = ObjectFit::Contain.get_bounds(Bounds::new(Point::default(), banner), source);
            div()
                .absolute()
                .top(fit.origin.y)
                .right_0()
                .w(fit.size.width)
                .h(fit.size.height)
                .child(img(image).size_full().object_fit(ObjectFit::Contain))
                .child(coat(90., opaque, transparent, 0., 0.18))
        } else {
            let width = banner.width.min(banner.height * (aspect * 1.65));
            let margin = banner.width - width;
            let drawn = width.max(banner.height * aspect);
            let height = drawn / aspect;
            let x = (width * 0.5 - drawn * focal.x).clamp(width - drawn, px(0.));
            let y = (banner.height * 0.46 - height * focal.y)
                .clamp((banner.height - height).min(px(0.)), px(0.));
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(if copy_right { px(0.) } else { margin })
                .w(width)
                .overflow_hidden()
                .child(
                    img(image)
                        .absolute()
                        .left(x)
                        .top(y)
                        .w(drawn)
                        .h(height)
                        .object_fit(ObjectFit::Fill),
                )
                .when(margin > px(1.), |d| {
                    let feather = (margin / width).clamp(0.06, 0.32);
                    d.child(coat(
                        if copy_right { 270. } else { 90. },
                        opaque,
                        transparent,
                        0.,
                        feather,
                    ))
                })
        }
    }

    pub(in crate::ui) fn featured_target<'a>(&'a self, item: &'a Item) -> &'a Item {
        if item.kind == "Series"
            && let Some(episode) = self
                .shelves
                .iter()
                .filter(|s| s.kind == ShelfKind::Continue)
                .flat_map(|s| &s.items)
                .find(|e| {
                    e.kind == "Episode"
                        && e.origin == item.origin
                        && e.series_id.as_ref() == Some(&item.id)
                        && e.position() > 0
                        && self.can_play_title(e)
                })
        {
            return episode;
        }
        item
    }

    fn marquee_play(&self, item: &Item, cx: &mut Context<Self>) -> Stateful<Div> {
        if !item.playable() {
            let show = item.clone();
            return pill("play-featured", "View show", Some(NEXT), PillStyle::Primary)
                .h(px(40.))
                .on_click(cx.listener(move |s, _, w, cx| s.open_item(show.clone(), w, cx)));
        }
        let position = item.position();
        let duration = item
            .run_time_ticks
            .filter(|&t| t > position && position > 0);
        let action = if position > 0 { "Resume" } else { "Play" };
        let target = item.clone();
        tip(
            div()
                .id("play-featured")
                .h(px(40.))
                .px(px(19.))
                .flex()
                .items_center()
                .gap_2()
                .rounded_full()
                .cursor_pointer()
                .map(primary_action)
                .child(icon(PLAY, 14.))
                .when_some(duration, |d, total| {
                    d.child(
                        div()
                            .w(px(36.))
                            .h(px(5.))
                            .rounded_full()
                            .bg(rgb(0xbac0ca))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(position as f32 / total as f32))
                                    .rounded_full()
                                    .bg(rgb(BG)),
                            ),
                    )
                })
                .child(
                    label(
                        if item.kind == "Episode" {
                            episode_play_label(item)
                        } else {
                            duration.map_or_else(
                                || action.to_owned(),
                                |t| {
                                    format!(
                                        "Resume · {}m left",
                                        (t - position).div_ceil(600_000_000)
                                    )
                                },
                            )
                        },
                        14.,
                        BG,
                    )
                    .font_weight(FontWeight::BOLD),
                ),
            format!("{action} {}", item.name),
        )
        .on_click(cx.listener(move |s, _, w, cx| s.play_item(target.clone(), w, cx)))
    }

    fn marquee_pagination(&self, illustrated: bool, cx: &mut Context<Self>) -> Div {
        let reduce_motion = self.prefs.appearance.reduce_motion;
        let accent = if self.prefs.appearance.artwork_accent_colours {
            self.artwork.glass.featured_accent()
        } else {
            None
        };
        let mut controls = div()
            .flex()
            .items_center()
            .rounded_full()
            .px(px(4.))
            .bg(rgba(ART_CONTROL_BG))
            .text_color(rgb(0xffffff))
            .when(!reduce_motion, |d| {
                d.child(
                    glyph_button(
                        if self.rotate {
                            "Pause slideshow"
                        } else {
                            "Start slideshow"
                        },
                        if self.rotate { PAUSE } else { PLAY },
                    )
                    .size(px(28.))
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.rotate = !s.rotate;
                        s.dwell.advance(s.carousel_running(w, cx), Instant::now());
                        cx.notify();
                    })),
                )
            });
        // Keep every jump target, with a sliding pair of illustrated neighbours.
        let start = self
            .hero
            .saturating_sub(1)
            .min(self.featured.len().saturating_sub(2));
        for (i, feature) in self.featured.iter().enumerate() {
            let active = self.hero == i;
            let progress = if reduce_motion {
                1.
            } else {
                self.dwell.fraction()
            };
            if illustrated
                && (start..start + 2).contains(&i)
                && let Some(image) = self.artwork.get(feature.landscape())
            {
                let colour = accent.unwrap_or(rgb(0xffab72));
                let card = div()
                    .id(("featured-slide", i))
                    .relative()
                    .mx_1()
                    .w(px(70.))
                    .h(px(42.))
                    .flex_none()
                    .rounded(px(8.))
                    .border_2()
                    .border_color(if active { colour } else { rgba(0xffffff30) })
                    .cursor_pointer()
                    .hover(|d| d.border_color(rgb(TEXT)))
                    .child(
                        img(image)
                            .size_full()
                            .rounded(px(6.))
                            .object_fit(ObjectFit::Cover)
                            .opacity(if active { 1. } else { 0.73 }),
                    )
                    .when(active && !reduce_motion, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(3.))
                                .left(px(5.))
                                .right(px(5.))
                                .h(px(2.))
                                .bg(rgba(0x00000080))
                                .child(div().h_full().w(relative(progress)).bg(colour)),
                        )
                    });
                controls = controls.child(
                    tip(card, format!("Show {}", feature.name))
                        .on_click(cx.listener(move |s, _, _, cx| s.set_hero(i, cx))),
                );
                continue;
            }
            controls = controls.child(
                tip(
                    div()
                        .id(("featured-slide", i))
                        .h(px(28.))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .rounded_full()
                        .hover(|d| d.bg(rgba(0xffffff24)))
                        .child(div().child(MotionFace {
                            active,
                            pointer: false,
                            focus: None,
                            duration: (0.16, 0.16),
                            draw: Box::new(move |t, _| {
                                div()
                                    .w(px(6. + 16. * t))
                                    .h(px(6.))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(if active && accent.is_some() {
                                        rgb(SELECTED)
                                    } else {
                                        rgba(if active { 0xffffff66 } else { 0xffffff55 })
                                    })
                                    .when(active, |d| {
                                        d.child(
                                            div()
                                                .h_full()
                                                .w(relative(progress))
                                                .min_w(px(6.))
                                                .rounded_full()
                                                .bg(accent.unwrap_or_else(|| rgb(TEXT))),
                                        )
                                    })
                            }),
                        })),
                    format!(
                        "Show {}",
                        feature.series_name.as_ref().unwrap_or(&feature.name)
                    ),
                )
                .on_click(cx.listener(move |s, _, _, cx| s.set_hero(i, cx))),
            );
        }
        controls
    }

    fn marquee(&self, item: &Item, w: &Window, cx: &mut Context<Self>) -> Div {
        let banner = marquee_size(w);
        let width = f32::from(banner.width);
        let height = f32::from(banner.height);
        let compact = height < 385.;
        let inset = CONTENT_GUTTER;
        let text_width = (width - 2. * inset)
            .max(1.)
            .min((width * 0.52).clamp(380., 680.));
        let text = item.series_name.as_ref().unwrap_or(&item.name);
        let font_size = (width * 0.058)
            .clamp(
                32.,
                if compact {
                    40.
                } else if width < 1440. {
                    48.
                } else {
                    56.
                },
            )
            .min(text_width * 0.17);
        let wordmark_height = if compact {
            67.
        } else {
            (height * 0.20).clamp(78., 126.)
        };
        let summary_line = 22.;
        let summary_lines = if height >= 510. { 3 } else { 2 };
        let wordmark = self
            .title_logo(item, (text_width * 0.82).min(400.), wordmark_height)
            .unwrap_or_else(|| {
                let font = if text.chars().count() as f32 * font_size * 0.54 <= text_width {
                    font_size
                } else {
                    font_size.min(wordmark_height / 2.4)
                };
                title(text.clone(), font)
                    .min_w_0()
                    .max_w_full()
                    .line_height(px(font * 1.16))
                    .line_clamp(2)
                    .text_ellipsis()
            });
        let focus = self.artwork.preview(marquee_art(item, w).as_ref());
        let right = width >= 940.
            && focus.is_some_and(|p| p.copy_on_right())
            && item.art(ArtKind::Backdrop).is_some();
        let illustrated = illustrated_pager(w, self.featured.len());
        let controls_width = self.featured.len() as f32 * 16. + if illustrated { 135. } else { 0. };
        let combine = width >= 980. && width - text_width >= 300. + controls_width;
        let pager = (self.featured.len() > 1).then(|| self.marquee_pagination(illustrated, cx));
        let tools = self.home_tools(cx);
        let mut toolbar = div().flex().items_center().gap_2().flex_none();
        let mut top = accessibility::heading(div().size(px(1.)), "Discover".into(), 1);
        if combine {
            toolbar = toolbar
                .rounded_full()
                .bg(rgba(0x090c10cc))
                .p_1()
                .children(pager)
                .child(tools);
        } else {
            top = top
                .w_full()
                .h(px(36.))
                .flex_none()
                .flex()
                .items_center()
                .justify_end()
                .child(tools);
            toolbar = toolbar.children(pager);
        }
        let target = item.clone();
        let details = item.clone();
        let summary = hero_summary(item);
        let actions = "Featured title actions";
        let resume_target = self.featured_target(item);
        let copy = div()
            .flex_none()
            .w(px(text_width))
            .flex()
            .flex_col()
            .items_start()
            .when(height >= 430., |d| {
                d.child(
                    self.eyebrow(if item.kind == "Series" {
                        "FEATURED SERIES"
                    } else {
                        "FEATURED MOVIE"
                    })
                    .mb(px(8.)),
                )
            })
            .child(
                tip(
                    div()
                        .id("hero-detail")
                        .max_w_full()
                        .cursor_pointer()
                        .h(px(wordmark_height))
                        .flex()
                        .items_end()
                        .child(wordmark),
                    format!("View {text}"),
                )
                .on_click(cx.listener(move |s, _, w, cx| s.open_item(target.clone(), w, cx))),
            )
            .child(
                div()
                    .max_w_full()
                    .mt(px(if compact { 4. } else { 8. }))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        metadata_label(hero_metadata(item), 14., BODY)
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .children(
                        self.formats
                            .for_item(item)
                            .and_then(|formats| format_strip::strip(&formats, false)),
                    ),
            )
            .when(!compact, |d| {
                d.child(
                    div()
                        .w_full()
                        .flex_none()
                        .mt(px(5.))
                        .h(px(17. + summary_lines as f32 * summary_line))
                        .flex()
                        .flex_col()
                        .children(item.featured_reason.as_ref().map(|reason| {
                            metadata_label(reason.caption(), 13., TEXT)
                                .line_height(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                        }))
                        .child(
                            label(summary, 16., BODY)
                                .w_full()
                                .flex_none()
                                .line_height(px(summary_line))
                                .line_clamp(summary_lines)
                                .text_ellipsis(),
                        ),
                )
            })
            .when_some(
                item.featured_reason.as_ref().filter(|_| compact),
                |d, reason| {
                    d.child(
                        metadata_label(reason.caption(), 13., BODY)
                            .mt_1()
                            .truncate(),
                    )
                },
            )
            .child(
                div()
                    .mt(px(if compact { 8. } else { 12. }))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.marquee_play(resume_target, cx))
                    .when(resume_target.playable(), |row| {
                        row.child(
                            pill(
                                "marquee-info",
                                "Details",
                                Some("\u{e946}"),
                                PillStyle::Glass,
                            )
                            .h(px(40.))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.open_item(details.clone(), w, cx)),
                            ),
                        )
                    })
                    .child(
                        self.popup_trigger(
                            "featured-actions".into(),
                            artwork_control(named_button(
                                icon_button_surface(actions, icon(MORE, 17.)),
                                actions,
                            )),
                            Some(actions),
                            featured_menu(
                                item.clone(),
                                self.prefs
                                    .home
                                    .featured
                                    .more_like
                                    .iter()
                                    .any(|t| t.matches_feature(item)),
                            ),
                            cx,
                        ),
                    ),
            );
        let copy = if scrolling::animations_enabled(cx) {
            let direction = if self.hero_enters_from_right { 1. } else { -1. };
            copy.with_animation(
                SharedString::from(format!(
                    "featured-copy-{}-{}",
                    item.origin.as_deref().unwrap_or(""),
                    item.id
                )),
                Animation::new(Duration::from_secs_f32(artwork::FEATURED_DISSOLVE))
                    .with_easing(|p| ease_out_quint()(((p - 0.10) / 0.90).clamp(0., 1.))),
                move |copy, t| {
                    copy.opacity(t).when(t < 1., |copy| {
                        copy.layer_translate(point(
                            px(direction * 12. * (1. - t)),
                            px(4. * (1. - t)),
                        ))
                    })
                },
            )
            .into_any_element()
        } else {
            copy.into_any_element()
        };
        if self.carousel_running(w, cx) {
            w.request_animation_frame();
        }
        div().w_full().h(banner.height).flex_none().child(
            div()
                .id("discover-marquee")
                .track_focus(&self.hero_focus)
                .relative()
                .size_full()
                .flex_none()
                .overflow_hidden()
                .bg(rgb(ARTWORK_HERO_BG))
                .child(div().absolute().inset_0().overflow_hidden().children(
                    self.artwork.marquee_layers().map(|(image, alpha)| {
                        div()
                            .absolute()
                            .inset_0()
                            .bg(rgb(ARTWORK_HERO_BG))
                            .child(Self::framed_layer(
                                image.clone(),
                                banner,
                                self.artwork.focal(&image),
                                right,
                            ))
                            .opacity(alpha)
                    }),
                ))
                .child(
                    self.artwork
                        .glass
                        .hero_finish_for_copy(self.prefs.home.featured.background, right),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .pt(px(NavSize::for_width(banner.width).clearance() + 9.))
                        .pl(px(inset))
                        .pr(px(20.))
                        .pb(px(if compact {
                            16.
                        } else {
                            (height * 0.065).clamp(31., 82.)
                        }))
                        .flex()
                        .flex_col()
                        .child(top)
                        .child(div().flex_1().min_h_0())
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .when(right, |d| d.justify_end())
                                .child(copy),
                        ),
                )
                .child(
                    toolbar
                        .absolute()
                        .when_else(right, |d| d.left(px(inset)), |d| d.right(px(inset)))
                        .bottom(px(if combine || illustrated {
                            (height * 0.065).clamp(15., 82.)
                        } else {
                            2.
                        })),
                ),
        )
    }

    pub(super) fn discover(
        &mut self,
        animate: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let progress = self
            .state
            .continue_reflow
            .as_ref()
            .map_or(1., |motion| motion.progress(Instant::now()));
        if animate && progress < 1. && self.shelves.iter().any(|s| s.kind == ShelfKind::Continue) {
            w.request_animation_frame();
        } else {
            self.state.continue_reflow = None;
        }
        self.state.settings_nav.begin_layout();
        let lit = atmosphere::enabled(self.prefs.appearance);
        let mut scroll = div()
            .id("discover-scroll")
            .track_scroll(&self.state.scroll)
            .overflow_y_scroll()
            .size_full()
            .pb(px(32.))
            .when(!lit && self.featured.get(self.hero).is_some(), |d| {
                d.bg(rgb(if self.prefs.appearance.oled_surfaces {
                    0
                } else {
                    BG
                }))
            });
        scroll.style().restrict_scroll_to_axis = Some(true);
        let mut header = div().w_full();
        let pins = self.home_shortcuts(cx);
        let offline = self.is_offline(None);
        let unavailable = offline || self.home.unavailable();
        if let Some(item) = self.featured.get(self.hero) {
            header = header.child(self.marquee(item, w, cx));
        } else {
            header = header.child(
                div()
                    .px(px(CONTENT_GUTTER))
                    .py_5()
                    .child(self.discover_toolbar(cx))
                    .when(self.home.loading() && !unavailable, |d| {
                        d.child(label("Loading Home…", 15., MUTED).pt_3())
                    })
                    .when(
                        !unavailable
                            && !self.prefs.home.featured.modes.is_empty()
                            && !self.home.loading()
                            && self.home.failures().next().is_none(),
                        |d| {
                            d.child(label("No featured movies or shows yet.", 15., MUTED).py_3())
                                .child(
                                    pill("browse-home-libraries", "Browse libraries", None, false)
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            s.navigate(
                                                Screen::Library(Tab::Browse, Default::default()),
                                                w,
                                                cx,
                                            )
                                        })),
                                )
                        },
                    ),
            );
        }
        if unavailable {
            let message = if self.offline.sign_in_required {
                "Sign in again to load Discover from this server."
            } else if offline && self.shelves.is_empty() {
                "No Discover titles have been saved yet."
            } else if offline {
                "Offline · Showing saved Discover titles."
            } else if self.shelves.is_empty() {
                "Couldn't load Home from the connected servers."
            } else {
                "Couldn't refresh Home. Showing previously loaded titles."
            };
            let actions = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .when(!self.home.loading(), |d| {
                    d.child(
                        pill(
                            "retry-home",
                            if self.offline.sign_in_required {
                                "Sign in again"
                            } else {
                                "Retry"
                            },
                            Some(REFRESH),
                            false,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if offline {
                                s.retry_offline_connection(w, cx);
                            } else {
                                s.refresh(w, cx);
                            }
                        })),
                    )
                })
                .when(self.home.loading(), |d| {
                    d.child(label("Retrying…", 14., MUTED))
                })
                .when(offline, |d| d.child(switch_server_action(cx)))
                .when(!offline || self.downloads.has_ready_titles(), |d| {
                    d.child(
                        pill("home-downloads", "Open Downloads", None, false).on_click(
                            cx.listener(|s, _, w, cx| s.navigate(Screen::Downloads, w, cx)),
                        ),
                    )
                });
            let notice = if self.shelves.is_empty() && self.featured.is_empty() {
                let heading = if self.offline.sign_in_required {
                    "Sign in to reconnect"
                } else if offline {
                    "You’re offline"
                } else {
                    "Discover is unavailable"
                };
                empty_scene(heading, message, actions)
            } else {
                div()
                    .py_3()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(label(message, 15., TEXT))
                    .child(actions)
            };
            header = header.child(div().px(px(CONTENT_GUTTER)).child(notice));
        } else {
            for (origin, host, failures) in self.home.failures() {
                let mut notice = div()
                    .px(px(CONTENT_GUTTER))
                    .py_2()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(label(format!("Couldn’t update {host}"), 14., MUTED));
                if self.home.server_status(origin) == "Unavailable" {
                    let origin = origin.to_string();
                    notice = notice.child(
                        pill(
                            SharedString::from(format!("retry-home-{origin}")),
                            "Retry server",
                            Some(REFRESH),
                            false,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if let Some(server) = s.source_server(Some(&origin)) {
                                for feed in crate::jellyfin::federation::HomeFeed::ALL {
                                    s.load_home_feed(&server, feed, w, cx);
                                }
                            }
                        })),
                    );
                } else {
                    for (feed, reason) in failures {
                        let origin = origin.to_string();
                        let button = pill(
                            SharedString::from(format!("retry-home-{origin}-{}", feed.index())),
                            format!("Retry {}", feed.title()),
                            Some(REFRESH),
                            false,
                        );
                        notice = notice.child(tip(button, reason.to_string()).on_click(
                            cx.listener(move |s, _, w, cx| {
                                if let Some(server) = s.source_server(Some(&origin)) {
                                    s.load_home_feed(&server, feed, w, cx);
                                }
                            }),
                        ));
                    }
                }
                header = header.child(notice);
            }
        }
        if let Some(pins) = pins {
            header = header.child(pins);
        }
        scroll = scroll.child(header);
        let available = f32::from(w.viewport_size().width) - 2. * CONTENT_GUTTER;
        for (row, shelf) in self.shelves.iter().enumerate() {
            if let Some(height) =
                self.state
                    .offscreen_discover_shelf(row, w.viewport_size(), self.keyboard)
            {
                let viewport = self.state.scroll.bounds();
                scroll = scroll.child(
                    div().relative().w_full().h(height).flex_none().child(
                        canvas(
                            move |bounds, w, _| {
                                // Layout may apply a pending keyboard jump after render.
                                if bounds.intersects(&viewport) {
                                    w.request_animation_frame();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    ),
                );
                continue;
            }
            let continued = shelf.kind == ShelfKind::Continue;
            let layout =
                crate::ui::home::ShelfLayout::for_items(shelf.kind, available, shelf.items.len());
            let width = layout.width;
            let columns = layout.columns as f32;
            let handle = &self.shelf_scroll[row];
            let horizontal = handle.clone();
            let kind = shelf.kind;
            let mut strip = div()
                .id(("home-shelf", row))
                .track_scroll(handle)
                // Preserve vertical page scrolling even with the pointer over a poster.
                .overflow_hidden()
                .on_scroll(cx.listener(move |s, event: &ScrollEvent, _, cx| {
                    s.formats.expanded = None;
                    s.artwork.glass.lighting.scrolling();
                    let mut delta = event.delta.pixel_delta(px(32.));
                    if event.delta.precise() && !event.modifiers.shift {
                        s.state
                            .discover_gesture
                            .filter(&mut delta, event.touch_phase);
                    }
                    let dx = if delta.x.abs() > delta.y.abs() {
                        delta.x
                    } else if event.modifiers.shift {
                        delta.y
                    } else {
                        return;
                    };
                    if dx == px(0.) || horizontal.max_offset().x == px(0.) {
                        return;
                    }
                    if matches!(event.delta, ScrollDelta::Pixels(_)) {
                        // Precision devices already provide their own momentum.
                        s.state.wheel_motion = None;
                        s.state.shelf_motion = None;
                        let offset = horizontal.offset();
                        horizontal.set_offset(point(
                            (offset.x + dx).clamp(-horizontal.max_offset().x, px(0.)),
                            offset.y,
                        ));
                        cx.notify();
                    } else {
                        s.page_shelf(kind, &horizontal, dx, cx);
                    }
                    cx.stop_propagation();
                }))
                .w_full()
                .flex()
                .gap(px(SHELF_GAP));
            let focused =
                self.keyboard && self.focus.is_focused(w) && self.state.shelf == Some(row);
            let visible = layout.range(handle.offset().x, shelf.items.len());
            strip = strip.children(layout.spacer(visible.start));
            for i in visible.clone() {
                let item = &shelf.items[i];
                let selected = focused && self.state.selection == i;
                let key = SharedString::from(format!(
                    "home-{:?}-{}-{}",
                    shelf.kind,
                    item.origin.as_deref().unwrap_or(""),
                    item.id
                ));
                let card = self.card(
                    item,
                    width,
                    CardLayout::Shelf(shelf.kind),
                    selected,
                    key.into(),
                    Some(CoverOrigin::Discover(row, i)),
                    cx,
                );
                let origin = CoverOrigin::Discover(row, i);
                let card = card.when(
                    animate && matches!(item.kind.as_str(), "Movie" | "Series"),
                    |card| {
                        card.relative().child(
                            self.state.cover_anchors.measure(
                                origin,
                                px((if continued {
                                    home::ShelfLayout::continue_art_width(width) * 9. / 16.
                                } else {
                                    width * 1.5
                                })
                                .round()),
                            ),
                        )
                    },
                );
                let card = accessibility::poster_button(
                    card,
                    item,
                    accessibility::Poster::Home { row, index: i },
                    selected,
                    || self.card_formats(item),
                );
                if continued {
                    let reflow = self
                        .state
                        .continue_reflow
                        .as_ref()
                        .map(|m| m.position(item, i, progress));
                    let card = card.when_some(reflow, |d, (slot, opacity)| {
                        d.relative()
                            .left(px((slot - i as f32) * (width + SHELF_GAP)))
                            .top(px(5. * (1. - opacity)))
                            .opacity(opacity)
                    });
                    // ScrollHandle measures this fixed slot. Hit testing follows the moving card inside.
                    strip = strip.child(div().w(px(width)).flex_none().child(card));
                } else {
                    strip = strip.child(card);
                }
            }
            strip = strip.children(layout.spacer(shelf.items.len() - visible.end));
            let mut heading = div()
                .flex()
                .items_center()
                .justify_between()
                .mb(px(8.))
                .child(
                    section_heading(
                        if shelf.kind == ShelfKind::LiveNow
                            && self.prefs.home.layout.live_sport_only
                        {
                            "Live Sport".to_owned()
                        } else {
                            shelf.heading()
                        },
                        24.,
                    )
                    .line_height(px(28.)),
                );
            let mut section =
                div()
                    .relative()
                    .px(px(CONTENT_GUTTER))
                    .pt(px(if row == 0 { 12. } else { 18. }));
            // Keep the light continuous across the join between Continue Watching
            // and the neighbouring shelf. The original opaque shelf still fades
            // to black at each join when background light is off.
            let start = wash_start(&self.shelves, row);
            if self.prefs.appearance.ambient_shelf_lighting && start < 1. && (lit || !continued) {
                section = section.child(
                    self.artwork
                        .glass
                        .wash(start, wash_start(&self.shelves, row + 1))
                        .when(lit, |d| {
                            d.opacity(if self.prefs.appearance.oled_surfaces {
                                0.12
                            } else {
                                0.26
                            })
                        }),
                );
            }
            if continued {
                section = section.when(!lit, |d| d.bg(rgb(0))).pt(px(17.)).pb(px(12.));
                let image = self
                    .prefs
                    .appearance
                    .ambient_shelf_lighting
                    .then(|| shelf.items.get(layout.first_visible(handle.offset().x)))
                    .flatten()
                    .and_then(|item| self.artwork.get(kind.art(item)));
                let lighting = self.artwork.glass.continue_light(image.as_deref(), w, cx);
                let colour = lighting.as_ref().map_or(rgb(BODY), |(colour, _)| *colour);
                if let Some((_, halo)) = lighting {
                    section = section.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(px((width * 3.).min(available.max(1.))))
                            .overflow_hidden()
                            .opacity(0.20)
                            .child(halo),
                    );
                }
                heading = heading
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().h(px(1.)).bg(linear_gradient(
                        90.,
                        linear_color_stop(Rgba { a: 0.52, ..colour }, 0.),
                        linear_color_stop(Rgba { a: 0., ..colour }, 1.),
                    )));
            } else {
                heading =
                    heading
                        .gap_3()
                        .child(div().flex_1().min_w_0().h(px(1.)).bg(linear_gradient(
                            90.,
                            linear_color_stop(rgba(0xffffff38), 0.),
                            linear_color_stop(rgba(0xffffff00), 1.),
                        )));
                // Bring the neighbouring page wash down to the shelf's OLED black
                // at the shared edge, including when the shelves are reordered.
                if !lit && row > 0 && self.shelves[row - 1].kind == ShelfKind::Continue {
                    section = section.child(coat(180., 0x000000ff, 0, 0., 0.24));
                }
                if !lit
                    && self
                        .shelves
                        .get(row + 1)
                        .is_some_and(|next| next.kind == ShelfKind::Continue)
                {
                    section = section.child(coat(180., 0, 0x000000ff, 0.76, 1.));
                }
            }
            if row == 0 && !self.featured.is_empty() {
                section = section.children(self.artwork.glass.edge_light(true));
            }
            if shelf.items.len() > columns as usize {
                let mut arrows = div().flex().gap_2();
                for (i, (name, code, dir)) in
                    [("Scroll left", PREV, 1.), ("Scroll right", NEXT, -1.)]
                        .into_iter()
                        .enumerate()
                {
                    let handle = handle.clone();
                    let kind = shelf.kind;
                    arrows = arrows.child(
                        circle(("home-page", row * 2 + i), name, code, 29.).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.page_shelf(
                                    kind,
                                    &handle,
                                    px((width + SHELF_GAP) * columns * dir),
                                    cx,
                                );
                            },
                        )),
                    );
                }
                heading = heading.child(arrows);
            }
            let edge_scroll = handle.clone();
            let row_content =
                div()
                    .relative()
                    .child(strip)
                    .when(shelf.items.len() > columns as usize, |d| {
                        d.child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, w, _| {
                                    let offset = -edge_scroll.offset().x;
                                    let limit = edge_scroll.max_offset().x;
                                    for (right, visible) in
                                        [(false, offset > px(1.)), (true, limit - offset > px(1.))]
                                    {
                                        if !visible {
                                            continue;
                                        }
                                        let edge = px(12.);
                                        let origin = if right {
                                            bounds.right() - edge
                                        } else {
                                            bounds.left()
                                        };
                                        let rect = Bounds::new(
                                            point(origin, bounds.top()),
                                            size(edge, bounds.size.height),
                                        );
                                        w.paint_quad(fill(
                                            rect,
                                            linear_gradient(
                                                if right { 270. } else { 90. },
                                                linear_color_stop(rgba(0x07090d92), 0.),
                                                linear_color_stop(rgba(0x07090d00), 1.),
                                            ),
                                        ));
                                    }
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                    });
            scroll = scroll.child(section.child(heading).child(row_content));
        }
        self.state.discover_layout_size = Some(w.viewport_size());
        let mut body = div().relative().flex_1().min_w_0().min_h_0().child(scroll);
        if let Some(removed) = &self.home_undo {
            let notice = glass_panel(div())
                .block_mouse_except_scroll()
                .bg(rgba(POPOVER_GLASS))
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(10.))
                .pl(px(16.))
                .pr(px(8.))
                .child(notice_mark(
                    "undo-status",
                    "\u{e73e}",
                    self.cinema_accent(),
                    cx,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(title(removed.title().name.clone(), 14.).line_height(px(18.)))
                        .child(
                            label(home::home_edit_caption(removed), 12., BODY).line_height(px(16.)),
                        ),
                )
                .child(
                    pill("undo-continue-removal", "Undo", None, PillStyle::Primary)
                        .track_focus(&self.home_undo_focus)
                        .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                            // The key that confirms removal can be released after Undo gains focus.
                            if !event.is_held
                                && matches!(event.keystroke.key.as_str(), "enter" | "space")
                                && !event.keystroke.modifiers.modified()
                            {
                                cx.stop_propagation();
                                w.prevent_default();
                                s.undo_home(w, cx);
                            }
                        }))
                        .on_click(cx.listener(|s, event, w, cx| {
                            if matches!(event, ClickEvent::Mouse(_)) {
                                s.undo_home(w, cx);
                            }
                        })),
                )
                .child(
                    icon_button("Dismiss notification", icon("\u{e711}", 14.))
                        .text_color(rgb(META))
                        .hover(|d| d.bg(rgba(HOVER_FILL)).text_color(rgb(TEXT)))
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.focus.focus(w, cx);
                            s.home_undo = None;
                            cx.notify();
                        })),
                )
                .children(accessibility::status(&format!(
                    "{}. {}",
                    removed.title().name,
                    home::home_edit_caption(removed)
                )));
            body = body.child(
                div()
                    .absolute()
                    .bottom(px(CONTENT_GUTTER))
                    .right(px(CONTENT_GUTTER))
                    .w((w.viewport_size().width - px(2. * CONTENT_GUTTER)).clamp(px(0.), px(360.)))
                    .child(reveal_panel(
                        notice,
                        "continue-undo-notice",
                        point(px(0.), px(6.)),
                        cx,
                    )),
            );
        }
        body
    }

    fn home_shortcuts(&self, cx: &mut Context<Self>) -> Option<Div> {
        let layout = &self.prefs.home.layout;
        let mut shortcuts = Vec::new();
        if layout.pin_favourites {
            shortcuts.push((
                "favourites".to_owned(),
                "Favourites".to_owned(),
                CatalogQuery::favourites(),
            ));
        }
        shortcuts.extend(
            self.home_pin_libraries()
                .filter(|library| layout.pinned_libraries.contains(&library.id))
                .map(|library| {
                    (
                        library.id.clone(),
                        library.name.clone(),
                        CatalogQuery {
                            kind: library.catalog_kind().unwrap_or("Folder"),
                            library: Some(library.id.clone()),
                            ..Default::default()
                        },
                    )
                }),
        );
        if shortcuts.is_empty() {
            return None;
        }

        Some(
            div().relative().child(
                div()
                    .relative()
                    .px(px(CONTENT_GUTTER))
                    .py_3()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(label("Pinned shortcuts", 14., TEXT).font_weight(FontWeight::SEMIBOLD))
                    .children(shortcuts.into_iter().map(|(id, name, query)| {
                        self.page_button(
                            pill(
                                SharedString::from(format!("home-pin-{id}")),
                                name,
                                None,
                                false,
                            ),
                            cx,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.navigate(Screen::Library(Tab::Browse, query.clone()), w, cx);
                        }))
                    })),
            ),
        )
    }
}

fn featured_menu(
    item: Item,
    saved: bool,
) -> impl Fn(gpui_component::menu::PopupMenu, WeakEntity<Library>) -> gpui_component::menu::PopupMenu
+ Clone {
    move |mut menu, owner| {
        if !saved {
            let view = owner.clone();
            let item = item.clone();
            menu = menu.item(accessibility::menu_item("More like this").on_click(
                move |_, w, cx| {
                    cx.stop_propagation();
                    let _ = view.update(cx, |s, cx| s.feature_feedback(&item, false, w, cx));
                },
            ));
        }
        let item = item.clone();
        menu.item(
            accessibility::menu_item("Hide from Featured").on_click(move |_, w, cx| {
                cx.stop_propagation();
                let _ = owner.update(cx, |s, cx| s.feature_feedback(&item, true, w, cx));
            }),
        )
    }
}

pub(super) fn continue_menu(
    item: Item,
) -> impl Fn(gpui_component::menu::PopupMenu, WeakEntity<Library>) -> gpui_component::menu::PopupMenu
+ Clone {
    use crate::ui::home::RemovalScope;
    move |menu, owner| {
        let details = item.clone();
        let view = owner.clone();
        let mut menu = menu.item(
            accessibility::menu_item(match item.kind.as_str() {
                "Episode" => "Episode details",
                "Movie" => "Movie details",
                _ => "Title details",
            })
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |s, cx| s.open_item(details.clone(), w, cx));
            }),
        );
        let target = item.clone();
        let view = owner.clone();
        menu = menu.item(
            accessibility::menu_item("Save to…").on_click(move |_, w, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |s, cx| s.open_organizer(target.clone(), w, cx));
            }),
        );
        if item.position() > 0 || item.copies.iter().any(|copy| copy.position() > 0) {
            let target = item.clone();
            let view = owner.clone();
            menu = menu.item(accessibility::menu_item("Play from beginning").on_click(
                move |_, w, cx| {
                    cx.stop_propagation();
                    let _ = view.update(cx, |s, cx| {
                        s.play_item_at(target.clone(), Some(0.), w, cx);
                    });
                },
            ));
        }
        if let Some(id) = &item.series_id {
            let id = id.clone();
            let origin = item.origin.clone();
            let view = owner.clone();
            menu = menu.item(
                accessibility::menu_item("Go to series").on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    let _ = view.update(cx, |s, cx| {
                        let Some(server) = s.source_server(origin.as_deref()) else {
                            return;
                        };
                        let id = id.clone();
                        let origin = origin.clone();
                        s.work(
                            w,
                            cx,
                            move || server.item(&id),
                            move |s, mut series, w, cx| {
                                series.origin = origin;
                                s.open_item(series, w, cx);
                                Ok(())
                            },
                        );
                    });
                }),
            );
        }
        let target = item.clone();
        let view = owner.clone();
        menu = menu.item(
            accessibility::menu_item("Mark watched").on_click(move |_, w, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |s, cx| {
                    s.update_title_feedback(target.clone(), TitleFeedback::Watched(true), w, cx)
                });
            }),
        );
        let label = if item.kind == "Episode" {
            "Remove episode from Continue Watching"
        } else {
            "Remove from Continue Watching"
        };
        let target = item.clone();
        let view = owner.clone();
        menu = menu.item(accessibility::menu_item(label).on_click(move |_, w, cx| {
            cx.stop_propagation();
            let _ = view.update(cx, |s, cx| {
                s.dismiss_continue(&target, RemovalScope::Item, w, cx)
            });
        }));
        if item.kind == "Episode" && item.series_id.is_some() {
            let target = item.clone();
            menu = menu.item(
                accessibility::menu_item("Remove series from Continue Watching").on_click(
                    move |_, w, cx| {
                        cx.stop_propagation();
                        let _ = owner.update(cx, |s, cx| {
                            s.dismiss_continue(&target, RemovalScope::Series, w, cx)
                        });
                    },
                ),
            );
        }
        menu
    }
}

impl Library {
    pub(in crate::ui) fn focused_home_actions(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(self.state.screen, Screen::Discover)
            && self.state.shelf.is_none()
            && let Some(item) = self.featured.get(self.hero).cloned()
        {
            let saved = self
                .prefs
                .home
                .featured
                .more_like
                .iter()
                .any(|t| t.matches_feature(&item));
            self.show_popup("featured-actions".into(), featured_menu(item, saved), w, cx);
            return true;
        }
        let Some((row, shelf)) = self
            .state
            .shelf
            .and_then(|r| Some((r, self.shelves.get(r)?)))
        else {
            return false;
        };
        if !matches!(self.state.screen, Screen::Discover) || shelf.kind != ShelfKind::Continue {
            return false;
        }
        let Some(item) = shelf.items.get(self.state.selection).cloned() else {
            return false;
        };
        self.show_popup(
            ("home-card", row * 100 + self.state.selection).into(),
            continue_menu(item),
            w,
            cx,
        );
        true
    }
}
