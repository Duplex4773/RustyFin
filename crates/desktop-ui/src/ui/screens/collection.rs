use super::*;
use crate::jellyfin::Art;
use std::{collections::VecDeque, ops::Range, sync::Arc};

const ROW_HEIGHT: f32 = 132.;
const SECTION_HEADING_HEIGHT: f32 = 56.;

struct CollectionLayout {
    width: f32,
    hero_height: f32,
    columns: usize,
}

impl CollectionLayout {
    fn new(viewport: Size<Pixels>) -> Self {
        let width = (f32::from(viewport.width) - 2. * CONTENT_GUTTER).clamp(1., 1540.);
        Self {
            width,
            hero_height: (f32::from(viewport.height) * 0.66)
                .clamp(if width < 780. { 410. } else { 360. }, 640.),
            columns: if width >= 940. { 2 } else { 1 },
        }
    }

    fn rows_top(&self) -> f32 {
        self.hero_height + SECTION_HEADING_HEIGHT
    }

    fn visible(&self, offset: f32, viewport: f32, len: usize) -> Range<usize> {
        let relative_top = offset - self.rows_top();
        let first = ((relative_top / ROW_HEIGHT).floor() as usize).saturating_sub(2);
        let bottom = ((relative_top + viewport) / ROW_HEIGHT).ceil() as usize + 2;
        (first * self.columns).min(len)..(bottom * self.columns).min(len)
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
        )
    }

    pub(in crate::ui) fn visible_collection_members(&self, w: &Window) -> &[Item] {
        &self.collection_members()[self.collection_range(w)]
    }

    pub(in crate::ui) fn move_collection_selection(&mut self, key: &str, w: &Window) {
        let count = self.collection_members().len();
        if count == 0 {
            return;
        }
        let layout = CollectionLayout::new(w.viewport_size());
        let viewport = f32::from(w.viewport_size().height);
        let page =
            (((viewport - NAV_CLEARANCE) / ROW_HEIGHT).floor().max(1.) as usize) * layout.columns;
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
        let row_top = layout.rows_top() + (selected / layout.columns) as f32 * ROW_HEIGHT;
        let offset = -f32::from(self.state.scroll.offset().y);
        let target = offset
            .min(row_top - NAV_CLEARANCE)
            .max(row_top + ROW_HEIGHT - viewport);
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
                .filter_map(Item::landscape),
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
        let inset = (f32::from(w.viewport_size().width) * 0.045).clamp(CONTENT_GUTTER, 120.);
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if let Some(next) = next {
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
                            .max_w(px(710.))
                    }),
            )
            .child(actions)
            .children(next.map(|next| {
                label(format!("Next unwatched · {}", next.name), 13., BODY).line_clamp(1)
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
                            .top(px(NAV_CLEARANCE))
                            .h(px(layout.hero_height - NAV_CLEARANCE))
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
                    .top(px(NAV_CLEARANCE + 8.))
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
        } else if item.position() > 0 {
            Some("In progress")
        } else {
            None
        };
        let name: SharedString = format!(
            "{}. {}{}",
            index + 1,
            item.name,
            status.map_or(String::new(), |status| format!(", {status}"))
        )
        .into();
        let card_id = ("collection-title", index);
        let button = named_button(div().id(card_id), name);
        let button = accessibility::keyboard_focus(button, cx);
        button
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .cursor_pointer()
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(rgba(if next { 0xffffff66 } else { 0xffffff18 }))
            .bg(rgba(if next { 0xffffff15 } else { 0xffffff08 }))
            .hover(|d| d.bg(rgba(0xffffff22)).border_color(rgba(0xffffff66)))
            .when(self.keyboard && index == self.state.selection, |d| {
                d.border_color(rgb(FOCUS))
            })
            .child(
                label(
                    format!("{:02}", index + 1),
                    17.,
                    if next { TEXT } else { MUTED },
                )
                .flex_none()
                .w(px(28.)),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(relative(0.30))
                    .max_w(px(168.))
                    .h(px(92.))
                    .rounded_md()
                    .overflow_hidden()
                    .bg(rgb(SURFACE))
                    .when_some(self.artwork.get(item.landscape()), |d, image| {
                        d.child(img(image).size_full().object_fit(ObjectFit::Cover))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_1()
                    .child(title(item.name.clone(), 17.).line_clamp(2))
                    .children(
                        item.production_year
                            .map(|year| label(year.to_string(), 13., MUTED)),
                    )
                    .children(status.map(|text| {
                        label(text, 12., if next { TEXT } else { BODY })
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(rgba(if next { 0xffffff28 } else { 0xffffff12 }))
                    })),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                s.state.selection = index;
                s.open_item(target.clone(), w, cx);
            }))
    }

    pub(super) fn collection_page(&self, item: &Item, w: &Window, cx: &mut Context<Self>) -> Div {
        let layout = CollectionLayout::new(w.viewport_size());
        let titles = self.collection_members();
        let visible = self.collection_range(w);
        let next = remaining_films(titles).next().map(|item| item.id.as_str());
        let row_count = titles.len().div_ceil(layout.columns);
        let before = visible.start / layout.columns;
        let after = row_count - visible.end.div_ceil(layout.columns);
        let hero = self.collection_hero(item, &layout, w, cx);
        let mut rows = div().w(px(layout.width)).mx_auto().child(
            div()
                .h(px(SECTION_HEADING_HEIGHT))
                .flex()
                .items_center()
                .child(section_heading("In this collection", 24.)),
        );
        if titles.is_empty() {
            rows = rows.child(self.empty(if self.busy {
                "Loading titles…"
            } else {
                "This collection has no titles."
            }));
        } else {
            rows = rows.child(div().h(px(before as f32 * ROW_HEIGHT)));
            for (row, items) in titles[visible.clone()].chunks(layout.columns).enumerate() {
                let mut line = div().h(px(ROW_HEIGHT)).pb_3().flex().gap_3();
                for (column, child) in items.iter().enumerate() {
                    let index = visible.start + row * layout.columns + column;
                    line = line.child(self.collection_title(
                        child,
                        index,
                        next == Some(child.id.as_str()),
                        cx,
                    ));
                }
                if items.len() < layout.columns {
                    line = line.child(div().flex_1());
                }
                rows = rows.child(line);
            }
            rows = rows.child(div().h(px(after as f32 * ROW_HEIGHT)));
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
    use super::{CollectionLayout, Item, ROW_HEIGHT, remaining_films};
    use gpui::{px, size};

    #[test]
    fn collection_renders_a_bounded_run_of_cards_at_windowed_and_full_size() {
        for (width, height, columns) in [(700., 550., 1), (3072., 1680., 2)] {
            let layout = CollectionLayout::new(size(px(width), px(height)));
            assert_eq!(layout.columns, columns);
            let offset = layout.rows_top() + 40. * ROW_HEIGHT;
            let range = layout.visible(offset, height, 500);
            assert!(range.contains(&(40 * columns)));
            assert!(range.len() <= (height / ROW_HEIGHT).ceil() as usize * columns + 4 * columns);
            assert_eq!(layout.visible(1e6, height, 500), 500..500);
        }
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
