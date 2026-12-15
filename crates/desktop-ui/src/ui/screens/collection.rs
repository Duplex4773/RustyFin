use super::*;
mod progress;
mod spotlight;
use crate::jellyfin::Art;
pub(super) use progress::{CollectionStats, progress_track};
use progress::{duration, fraction};
use std::{collections::VecDeque, ops::Range};

const SECTION_HEADING_HEIGHT: f32 = 56.;
const TIMELINE_HEIGHT: f32 = 44.;
const CARD_RADIUS: f32 = 14.;
const CARD_GAP: f32 = 16.;
const VERTICAL_RAIL: f32 = 24.;
const CARD_COPY_HEIGHT: f32 = 218.;
const CREDITS_HEIGHT: f32 = 56.;
const UP_NEXT: u32 = 0xffb572;

struct CollectionLayout {
    width: f32,
    hero_height: f32,
    columns: usize,
    card_width: f32,
    art_height: f32,
    spotlight: bool,
    split: bool,
}

impl CollectionLayout {
    fn new(viewport: Size<Pixels>) -> Self {
        let available = (f32::from(viewport.width) - 2. * CONTENT_GUTTER).clamp(1., 1910.);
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
            hero_height: (f32::from(viewport.height) * 0.48)
                .clamp(if width < 780. { 494. } else { 456. }, 690.),
            columns,
            card_width,
            art_height: card_width * 9. / 16.,
            spotlight: false,
            split: false,
        }
    }

    fn rows_top(&self) -> f32 {
        if self.spotlight {
            if self.split { 0. } else { self.hero_height }
        } else {
            self.hero_height + SECTION_HEADING_HEIGHT
        }
    }

    fn row_height(&self) -> f32 {
        if self.spotlight {
            spotlight::ROW_HEIGHT
        } else {
            TIMELINE_HEIGHT + self.art_height + CARD_COPY_HEIGHT + CARD_GAP
        }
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
                        rustyfin_core::jellyfin::catalog_cache::View::Children {
                            item: &full.id,
                            season: None,
                        },
                        0,
                        &page,
                    );
                }
                Ok((full, page))
            },
            |s, (item, page), w, cx| {
                s.state.screen = Screen::Detail(Box::new(item), None);
                s.select_collection_member(&page.items, w);
                Self::receive_page(s, page, w, cx)
            },
        );
    }

    pub(in crate::ui) fn select_collection_member(&mut self, items: &[Item], w: &Window) {
        let opening = self.collection_members().is_empty();
        self.state.selection = self
            .collection_members()
            .get(self.state.selection)
            .and_then(|old| items.iter().position(|i| i.id == old.id))
            .or_else(|| items.iter().position(|i| i.kind == "Movie" && !watched(i)))
            .unwrap_or(0);
        if opening {
            self.reveal_spotlight_selection(w);
        }
    }

    fn reveal_spotlight_selection(&self, w: &Window) {
        // The split list scrolls separately. Keep one preceding film in view.
        // Stacked layouts should still open on the preview itself.
        if self.prefs.appearance.collection_spotlight
            && CollectionLayout::spotlight(w.viewport_size()).split
        {
            let offset = self.state.selection.saturating_sub(1) as f32 * spotlight::ROW_HEIGHT;
            self.state.scroll.set_offset(point(px(0.), px(-offset)));
        }
    }

    fn collection_layout(&self, w: &Window) -> CollectionLayout {
        if self.prefs.appearance.collection_spotlight && !self.collection_members().is_empty() {
            CollectionLayout::spotlight(w.viewport_size())
        } else {
            CollectionLayout::new(w.viewport_size())
        }
    }

    fn collection_members(&self) -> &[Item] {
        self.state
            .page
            .as_ref()
            .map(|page| page.items.as_slice())
            .unwrap_or_default()
    }

    pub(in crate::ui) fn collection_range(&self, w: &Window) -> Range<usize> {
        let layout = self.collection_layout(w);
        layout.visible(
            -f32::from(self.state.scroll.offset().y),
            f32::from(w.viewport_size().height),
            self.collection_members().len(),
            self.collection_expanded_row(&layout),
        )
    }

    fn collection_expanded_row(&self, layout: &CollectionLayout) -> Option<usize> {
        if layout.spotlight {
            return None;
        }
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
        let layout = self.collection_layout(w);
        let viewport = f32::from(self.state.scroll.bounds().size.height).max(1.);
        let nav_clearance = if layout.spotlight {
            0.
        } else {
            NavSize::for_width(w.viewport_size().width).clearance()
        };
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
        self.formats.expanded = None;
        self.state.wheel_motion = None;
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

    pub(super) fn collection_hero_key(&self, item: &Item, w: &Window) -> Option<Art> {
        let members = self.collection_members();
        let candidates = members.get(self.state.selection).into_iter().chain([item]);
        candidates
            .clone()
            .filter(|i| i.art(ArtKind::Backdrop).is_some())
            .filter_map(|i| marquee_art(i, w))
            .chain(candidates.filter_map(|i| i.art(ArtKind::LargePoster)))
            .find(|art| !self.artwork.failed(art))
    }

    fn collection_accent(&self) -> Rgba {
        if self.prefs.appearance.artwork_accent_colours
            && let Some(colours) = self.artwork.glass.surface_colours()
        {
            return colours.accent;
        }
        rgb(UP_NEXT)
    }

    fn collection_backdrop(&self, layout: &CollectionLayout, w: &Window) -> Div {
        let viewport = w.viewport_size();
        let black = ARTWORK_HERO_BG << 8;
        let banner = size(viewport.width, px(layout.hero_height));
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(rgb(ARTWORK_HERO_BG))
            .children(self.artwork.marquee_layers().map(|(image, alpha)| {
                // In the split layout keep the image's focal area left of the list.
                let art = if layout.split {
                    let width = viewport.width * 0.70;
                    let height = (width * 0.64).min(viewport.height * 0.90);
                    let poster = image.size(0).width < image.size(0).height;
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(width)
                        .h(height)
                        .overflow_hidden()
                        .child(img(image).size_full().object_fit(if poster {
                            ObjectFit::Contain
                        } else {
                            ObjectFit::Cover
                        }))
                        .child(coat(90., black, black | 255, 0.75, 1.))
                        .child(coat(180., black, black | 255, 0.47, 1.))
                } else {
                    Self::marquee_layer(image, if layout.spotlight { viewport } else { banner })
                };
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgb(ARTWORK_HERO_BG))
                    .opacity(alpha)
                    .child(art)
            }))
            .child(
                self.artwork
                    .glass
                    .hero_finish(self.prefs.home.featured.background),
            )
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

    fn collection_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let active = self.prefs.appearance.collection_spotlight;
        let mut choices = div()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded_full()
            .bg(rgba(0x07090ec7));
        for (spotlight, name) in [(false, "Release timeline"), (true, "Film spotlight")] {
            choices = choices.child(pill(name, name, None, active == spotlight).px_3().on_click(
                cx.listener(move |s, _, w, cx| {
                    if active == spotlight {
                        return;
                    }
                    s.prefs.appearance.collection_spotlight = spotlight;
                    s.state.collection_credits = None;
                    s.formats.expanded = None;
                    s.state.scroll = ScrollHandle::new();
                    s.reveal_spotlight_selection(w);
                    s.state.wheel_motion = None;
                    s.focus.focus(w, cx);
                    s.save_preferences(cx);
                }),
            ));
        }
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                artwork_control(glyph_button("Back", BACK))
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            )
            .when(!self.collection_members().is_empty(), |d| d.child(choices))
    }

    fn collection_stats(&self) -> Div {
        let stats = CollectionStats::new(self.collection_members());
        let mut parts = vec![stats.count(), stats.caption()];
        parts.extend(stats.marathon());
        parts.retain(|p| !p.is_empty());
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .child(label(parts.join("  ·  "), 14., BODY).line_clamp(2))
            .when(!stats.progress.is_empty(), |d| {
                d.child(progress_track(&stats.progress, self.collection_accent()).w(px(255.)))
            })
    }

    fn collection_actions(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let mut actions = div().flex().items_center().flex_wrap().gap_2();
        if let Some(f) = self.collection_members().get(self.state.selection) {
            if f.playable() {
                actions = actions.child(self.play_button(f, cx));
            }
            let target = f.clone();
            actions = actions.child(
                pill("member-details", "Details", None, false)
                    .on_click(cx.listener(move |s, _, w, cx| s.open_item(target.clone(), w, cx))),
            );
        }
        if let Some(next) = remaining_films(self.collection_members())
            .next()
            .filter(|f| self.can_play_title(f))
        {
            let name = if next.position() > 0
                || self
                    .collection_members()
                    .iter()
                    .any(|f| f.kind == "Movie" && watched(f))
            {
                "Continue collection"
            } else {
                "Start collection"
            };
            let hint = format!("Play unwatched films from {}", next.name);
            actions = actions.child(
                pill("continue-collection", name, None, false)
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .on_click(cx.listener(|s, _, w, cx| s.continue_collection(w, cx))),
            );
        }
        actions.children(self.secondary_actions(item, cx))
    }

    fn select_film(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.state.selection = index;
        self.formats.expanded = None;
        self.state.wheel_motion = None;
        self.focus.focus(w, cx);
        if !self.collection_layout(w).split {
            self.state.scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    fn collection_hero(
        &self,
        item: &Item,
        layout: &CollectionLayout,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let nav_clearance = NavSize::for_width(w.viewport_size().width).clearance();
        let inset = ((f32::from(w.viewport_size().width) - layout.width) / 2.).max(CONTENT_GUTTER);
        let selected = self.collection_members().get(self.state.selection);
        let copy = div()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .child(self.wordmark(item, (layout.width * 0.40).clamp(210., 490.), 84.))
            .when(self.state.page.is_some(), |d| {
                d.child(self.collection_stats())
            })
            .when_some(
                item.overview.as_ref().filter(|t| !t.trim().is_empty()),
                |d, text| {
                    d.child(
                        label(text.clone(), 15., BODY)
                            .line_height(px(21.))
                            .line_clamp(2)
                            .text_ellipsis()
                            .max_w(px(690.)),
                    )
                },
            )
            .when_some(selected, |d, f| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .w_full()
                        .child(title(f.name.clone(), 18.).min_w_0().truncate())
                        .children(self.format_control(f, &"collection-hero".into(), None, cx)),
                )
            })
            .child(self.collection_actions(item, cx));
        div()
            .relative()
            .w_full()
            .h(px(layout.hero_height))
            .overflow_hidden()
            .child(self.collection_backdrop(layout, w))
            .child(
                div()
                    .absolute()
                    .top(px(nav_clearance + 8.))
                    .left(px(inset))
                    .right(px(inset))
                    .child(self.collection_toolbar(cx)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(20.))
                    .left(px(inset))
                    .right(px(inset))
                    .child(copy),
            )
    }

    fn film_number(&self, index: usize, size: f32) -> Div {
        let tint = self.collection_accent();
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .bg(linear_gradient(
                135.,
                linear_color_stop(Rgba { a: 0.16, ..tint }, 0.),
                linear_color_stop(rgba(0x00000026), 1.),
            ))
            .child(title(format!("{:02}", index + 1), size).text_color(tint))
    }

    fn collection_title(
        &self,
        item: &Item,
        index: usize,
        next: bool,
        layout: &CollectionLayout,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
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
        if let Some(runtime) = item.run_time_ticks.filter(|t| *t > 0) {
            meta = meta.child(label(duration(runtime), 13., BODY));
            if !watched(item) && item.position() > 0 && item.position() < runtime {
                meta = meta.child(label(
                    format!("·  {} left", duration(runtime - item.position())),
                    13.,
                    BODY,
                ));
            }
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
        let id: ElementId = ("collection-title", index).into();
        let progress = fraction(item);
        let image = self.artwork.get(collection_still(item));
        let art = div()
            .rounded_t(inner_radius)
            .relative()
            .w_full()
            .h(px(layout.art_height))
            .flex_none()
            .overflow_hidden()
            .bg(rgb(SURFACE))
            .when(image.is_none(), |d| {
                d.child(self.film_number(index, 46.).rounded_t(inner_radius))
            })
            .when_some(image, |d, image| {
                d.child(
                    img(image.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded_t(inner_radius)
                        .object_fit(if image.size(0).width < image.size(0).height {
                            ObjectFit::Contain
                        } else {
                            ObjectFit::Cover
                        }),
                )
            })
            .when(self.state.selection != index, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_t(inner_radius)
                        .bg(rgba(0x00000030)),
                )
            })
            .children(self.card_format_strip(item, &id, layout.card_width, cx))
            .when(progress > 0., |d| {
                d.child(
                    progress_track(&[progress], self.collection_accent())
                        .absolute()
                        .bottom(px(6.))
                        .left(px(10.))
                        .right(px(10.)),
                )
            })
            .children(
                self.downloaded_badge(item)
                    .map(|badge| badge.absolute().right(px(12.)).top(px(12.))),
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
        accessibility::keyboard_focus(named_button(div().id(id), format!("Select {name}")), cx)
            .w_full()
            .cursor_pointer()
            .child(art)
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .h(px(CARD_COPY_HEIGHT - 48.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        title(item.name.clone(), 21.)
                            .line_height(px(25.))
                            .line_clamp(2)
                            .text_ellipsis(),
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
                        .line_clamp(4)
                        .text_ellipsis(),
                    ),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                s.select_film(index, w, cx);
            }))
    }

    fn collection_credits(&self, item: &Item, index: usize, cx: &mut Context<Self>) -> Div {
        let people = item.people.as_deref().unwrap_or_default();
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
        let has_credits = !cast.is_empty() || director.is_some();
        let target = item.clone();
        let expanded = self.state.collection_credits.as_deref() == Some(item.id.as_str());
        let id = item.id.clone();
        div()
            .mx_4()
            .border_t_1()
            .border_color(rgba(0xffffff20))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        pill(("film-details", index), "Details", None, false)
                            .h(px(28.))
                            .px_2()
                            .mt_1()
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.state.selection = index;
                                s.open_item(target.clone(), w, cx);
                            })),
                    )
                    .when(has_credits, |d| {
                        d.child(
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
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.state.collection_credits = (!expanded).then(|| id.clone());
                                    cx.notify();
                                },
                            )),
                        )
                    }),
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
                            d.child(label(cast, 13., BODY).truncate())
                        })
                        .children(director.map(|person| {
                            label(format!("Directed by {}", person.name), 13., BODY).truncate()
                        })),
                )
            })
    }

    fn collection_date(&self, item: &Item, horizontal: bool, selected: bool) -> Div {
        let year = item
            .collection_year()
            .map(|y| y.to_string())
            .unwrap_or_else(|| "Undated".into());
        div()
            .relative()
            .w_full()
            .h(px(TIMELINE_HEIGHT))
            .flex()
            .flex_col()
            .when(horizontal, |d| d.items_center())
            .child(
                label(year, 14., BODY)
                    .when(selected, |d| d.text_color(self.collection_accent()))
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
                    .border_color(if selected {
                        self.collection_accent()
                    } else {
                        rgb(MUTED)
                    })
                    .bg(if selected {
                        self.collection_accent()
                    } else {
                        rgb(SURFACE)
                    }),
            )
    }

    pub(super) fn collection_page(&self, item: &Item, w: &Window, cx: &mut Context<Self>) -> Div {
        let layout = self.collection_layout(w);
        let titles = self.collection_members();
        if layout.spotlight {
            return self.film_spotlight(item, &layout, w, cx);
        }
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
                .when(!titles.is_empty(), |d| {
                    d.child(section_heading("Release timeline", 24.))
                        .child(label("Select a title to preview", 13., MUTED))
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
                            .child(self.collection_date(
                                child,
                                horizontal,
                                index == self.state.selection,
                            ))
                            .child(
                                div()
                                    .h(px(layout.art_height + CARD_COPY_HEIGHT + extra))
                                    .rounded(px(CARD_RADIUS))
                                    .overflow_hidden()
                                    .border_1()
                                    .bg(rgba(0x12151ae6))
                                    .border_color(if index == self.state.selection {
                                        self.collection_accent()
                                    } else {
                                        rgba(0xffffff24)
                                    })
                                    .when(self.keyboard && index == self.state.selection, |d| {
                                        d.border_color(rgb(FOCUS))
                                    })
                                    .hover(|d| d.border_color(rgba(0xffffffaa)))
                                    .child(self.collection_title(child, index, next, &layout, cx))
                                    .child(self.collection_credits(child, index, cx)),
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
    fn spotlight_keeps_long_lists_bounded_beside_or_below_the_feature() {
        let wide = CollectionLayout::spotlight(size(px(3072.), px(1600.)));
        let compact = CollectionLayout::spotlight(size(px(840.), px(640.)));
        assert!(wide.split);
        assert_eq!(wide.rows_top(), 0.);
        assert!(!compact.split);
        assert!(compact.rows_top() > 0.);
        for layout in [wide, compact] {
            let offset = layout.rows_top() + 100. * layout.row_height();
            let visible = layout.visible(offset, 920., 1000, None);
            assert!(visible.contains(&100));
            assert!(visible.len() <= 14);
            assert_eq!(layout.visible(offset, 920., 3, None), 3..3);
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
