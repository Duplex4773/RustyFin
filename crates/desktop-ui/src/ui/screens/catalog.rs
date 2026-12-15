use super::*;
use std::ops::Range;

const INDEX_WIDTH: f32 = 24.;

impl CatalogGrid {
    pub(in crate::ui) fn for_wall(
        w: &Window,
        screen: &Screen,
        size: PosterSize,
        side: f32,
    ) -> Self {
        let available = f32::from(w.viewport_size().width)
            - side
            - 2. * CONTENT_GUTTER
            - if screen.alphabetical() {
                INDEX_WIDTH
            } else {
                0.
            };
        if screen.collection_gallery() {
            let target = match size {
                PosterSize::Small => 275.,
                PosterSize::Medium => 350.,
                PosterSize::Large => 445.,
            };
            return Self::fit(available, w.scale_factor(), target, 10);
        }
        if screen.spotlight() {
            let target = match size {
                PosterSize::Small => 112.,
                PosterSize::Medium => 145.,
                PosterSize::Large => 185.,
            };
            return Self::fit(available, w.scale_factor(), target, 28);
        }
        Self::wall_fit(available, w.scale_factor(), size)
    }

    pub(super) fn wall_fit(available: f32, scale: f32, size: PosterSize) -> Self {
        let (target_width, max_columns) = match size {
            // Preserve the seven-column windowed grid and 20-column 4K grid.
            PosterSize::Small => (139., 20),
            PosterSize::Medium => (192., 15),
            PosterSize::Large => (254., 11),
        };
        Self::fit(available, scale, target_width, max_columns)
    }
}

// UniformList also asks for a sample row during measurement. Its decoration receives
// only the rows actually presented, including on the first frame after a scroll or Back.
struct VisibleRows {
    view: WeakEntity<Library>,
    layout: CatalogGrid,
}

impl UniformListDecoration for VisibleRows {
    fn compute(
        &self,
        rows: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        _: Pixels,
        _: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let _ = self.view.update(cx, |s, cx| {
            let wall = &mut s.state.wall;
            let columns = self.layout.columns;
            let visible =
                rows.start * columns..(rows.end * columns).min(wall.pages.total.unwrap_or(0));
            if wall.visible != visible
                || wall.card_width != self.layout.card_width
                || wall.columns != columns
            {
                wall.needs_prefetch = true;
                wall.visible = visible;
                wall.columns = columns;
                wall.card_width = self.layout.card_width;
                cx.notify();
            }
        });
        div().into_any_element()
    }
}

impl Library {
    pub(super) fn catalog_wall(&self, q: &CatalogQuery, w: &Window, cx: &mut Context<Self>) -> Div {
        let alphabet = self.state.screen.alphabetical();
        let layout = CatalogGrid::for_wall(
            w,
            &self.state.screen,
            self.prefs.poster_size,
            self.state.wall.gallery_width,
        );
        let wall = &self.state.wall;
        let mut body = div().flex_1().min_h_0().flex().flex_col();
        if let Some(error) = wall.page_error.as_ref().or(wall.index_error.as_ref()) {
            let retry = pill("retry-catalog", "Retry", Some(REFRESH), false).on_click(cx.listener(
                |s, _, w, cx| {
                    if s.is_offline(None) {
                        s.state.wall.invalidate();
                        s.retry_offline_connection(w, cx);
                    } else {
                        s.state.wall.page_error = None;
                        s.state.wall.index_error = None;
                    }
                    cx.notify();
                },
            ));
            if wall.pages.total.unwrap_or(0) == 0 {
                return body.child(div().px(px(CONTENT_GUTTER)).child(empty_scene(
                    "This library is unavailable",
                    error.clone(),
                    div().child(retry).child(discover_action(cx)),
                )));
            }
            body = body.child(
                div()
                    .px(px(CONTENT_GUTTER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(label(error.clone(), 13., MUTED))
                    .child(retry),
            );
        }
        let total = wall.pages.total.unwrap_or(0);
        if total == 0 {
            if wall.pages.total.is_none() {
                return body.child(label("Loading…", 15., MUTED).px(px(CONTENT_GUTTER)).py_5());
            }
            return body.child(div().px(px(CONTENT_GUTTER)).child(empty_scene(
                "No titles match this view",
                "Try a different filter or explore another part of your library.",
                div().child(discover_action(cx)),
            )));
        }
        let square = matches!(q.kind, "MusicArtist" | "MusicAlbum" | "Audio");
        let square = square
            && matches!(
                self.state.screen,
                Screen::Library(Tab::Browse | Tab::Recommended, _)
            );
        let gallery = self.state.screen.collection_gallery();
        let image_height = if gallery {
            box_sets::cover_height(layout.card_width)
        } else {
            (layout.card_width * if square { 1. } else { 1.5 }).round()
        };
        let row_height = if gallery {
            image_height + box_sets::CAPTION_AND_STACK
        } else {
            image_height + CARD_CAPTION_HEIGHT + 2. + POSTER_HEADROOM
        };
        if wall.gallery_width == 0.
            && self.catalog_preview_visible()
            && !self.state.screen.spotlight()
        {
            // A short gallery's tray sits immediately below its last row.
            // Longer libraries keep the tray visible as the wall scrolls.
            body = body.max_h(px(total.div_ceil(layout.columns) as f32 * row_height));
        }
        if !wall.visible.is_empty()
            && (wall.card_width != layout.card_width || wall.columns != layout.columns)
        {
            let (anchor, strategy) = if wall.visible.contains(&self.state.selection) {
                (self.state.selection, ScrollStrategy::Center)
            } else {
                (wall.visible.start, ScrollStrategy::Top)
            };
            wall.scroll
                .scroll_to_item_strict(anchor / layout.columns, strategy);
        }
        let view = cx.entity();
        let list = uniform_list(
            "catalog-wall",
            total.div_ceil(layout.columns),
            move |rows: Range<usize>, _, _| {
                rows.map(|row| {
                    // The row dimensions are already known. UniformList measures a
                    // sample twice per frame. Only construct posters for painted rows.
                    let view = view.clone();
                    canvas(
                        move |bounds, w, cx| {
                            let start = row * layout.columns;
                            let mut line = view
                                .update(cx, |s, cx| {
                                    s.catalog_row(
                                        start..(start + layout.columns).min(total),
                                        layout,
                                        image_height,
                                        w,
                                        cx,
                                    )
                                })
                                .into_any_element();
                            line.prepaint_as_root(bounds.origin, bounds.size.into(), w, cx);
                            line
                        },
                        |_, mut line, w, cx| line.paint(w, cx),
                    )
                    .w_full()
                    .h(px(row_height))
                })
                .collect()
            },
        )
        .track_scroll(&wall.scroll)
        .with_decoration(VisibleRows {
            view: cx.weak_entity(),
            layout,
        })
        .h_full()
        .flex_1()
        .min_w_0();
        body.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(list)
                .when(wall.gallery_width > 0., |d| {
                    d.child(self.poster_inspector(w, cx))
                })
                .when(alphabet, |d| d.child(self.alphabet_rail(q.descending, cx))),
        )
    }

    // Give the pointer time to cross intervening posters on its way to Play.
    // Keyboard focus and clicks remain immediate.
    fn preview_poster(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.state.selection == index
            || self
                .state
                .wall
                .preview_pending
                .as_ref()
                .is_some_and(|(i, _)| *i == index)
        {
            return;
        }
        let task = cx.spawn_in(w, async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(110))
                .await;
            let _ = view.update(cx, |s, cx| {
                let wall = &mut s.state.wall;
                wall.preview_pending = None;
                if wall.gallery_width > 0.
                    && wall.visible.contains(&index)
                    && wall.item(index).is_some()
                {
                    s.state.selection = index;
                    wall.needs_prefetch = true;
                    wall.rail_focus = None;
                    s.keyboard = false;
                    cx.notify();
                }
            });
        });
        self.state.wall.preview_pending = Some((index, task));
    }

    fn catalog_row(
        &self,
        indices: Range<usize>,
        layout: CatalogGrid,
        image_height: f32,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let focused = self.keyboard && self.focus.is_focused(w);
        let animate = scrolling::animations_enabled(cx);
        let preview = self.catalog_preview_visible();
        let opens_details = match &self.state.screen {
            Screen::Library(Tab::Collections, _) | Screen::Downloads => true,
            Screen::Library(Tab::Browse, query) => {
                query.favorites || matches!(query.kind, "Movie" | "Series" | "BoxSet")
            }
            _ => false,
        };
        let side = self.state.wall.gallery_width > 0.;
        let click_selects_preview = preview && !opens_details && !side;
        let mut line = div()
            .size_full()
            .flex()
            .px(px(CONTENT_GUTTER))
            .gap(px(CATALOG_GAP));
        for i in indices {
            line = if let Some(item) = self.state.wall.item(i) {
                let id = ("poster", i).into();
                let selected = (focused
                    || side
                    || (preview && self.state.screen.library_pick_kind().is_none()))
                    && self.state.selection == i;
                let card = if self.state.screen.collection_gallery() {
                    self.box_set_card(item, layout.card_width, selected, id, cx)
                } else {
                    let mut face = self.catalog_face(
                        item,
                        layout.card_width,
                        layout.poster,
                        selected,
                        cx.listener(move |s, _, w, cx| {
                            cx.stop_propagation();
                            if let Some(item) = s.state.wall.item(i).cloned() {
                                s.play_item(item, w, cx);
                            }
                        }),
                    );
                    face = face.children(self.card_format_strip(item, &id, layout.card_width, cx));
                    let origin = CoverOrigin::Browse(i);
                    card_frame(face, layout.card_width, id).when(
                        animate && (preview || matches!(item.kind.as_str(), "Movie" | "Series")),
                        |card| {
                            card.relative().child(self.state.cover_anchors.measure(
                                origin,
                                catalog_poster::image_height(item, layout.card_width),
                            ))
                        },
                    )
                };
                line.child(
                    accessibility::poster_button(
                        card,
                        item,
                        accessibility::Poster::Browse(i),
                        focused && self.state.selection == i,
                        || self.card_formats(item),
                    )
                    .when(
                        self.formats.expanded.is_none()
                            && item.name.chars().count() as f32 * CARD_TITLE_SIZE * 0.55
                                > layout.card_width,
                        |card| {
                            let name = item.name.clone();
                            card.tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                        },
                    )
                    .when(side, |card| {
                        card.on_hover(cx.listener(move |s, inside, _, _| {
                            if !inside
                                && s.state
                                    .wall
                                    .preview_pending
                                    .as_ref()
                                    .is_some_and(|(index, _)| *index == i)
                            {
                                s.state.wall.preview_pending = None;
                            }
                        }))
                        .on_mouse_move(cx.listener(move |s, _, w, cx| s.preview_poster(i, w, cx)))
                    })
                    .when(!matches!(self.state.screen, Screen::Downloads), |card| {
                        card.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |s, _, w, cx| {
                                if let Some(item) = s.state.wall.item(i).cloned() {
                                    s.open_organizer(item, w, cx);
                                    cx.stop_propagation();
                                }
                            }),
                        )
                    })
                    .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                        if click_selects_preview && e.click_count() == 1 && !e.is_keyboard() {
                            s.state.selection = i;
                            s.state.wall.rail_focus = None;
                            s.state.wall.needs_prefetch = true;
                            s.focus.focus(w, cx);
                            cx.notify();
                        } else if let Some(item) = s.state.wall.item(i).cloned() {
                            s.open_item(item, w, cx);
                        }
                    })),
                )
            } else {
                line.child(
                    div()
                        .flex_none()
                        .w(px(layout.card_width))
                        .mt(px(POSTER_HEADROOM))
                        .h(px(image_height))
                        .rounded(px(8.))
                        .bg(rgb(SURFACE)),
                )
            };
        }
        line
    }

    fn alphabet_rail(&self, descending: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let wall = &self.state.wall;
        let at = if self.keyboard && wall.visible.contains(&self.state.selection) {
            self.state.selection
        } else {
            wall.visible.start
        };
        let active = wall
            .item(at)
            .map(|i| crate::jellyfin::catalog_initial(i.sort_name.as_deref(), &i.name));
        let mut letters: Vec<_> = std::iter::once('#').chain('A'..='Z').collect();
        if descending {
            letters.reverse();
        }
        div()
            .id("catalog-alphabet")
            .w(px(INDEX_WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .track_scroll(&wall.rail_scroll)
            .overflow_y_scroll()
            .bg(rgb(SURFACE))
            .rounded_lg()
            .children(letters.into_iter().map(|letter| {
                let available = wall.pages.letters.contains_key(&letter);
                let focused = wall.rail_focus == Some(letter);
                div()
                    .id(("catalog-initial", letter as usize))
                    .flex_1()
                    .min_h(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if focused {
                        BG
                    } else if available {
                        BODY
                    } else {
                        0x686b71
                    }))
                    .when(!focused && active == Some(letter), |d| {
                        d.bg(rgb(SELECTED)).text_color(rgb(TEXT))
                    })
                    .when(focused, |d| d.bg(rgb(FOCUS)))
                    .child(letter.to_string())
                    .when(available, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(rgb(ACTIVE)).text_color(rgb(TEXT)))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.jump_to_letter(letter, w, cx)),
                            )
                    })
            }))
    }
}
