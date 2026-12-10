use super::*;
use crate::jellyfin::Art;
use std::{collections::VecDeque, ops::Range, sync::Arc};

const SECTION_HEADING_HEIGHT: f32 = 56.;
const TIMELINE_HEIGHT: f32 = 44.;
const CARD_RADIUS: f32 = 14.;
const CARD_GAP: f32 = 16.;
const VERTICAL_RAIL: f32 = 24.;
const CARD_COPY_HEIGHT: f32 = 234.;
const CREDITS_HEIGHT: f32 = 56.;
const UP_NEXT: u32 = 0xffb572;

struct CollectionLayout {
    width: f32,
    hero_height: f32,
    columns: usize,
    card_width: f32,
    art_height: f32,
}

impl CollectionLayout {
    fn new(viewport: Size<Pixels>) -> Self {
        let available = (f32::from(viewport.width) - 2. * CONTENT_GUTTER).clamp(1., 1540.);
        let columns = if available >= 1210. {
            3
        } else if available >= 830. {
            2
        } else {
            1
        };
        let width = if columns == 1 {
            available.min(784.)
        } else {
            available
        };
        let card_width = if columns == 1 {
            (width - VERTICAL_RAIL).max(1.)
        } else {
            (width - (columns - 1) as f32 * CARD_GAP) / columns as f32
        };
        Self {
            width,
            hero_height: (f32::from(viewport.height) * 0.66)
                .clamp(if width < 780. { 410. } else { 360. }, 640.),
            columns,
            card_width,
            art_height: card_width * 9. / 16.,
        }
    }

    fn rows_top(&self) -> f32 {
        self.hero_height + SECTION_HEADING_HEIGHT
    }

    fn row_height(&self) -> f32 {
        TIMELINE_HEIGHT + self.art_height + CARD_COPY_HEIGHT + CARD_GAP
    }

    fn row_offset(&self, row: usize, expanded: Option<usize>) -> f32 {
        row as f32 * self.row_height()
            + if expanded.is_some_and(|expanded| expanded < row) {
                CREDITS_HEIGHT
            } else {
                0.
            }
    }

    fn row_at(&self, offset: f32, expanded: Option<usize>) -> usize {
        let row_height = self.row_height();
        if let Some(expanded) = expanded {
            let end = (expanded + 1) as f32 * row_height;
            if offset >= end && offset < end + CREDITS_HEIGHT {
                return expanded;
            }
            if offset >= end + CREDITS_HEIGHT {
                return ((offset - CREDITS_HEIGHT) / row_height) as usize;
            }
        }
        (offset / row_height) as usize
    }

    fn visible(
        &self,
        offset: f32,
        viewport: f32,
        len: usize,
        expanded: Option<usize>,
    ) -> Range<usize> {
        let relative_top = offset - self.rows_top();
        let first = self.row_at(relative_top, expanded).saturating_sub(2);
        let bottom = self
            .row_at(relative_top + viewport, expanded)
            .saturating_add(3);
        first.saturating_mul(self.columns).min(len)..bottom.saturating_mul(self.columns).min(len)
    }
}

fn watched(item: &Item) -> bool {
    item.user_data.as_ref().and_then(|data| data.played) == Some(true)
}

fn remaining_films(items: &[Item]) -> impl Iterator<Item = &Item> {
    items
        .iter()
        .filter(|item| item.kind == "Movie" && !watched(item))
}

fn collection_still(item: &Item) -> Option<Art> {
    item.landscape().map(|mut art| {
        art.max_width = 960;
        art
    })
}

impl Library {
    pub(in crate::ui) fn load_collection(
        &mut self,
        item: Box<Item>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            self.message = "This collection’s Jellyfin account is unavailable.".into();
            cx.notify();
            return;
        };
        self.retryable_work(
            w,
            cx,
            move || {
                let full = server.item(&item.id).unwrap_or(*item);
                let page = server.collection_lineup(&full)?;
                if let Ok(profile) = server.profile_path() {
                    rustyfin_core::jellyfin::catalog_cache::remember_title(&profile, &full);
                    rustyfin_core::jellyfin::catalog_cache::remember_page(
                        &profile,
                        rustyfin_core::jellyfin::catalog_cache::View::Children { item: &full.id, season: None },
                        0,
                        &page,
                    );
                }
                Ok((full, page))
            },
            |s, (item, page), w, cx| {
                s.state.screen = Screen::Detail(Box::new(item), None);
                s.state.selection = s.state.selection.min(page.items.len().saturating_sub(1));
                Self::receive_page(s, page, w, cx)
            },
        );
    }

    fn collection_members(&self) -> &[Item] {
        self.state
            .page
            .as_ref()
            .map(|page| page.items.as_slice())
            .unwrap_or_default()
    }

    fn collection_range(&self, w: &Window) -> Range<usize> {
        let layout = CollectionLayout::new(w.viewport_size());
        layout.visible(
            -f32::from(self.state.scroll.offset().y),
            f32::from(w.viewport_size().height),
            self.collection_members().len(),
            self.collection_expanded_row(&layout),
        )
    }

    fn collection_expanded_row(&self, layout: &CollectionLayout) -> Option<usize> {
        let id = self.state.collection_credits.as_deref()?;
        self.collection_members()
            .iter()
            .position(|item| item.id == id)
            .map(|index| index / layout.columns)
    }

    fn visible_collection_members(&self, w: &Window) -> &[Item] {
        &self.collection_members()[self.collection_range(w)]
    }

    pub(in crate::ui) fn move_collection_selection(&mut self, key: &str, w: &Window) {
        let count = self.collection_members().len();
        if count == 0 {
            return;
        }
        let layout = CollectionLayout::new(w.viewport_size());
        let viewport = f32::from(w.viewport_size().height);
        let nav_clearance = NavSize::for_width(w.viewport_size().width).clearance();
        let page = (((viewport - nav_clearance) / layout.row_height())
            .floor()
            .max(1.) as usize)
            * layout.columns;
        let current = self.state.selection;
        let selected = match key {
            "left" => current.saturating_sub(1),
            "right" => current + 1,
            "up" => current.saturating_sub(layout.columns),
            "down" => current + layout.columns,
            "pageup" => current.saturating_sub(page),
            "pagedown" => current + page,
            _ => return,
        }
        .min(count - 1);
        self.state.selection = selected;
        let row = selected / layout.columns;
        let expanded = self.collection_expanded_row(&layout);
        let row_top = layout.rows_top() + layout.row_offset(row, expanded);
        let row_bottom = layout.rows_top() + layout.row_offset(row + 1, expanded);
        let offset = -f32::from(self.state.scroll.offset().y);
        let headroom = (row_top - nav_clearance).max(0.);
        let target = offset.max(row_bottom - viewport).min(headroom);
        let limit = -f32::from(self.state.scroll.max_offset().y);
        self.state
            .scroll
            .set_offset(point(px(0.), px((-target).clamp(limit, 0.))));
    }

    fn collection_hero_key(&self, item: &Item, w: &Window) -> Option<Art> {
        // Keep the cover stable as viewing progress changes.
        let lineup = self.collection_members().iter().take(6);
        std::iter::once(item)
            .chain(lineup)
            .filter(|title| title.art(ArtKind::Backdrop).is_some())
            .filter_map(|title| marquee_art(title, w))
            .chain(
                std::iter::once(item)
                    .chain(self.collection_members().iter().take(6))
                    .filter_map(|title| title.art(ArtKind::LargePoster)),
            )
            .find(|art| !self.artwork.failed(art))
    }

    pub(super) fn collection_image(
        &self,
        item: &Item,
        w: &Window,
    ) -> Option<(Arc<RenderImage>, bool)> {
        let key = self.collection_hero_key(item, w)?;
        let poster = key.kind == ArtKind::LargePoster;
        Some((self.artwork.get(Some(key))?, poster))
    }

    pub(in crate::ui) fn collection_artwork(&self, item: &Item, w: &Window) -> Vec<Art> {
        let mut art = Vec::new();
        art.extend(self.collection_hero_key(item, w));
        if self.prefs.appearance.show_title_logos {
            art.extend(item.art(ArtKind::Logo));
        }
        art.extend(
            self.visible_collection_members(w)
                .iter()
                .filter_map(collection_still),
        );
        art
    }

    fn continue_collection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || self
                .player
                .as_ref()
                .is_some_and(|player| !player.audio_only)
        {
            return;
        }
        let mut queue: VecDeque<_> = remaining_films(self.collection_members())
            .cloned()
            .collect();
        if let Some(first) = queue.pop_front() {
            self.start_loaded_queue(first, queue, w, cx);
        }
    }

    fn collection_hero(
        &self,
        item: &Item,
        layout: &CollectionLayout,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let titles = self.collection_members();
        let film_count = titles.iter().filter(|title| title.kind == "Movie").count();
        let remaining = remaining_films(titles);
        let next = remaining_films(titles).next();
        let watched_count = film_count - remaining.count();
        let nav_clearance = NavSize::for_width(w.viewport_size().width).clearance();
        let inset = ((f32::from(w.viewport_size().width) - layout.width) / 2.).max(CONTENT_GUTTER);
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if let Some(next) = next.filter(|title| self.can_play_title(title)) {
            let resume = next.position() > 0 || watched_count > 0;
            actions = actions.child(
                pill(
                    "continue-collection",
                    if resume {
                        "Continue collection"
                    } else {
                        "Start collection"
                    },
                    Some(PLAY),
                    PillStyle::Primary,
                )
                .h(px(42.))
                .on_click(cx.listener(|s, _, w, cx| s.continue_collection(w, cx))),
            );
        }
        actions = actions.children(self.secondary_actions(item, cx));
        let copy = div()
            .relative()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .child(self.wordmark(item, (layout.width * 0.40).clamp(210., 490.), 100.))
            .when(self.state.page.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(label(
                            format!(
                                "{} {}",
                                titles.len(),
                                if titles.len() == 1 { "title" } else { "titles" }
                            ),
                            14.,
                            TEXT,
                        ))
                        .when(film_count > 0, |d| {
                            d.child(
                                div()
                                    .w(px(84.))
                                    .h(px(3.))
                                    .rounded_full()
                                    .bg(rgba(0xffffff44))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(watched_count as f32 / film_count as f32))
                                            .rounded_full()
                                            .bg(rgb(TEXT)),
                                    ),
                            )
                            .child(label(
                                format!("{watched_count} of {film_count} films watched"),
                                14.,
                                BODY,
                            ))
                        }),
                )
            })
            .children(
                item.overview
                    .as_ref()
                    .filter(|text| !text.trim().is_empty())
                    .map(|text| {
                        label(text.clone(), 16., BODY)
                            .line_height(px(23.))
                            .line_clamp(3)
                            .text_ellipsis()
                            .max_w(px(710.))
                    }),
            )
            .child(actions)
            .children(next.map(|next| {
                label(format!("Next unwatched · {}", next.name), 13., BODY).truncate()
            }));
        div()
            .relative()
            .w_full()
            .h(px(layout.hero_height))
            .overflow_hidden()
            .bg(rgb(ARTWORK_HERO_BG))
            .when_some(self.collection_image(item, w), |d, (image, poster)| {
                if poster {
                    d.child(
                        img(image)
                            .absolute()
                            .right(relative(0.11))
                            .top(px(nav_clearance))
                            .h(px(layout.hero_height - nav_clearance))
                            .w(relative(0.48))
                            .object_fit(ObjectFit::Contain),
                    )
                } else {
                    d.child(
                        img(image)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                }
            })
            .child(
                self.artwork
                    .glass
                    .hero_finish(self.prefs.home.featured.background),
            )
            .child(
                div()
                    .absolute()
                    .top(px(nav_clearance + 8.))
                    .left(px(inset))
                    .child(
                        artwork_control(glyph_button("Back", BACK))
                            .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .right(px(inset))
                    .bottom(px(20.))
                    .child(copy),
            )
    }

    fn collection_title(
        &self,
        item: &Item,
        index: usize,
        next: bool,
        layout: &CollectionLayout,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let target = item.clone();
        let status = if watched(item) {
            Some("Watched")
        } else if next {
            Some(if item.position() > 0 {
                "Resume"
            } else {
                "Up next"
            })
        } else {
            (item.position() > 0).then_some("In progress")
        };
        let name = status.map_or_else(
            || item.name.clone(),
            |status| format!("{}, {status}", item.name),
        );
        let mut meta = div().flex().items_center().gap_2().h(px(23.));
        if let Some(minutes) = item
            .run_time_ticks
            .map(|ticks| ticks / 600_000_000)
            .filter(|n| *n > 0)
        {
            let duration = if minutes >= 60 {
                format!("{}h {:02}m", minutes / 60, minutes % 60)
            } else {
                format!("{minutes} min")
            };
            meta = meta.child(label(duration, 13., BODY));
        }
        if let Some(rating) = item
            .official_rating
            .as_ref()
            .filter(|rating| !rating.trim().is_empty())
        {
            meta = meta.child(
                label(rating.clone(), 12., BODY)
                    .px_1()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgba(0xffffff4a)),
            );
        }
        let inner_radius = px(CARD_RADIUS - 1.);
        let art = div()
            .rounded_t(inner_radius)
            .relative()
            .w_full()
            .h(px(layout.art_height))
            .flex_none()
            .overflow_hidden()
            .bg(rgb(SURFACE))
            .when_some(self.artwork.get(collection_still(item)), |d, image| {
                d.child(
                    img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded_t(inner_radius)
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(!next, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_t(inner_radius)
                        .bg(rgba(0x00000030)),
                )
            })
            .children(
                self.downloaded_badge(item)
                    .map(|badge| badge.absolute().left(px(12.)).top(px(12.))),
            )
            .when(!self.can_play_title(item), |art| art.opacity(0.55))
            .when_some(status, |d, status| {
                d.child(
                    label(status, 12., if next { 0x271609 } else { TEXT })
                        .absolute()
                        .left(px(12.))
                        .bottom(px(12.))
                        .px_2()
                        .py_1()
                        .rounded_full()
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(if next { rgb(UP_NEXT) } else { rgba(0x121621eb) }),
                )
            });
        accessibility::keyboard_focus(
            named_button(div().id(("collection-title", index)), name),
            cx,
        )
        .w_full()
        .cursor_pointer()
        .child(art)
        .child(
            div()
                .px_4()
                .pt_3()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    title(item.name.clone(), 21.)
                        .line_height(px(25.))
                        .line_clamp(2)
                        .text_ellipsis()
                        .h(px(50.)),
                )
                .child(meta)
                .child(
                    label(
                        item.overview
                            .as_deref()
                            .filter(|text| !text.trim().is_empty())
                            .unwrap_or("No synopsis available.")
                            .to_owned(),
                        14.,
                        BODY,
                    )
                    .mt_1()
                    .line_height(px(20.))
                    .line_clamp(5)
                    .text_ellipsis()
                    .h(px(100.)),
                ),
        )
        .on_click(cx.listener(move |s, _, w, cx| {
            s.state.selection = index;
            s.open_item(target.clone(), w, cx);
        }))
    }

    fn collection_credits(&self, item: &Item, index: usize, cx: &mut Context<Self>) -> Option<Div> {
        let people = item.people.as_deref()?;
        let cast = people
            .iter()
            .filter(|person| person.kind.as_deref() == Some("Actor"))
            .take(3)
            .map(|person| person.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let director = people
            .iter()
            .find(|person| person.kind.as_deref() == Some("Director"));
        if cast.is_empty() && director.is_none() {
            return None;
        }
        let expanded = self.state.collection_credits.as_deref() == Some(item.id.as_str());
        let id = item.id.clone();
        Some(
            div()
                .mx_4()
                .border_t_1()
                .border_color(rgba(0xffffff20))
                .child(
                    pill(
                        ("collection-credits", index),
                        if expanded {
                            "Hide cast & crew"
                        } else {
                            "Cast & crew"
                        },
                        Some(if expanded { "\u{e70e}" } else { "\u{e70d}" }),
                        false,
                    )
                    .h(px(28.))
                    .px_2()
                    .mt_1()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.state.collection_credits = (!expanded).then(|| id.clone());
                        cx.notify();
                    })),
                )
                .when(expanded, |d| {
                    d.child(
                        div()
                            .h(px(CREDITS_HEIGHT))
                            .py_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(!cast.is_empty(), |d| {
                                d.child(label(cast, 13., BODY).line_clamp(1))
                            })
                            .children(director.map(|person| {
                                label(format!("Directed by {}", person.name), 13., BODY)
                                    .line_clamp(1)
                            })),
                    )
                }),
        )
    }

    fn collection_date(&self, item: &Item, horizontal: bool, next: bool) -> Div {
        let year = item
            .production_year
            .map(|year| year.to_string())
            .or_else(|| {
                item.premiere_date
                    .as_deref()
                    .and_then(|date| date.get(..4))
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Undated".into());
        div()
            .relative()
            .w_full()
            .h(px(TIMELINE_HEIGHT))
            .flex()
            .flex_col()
            .when(horizontal, |d| d.items_center())
            .child(
                label(year, 14., if next { UP_NEXT } else { BODY })
                    .font(tabular_font())
                    .line_height(px(21.)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(if horizontal { 22. } else { 5. }))
                    .when(horizontal, |d| d.left(relative(0.5)).ml(px(-5.)))
                    .when(!horizontal, |d| d.left(px(-VERTICAL_RAIL)))
                    .size(px(10.))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(if next { UP_NEXT } else { MUTED }))
                    .bg(rgb(if next { UP_NEXT } else { SURFACE })),
            )
    }

    pub(super) fn collection_page(&self, item: &Item, w: &Window, cx: &mut Context<Self>) -> Div {
        let layout = CollectionLayout::new(w.viewport_size());
        let titles = self.collection_members();
        let visible = self.collection_range(w);
        let next = remaining_films(titles).next().map(|item| item.id.as_str());
        let row_count = titles.len().div_ceil(layout.columns);
        let expanded = self.collection_expanded_row(&layout);
        let before = layout.row_offset(visible.start / layout.columns, expanded);
        let after = layout.row_offset(row_count, expanded)
            - layout.row_offset(visible.end.div_ceil(layout.columns), expanded);
        let horizontal = layout.columns > 1;
        let hero = self.collection_hero(item, &layout, w, cx);
        let mut rows = div().w(px(layout.width)).mx_auto().child(
            div()
                .h(px(SECTION_HEADING_HEIGHT))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(section_heading("In this collection", 24.))
                .when(!titles.is_empty(), |d| {
                    d.child(label("Release order", 13., MUTED))
                }),
        );
        if titles.is_empty() {
            rows = rows.child(self.empty(if self.busy {
                "Loading titles…"
            } else {
                "This collection has no titles."
            }));
        } else {
            rows = rows.child(div().h(px(before)));
            for (row, items) in titles[visible.clone()].chunks(layout.columns).enumerate() {
                let row_index = visible.start / layout.columns + row;
                let extra = if expanded == Some(row_index) {
                    CREDITS_HEIGHT
                } else {
                    0.
                };
                let height = layout.row_height() + extra;
                let mut line = div()
                    .relative()
                    .h(px(height))
                    .pb(px(CARD_GAP))
                    .flex()
                    .gap(px(CARD_GAP));
                if horizontal && items.len() > 1 {
                    line = line.child(
                        div()
                            .absolute()
                            .left(px(layout.card_width * 0.5))
                            .top(px(27.))
                            .w(px((items.len() - 1) as f32 * (layout.card_width + CARD_GAP)))
                            .h(px(1.))
                            .bg(rgba(0xffffff42)),
                    );
                } else if !horizontal {
                    line = line.pl(px(VERTICAL_RAIL));
                    if row_index + 1 < row_count {
                        line = line.child(
                            div()
                                .absolute()
                                .left(px(5.))
                                .top(px(10.))
                                .w(px(1.))
                                .h(px(height))
                                .bg(rgba(0xffffff42)),
                        );
                    }
                }
                for (column, child) in items.iter().enumerate() {
                    let index = visible.start + row * layout.columns + column;
                    let next = next == Some(child.id.as_str());
                    line = line.child(
                        div()
                            .w(px(layout.card_width))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .child(self.collection_date(child, horizontal, next))
                            .child(
                                div()
                                    .h(px(layout.art_height + CARD_COPY_HEIGHT + extra))
                                    .rounded(px(CARD_RADIUS))
                                    .overflow_hidden()
                                    .border_1()
                                    .bg(rgb(if next { 0x1c1819 } else { SURFACE }))
                                    .border_color(rgba(if next {
                                        (UP_NEXT << 8) | 0xec
                                    } else {
                                        0xffffff24
                                    }))
                                    .when(self.keyboard && index == self.state.selection, |d| {
                                        d.border_color(rgb(FOCUS))
                                    })
                                    .hover(|d| d.border_color(rgba(0xffffffaa)))
                                    .child(self.collection_title(child, index, next, &layout, cx))
                                    .children(self.collection_credits(child, index, cx)),
                            ),
                    );
                }
                rows = rows.child(line);
            }
            rows = rows.child(div().h(px(after)));
        }
        div().size_full().min_h_0().child(
            div()
                .id("collection-details")
                .track_scroll(&self.state.scroll)
                .size_full()
                .overflow_y_scroll()
                .child(hero)
                .child(rows.pb_3()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{CREDITS_HEIGHT, CollectionLayout, Item, remaining_films};
    use gpui::{px, size};

    #[test]
    fn collection_renders_a_bounded_run_of_cards_at_windowed_and_full_size() {
        for (width, height, columns) in [(700., 550., 1), (1024., 720., 2), (3072., 1680., 3)] {
            let layout = CollectionLayout::new(size(px(width), px(height)));
            assert_eq!(layout.columns, columns);
            assert_eq!(layout.art_height, layout.card_width * 9. / 16.);
            let offset = layout.rows_top() + layout.row_offset(40, None);
            let range = layout.visible(offset, height, 500, None);
            assert!(range.contains(&(40 * columns)));
            assert!(range.len() <= ((height / layout.row_height()).ceil() as usize + 5) * columns);
            assert_eq!(layout.visible(1e6, height, 500, None), 500..500);
        }
    }

    #[test]
    fn expanding_credits_adds_height_only_to_the_containing_row() {
        let layout = CollectionLayout::new(size(px(1024.), px(720.)));
        let plain_third = layout.row_offset(2, None);
        assert_eq!(layout.row_offset(1, Some(1)), layout.row_offset(1, None));
        assert_eq!(layout.row_offset(2, Some(1)), plain_third + CREDITS_HEIGHT);
        assert_eq!(layout.row_at(plain_third + 1., Some(1)), 1);
        assert_eq!(layout.row_at(plain_third + CREDITS_HEIGHT + 1., Some(1)), 2);
    }

    #[test]
    fn collection_resume_skips_watched_films_and_other_media_in_order() {
        let item = |id, kind, played, position| {
            serde_json::from_value::<Item>(serde_json::json!({
            "Id": id, "Type": kind, "Name": id, "UserData": {"Played": played, "PlaybackPositionTicks": position}
        })).unwrap()
        };
        let lineup = [
            item("watched", "Movie", true, 0),
            item("show", "Series", false, 0),
            item("resume", "Movie", false, 420_000_000),
            item("next", "Movie", false, 0),
        ];
        let expected: Vec<_> = remaining_films(&lineup)
            .map(|item| (item.id.as_str(), item.position()))
            .collect();
        assert_eq!(expected, [("resume", 420_000_000), ("next", 0)]);
    }
}
