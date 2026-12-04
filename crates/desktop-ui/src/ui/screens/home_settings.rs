use super::{
    settings::{group, section_stack, toggle},
    *,
};

struct DraggedShelf(ShelfKind);
impl Render for DraggedShelf {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        glass_panel(div())
            .px_3()
            .py_2()
            .child(title(self.0.title(), 14.))
    }
}

impl Library {
    fn featured_settings(&self, cx: &mut Context<Self>) -> Div {
        use crate::preferences::{FeaturedMedia, FeaturedMode};
        let prefs = &self.prefs.home.featured;
        let choices = || div().flex().flex_wrap().gap_2();
        let mut controls = group()
            .child(
                self.settings_row(
                    cx,
                    "rotation",
                    "\u{e91b}",
                    "Rotate featured titles",
                    "Cycle through featured titles on Discover",
                    toggle(self.rotate),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    if s.update_settings(cx, |settings| settings.rotate = !settings.rotate) {
                        s.dwell.reset();
                    }
                })),
            )
            .child(
                label(
                    "Choose any combination. Turn all three off to hide the banner.",
                    13.,
                    META,
                )
                .p_3(),
            )
            .children(
                [
                    (
                        FeaturedMode::ForYou,
                        "For You",
                        "\u{eb51}",
                        "Picks based on your favourites, watch history and feedback",
                    ),
                    (
                        FeaturedMode::RecentlyAdded,
                        "Recently Added",
                        "\u{e823}",
                        "The latest additions to your movie and TV libraries",
                    ),
                    (
                        FeaturedMode::CurrentMix,
                        "Current Mix",
                        "\u{e8b1}",
                        "A rotation of recent movies, TV and Continue Watching",
                    ),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (mode, name, glyph, description))| {
                    self.settings_row(
                        cx,
                        ("featured-mode", i),
                        glyph,
                        name,
                        description,
                        toggle(prefs.modes.contains(&mode)),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let modes = &mut s.prefs.home.featured.modes;
                        if !modes.remove(&mode) {
                            modes.insert(mode);
                        }
                        s.change_featured(mode == FeaturedMode::ForYou, w, cx);
                    }))
                }),
            );
        let media = choices().children(
            [
                (FeaturedMedia::All, "Movies and shows"),
                (FeaturedMedia::Movies, "Movies only"),
                (FeaturedMedia::Shows, "Shows only"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (media, name))| {
                let on = prefs.media == media;
                self.settings_button(
                    named_pill(
                        ("featured-media", i),
                        name,
                        None,
                        on,
                        format!("{name}{}", if on { ", selected" } else { "" }),
                    ),
                    cx,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.prefs.home.featured.media != media {
                        s.prefs.home.featured.media = media;
                        s.change_featured(true, w, cx);
                    }
                }))
            }),
        );
        controls = controls
            .child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(title("Content", 14.))
                    .child(media),
            )
            .child(
                self.settings_row(
                    cx,
                    "featured-continue",
                    PLAY,
                    "Include Continue Watching",
                    "Allow in-progress titles and next episodes in the banner",
                    toggle(prefs.include_continue),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.prefs.home.featured.include_continue =
                        !s.prefs.home.featured.include_continue;
                    s.change_featured(false, w, cx);
                })),
            );
        if prefs.modes.contains(&FeaturedMode::ForYou) {
            let mut genres: std::collections::BTreeSet<&str> = [
                "Action",
                "Adventure",
                "Animation",
                "Comedy",
                "Crime",
                "Documentary",
                "Drama",
                "Family",
                "Fantasy",
                "History",
                "Horror",
                "Mystery",
                "Romance",
                "Science Fiction",
                "Thriller",
                "War",
                "Western",
            ]
            .into_iter()
            .collect();
            genres.extend(
                self.shelves
                    .iter()
                    .flat_map(|s| &s.items)
                    .flat_map(|i| i.genres.iter().flatten())
                    .map(String::as_str),
            );
            genres.extend(prefs.genres.iter().map(String::as_str));
            let chips = choices().children(genres.into_iter().map(|g| {
                let on = prefs.genres.iter().any(|s| s == g);
                let genre = g.to_owned();
                self.settings_button(
                    named_pill(
                        SharedString::from(format!("featured-genre-{g}")),
                        genre.clone(),
                        None,
                        on,
                        format!("{g}{}", if on { ", selected" } else { "" }),
                    ),
                    cx,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    let selected = &mut s.prefs.home.featured.genres;
                    if selected.contains(&genre) {
                        selected.retain(|g| g != &genre);
                    } else {
                        selected.push(genre.clone());
                    }
                    s.change_featured(true, w, cx);
                }))
            }));
            controls = controls
                .child(
                    div()
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(title("Preferred genres", 14.))
                        .child(chips),
                )
                .child(
                    self.settings_row(
                        cx,
                        "featured-disc",
                        "\u{e958}",
                        "Prefer 4K HDR Blu-ray editions",
                        "Favour a UHD Blu-ray disc or remux when titles are equally relevant",
                        toggle(prefs.prefer_disc),
                    )
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.prefs.home.featured.prefer_disc = !s.prefs.home.featured.prefer_disc;
                        s.change_featured(false, w, cx);
                    })),
                );
        }
        for (hidden, list) in [(true, &prefs.hidden), (false, &prefs.more_like)] {
            for (idx, entry) in list.iter().enumerate() {
                let entry = entry.clone();
                controls = controls.child(
                    self.settings_row(
                        cx,
                        (
                            if hidden {
                                "featured-hidden"
                            } else {
                                "featured-feedback"
                            },
                            idx,
                        ),
                        REFRESH,
                        entry.name.clone(),
                        if hidden {
                            "Hidden from Featured"
                        } else {
                            "More like this"
                        },
                        label(
                            if hidden {
                                "Restore"
                            } else {
                                "Remove preference"
                            },
                            13.,
                            TEXT,
                        ),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let f = &mut s.prefs.home.featured;
                        if hidden {
                            f.hidden.retain(|e| e != &entry);
                        } else {
                            f.more_like.retain(|e| e != &entry);
                        }
                        s.home_undo = None;
                        s.change_featured(!hidden, w, cx);
                        if !hidden {
                            s.refresh_recommendations(w, cx);
                        }
                        s.focus_page_button(("featured-mode", 0usize), w, cx);
                    })),
                );
            }
        }
        self.settings_section("Featured on Discover", controls, cx)
    }

    pub(super) fn home_pin_libraries(&self) -> impl Iterator<Item = &Item> {
        self.libraries.iter().filter(|item| {
            !matches!(
                item.collection_type.as_deref(),
                Some("boxsets" | "playlists")
            )
        })
    }

    fn home_shelf_order(&self) -> Vec<ShelfKind> {
        self.prefs
            .home
            .layout
            .shelf_order()
            .into_iter()
            .filter(|k| {
                self.prefs.home.recommendations != crate::preferences::RecommendationMode::Jellyfin
                    || !k.ranked()
                    || *k == ShelfKind::BecauseYouWatched
            })
            .collect()
    }

    fn reorder_home(
        &mut self,
        kind: ShelfKind,
        target: ShelfKind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if kind == target {
            return;
        }
        self.prefs.home.layout.move_shelf_to(kind, target);
        let order = self.home_shelf_order();
        if let Some(index) = order.iter().position(|&k| k == kind) {
            self.state.settings_nav.shelf_announcement =
                format!("{}, {} of {}", kind.title(), index + 1, order.len());
        }
        self.save_home(cx);
        self.focus_page_button(kind.title(), w, cx);
    }

    pub(super) fn home_settings(&self, cx: &mut Context<Self>) -> Div {
        let layout = &self.prefs.home.layout;
        let order = self.home_shelf_order();
        let mut shelves = group();
        if !self.state.settings_nav.shelf_announcement.is_empty() {
            shelves = shelves.children(accessibility::status(
                &self.state.settings_nav.shelf_announcement,
            ));
        }
        for (index, kind) in order.iter().copied().enumerate() {
            let visible = self.prefs.home.shelf_visible(kind);
            let mut controls = div().flex_none().flex().items_center().gap_1().pr_2();
            for (direction, name, available) in [
                (-1, "Move up", index > 0),
                (1, "Move down", index + 1 < order.len()),
            ] {
                if available {
                    let target = order[index.checked_add_signed(direction).unwrap()];
                    let action = SharedString::from(format!("{name} {}", kind.title()));
                    controls = controls.child(
                        self.settings_button(
                            tip(
                                div()
                                    .id(action.clone())
                                    .size(px(34.))
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(rgba(REST_EDGE))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|d| {
                                        d.bg(rgba(HOVER_FILL)).border_color(rgba(HOVER_EDGE))
                                    })
                                    .active(|d| d.bg(rgba(PRESS_FILL)))
                                    .child(icon(
                                        if direction < 0 {
                                            "\u{e70e}"
                                        } else {
                                            "\u{e70d}"
                                        },
                                        13.,
                                    )),
                                action,
                            ),
                            cx,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.reorder_home(kind, target, w, cx);
                        })),
                    );
                } else {
                    // Reserve the slot so switches and arrows align across all shelves.
                    controls = controls.child(div().flex_none().size(px(34.)));
                }
            }
            let row_id = SharedString::from(format!("shelf-reorder-{kind:?}"));
            let scope = self.state.settings_nav.scope(row_id.clone().into(), cx);
            let shelf_toggle = self
                .settings_row(
                    cx,
                    kind.title(),
                    "\u{e8fd}",
                    kind.title(),
                    if kind == ShelfKind::HdrShowcase {
                        "4K HDR Blu-ray discs and remuxes"
                    } else if visible {
                        "Shown on Home"
                    } else {
                        "Hidden on Home"
                    },
                    toggle(visible),
                )
                .flex_1()
                .min_w_0()
                .w_auto()
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.toggle_home_shelf(kind, w, cx);
                }));
            shelves = shelves.child(
                div()
                    .id(row_id)
                    .track_focus(&scope)
                    .on_drag(kind, |kind, _, _, cx| cx.new(|_| DraggedShelf(*kind)))
                    .drag_over::<ShelfKind>(|d, _, _, _| d.bg(rgba(MICRO_FILL)))
                    .on_drop(cx.listener(move |s, from: &ShelfKind, w, cx| {
                        s.reorder_home(*from, kind, w, cx)
                    }))
                    .child(MotionFace {
                        active: false,
                        pointer: true,
                        focus: Some(scope),
                        duration: (0.1, 0.08),
                        draw: Box::new(move |t, _| {
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .child(shelf_toggle)
                                .child(controls.opacity(t))
                        }),
                    }),
            );
            if kind == ShelfKind::LiveNow && visible {
                shelves = shelves.child(
                    self.settings_row(
                        cx,
                        "home-live-sport",
                        "\u{e787}",
                        "Sport only",
                        "Limit Live Now to programmes marked as sport in the guide",
                        toggle(layout.live_sport_only),
                    )
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.prefs.home.layout.live_sport_only = !s.prefs.home.layout.live_sport_only;
                        for server in s.browse_servers() {
                            s.load_home_feed(
                                &server,
                                crate::jellyfin::federation::HomeFeed::Discovery(
                                    ShelfKind::LiveNow,
                                ),
                                w,
                                cx,
                            );
                        }
                        s.save_home(cx);
                    })),
                );
            }
        }

        let mut pins = group().child(
            self.settings_row(
                cx,
                "pin-favourites",
                "\u{eb51}",
                "Favourites",
                "",
                toggle(layout.pin_favourites),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.prefs.home.layout.pin_favourites = !s.prefs.home.layout.pin_favourites;
                s.save_home(cx);
            })),
        );
        for item in self.home_pin_libraries() {
            let id = item.id.clone();
            pins = pins.child(
                self.settings_row(
                    cx,
                    SharedString::from(format!("pin-library-{id}")),
                    "\u{e8b7}",
                    item.name.clone(),
                    "",
                    toggle(layout.pinned_libraries.contains(&id)),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    let pinned = &mut s.prefs.home.layout.pinned_libraries;
                    if pinned.contains(&id) {
                        pinned.retain(|entry| entry != &id);
                    } else {
                        pinned.push(id.clone());
                    }
                    s.save_home(cx);
                })),
            );
        }

        use crate::preferences::RecommendationMode::{PersonalAdditions, Personalised};
        let local = self.prefs.home.use_rustyfin();
        let mut modes = group().child(
            self.settings_row(
                cx,
                "use-rustyfin-recommendations",
                PLAY,
                "Use RustyFin recommendations",
                if local {
                    "Use watch history, favourites and thumbs ratings. Switch off to use Jellyfin."
                } else {
                    "Jellyfin supplies Because You Watched from this profile’s watch history."
                },
                toggle(local),
            )
            .on_click(cx.listener(|s, _, w, cx| {
                s.prefs.home.set_use_rustyfin(!s.prefs.home.use_rustyfin());
                s.refresh_recommendations(w, cx);
                s.save_home(cx);
            })),
        );
        if local {
            modes = modes.child(
                self.settings_row(
                    cx,
                    "prioritise-library-additions",
                    PLAY,
                    "Prioritise my library additions",
                    "Give the first three Top Picks to your newest eligible additions",
                    toggle(self.prefs.home.recommendations == PersonalAdditions),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.prefs.home.recommendations =
                        if s.prefs.home.recommendations == PersonalAdditions {
                            Personalised
                        } else {
                            PersonalAdditions
                        };
                    s.refresh_recommendations(w, cx);
                    s.save_home(cx);
                })),
            );
        }
        let mut shortcuts = section_stack()
            .child(self.featured_settings(cx))
            .child(self.settings_section("Pinned shortcuts", pins, cx));
        let reset = group().child(
            self.settings_row(
                cx,
                "reset-home",
                REFRESH,
                "Restore default layout",
                "",
                div(),
            )
            .on_click(cx.listener(|s, _, w, cx| {
                s.prefs.home.reset_layout();
                s.refresh_recommendations(w, cx);
                s.save_home(cx);
            })),
        );
        if !self.prefs.home.dismissed.is_empty() {
            let mut dismissed = group();
            for (index, title) in self.prefs.home.dismissed.iter().enumerate() {
                let title = title.clone();
                dismissed = dismissed.child(
                    self.settings_row(
                        cx,
                        ("restore-home-title", index),
                        REFRESH,
                        title.name.clone(),
                        "",
                        label("Restore", 13., TEXT),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.restore_continue(&title, cx);
                        s.focus_page_button("reset-home", w, cx);
                    })),
                );
            }
            shortcuts = shortcuts.child(self.settings_section(
                "Removed from Continue Watching",
                dismissed,
                cx,
            ));
        }
        section_stack()
            .child(label("Changes apply to this profile.", 14., META))
            .child(self.settings_section("Discover recommendations", modes, cx))
            .child(shortcuts)
            .child(self.settings_section("Shelves", shelves, cx))
            .child(reset)
    }
}
