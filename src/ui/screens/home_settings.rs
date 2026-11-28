use super::{
    settings::{group, section_card, section_stack, settings_columns, toggle},
    *,
};

impl Library {
    fn featured_settings(&self, cx: &mut Context<Self>) -> Div {
        use crate::preferences::{FeaturedMedia, FeaturedMode};
        let prefs = &self.prefs.home.featured;
        let choices = || div().flex().flex_wrap().gap_2();
        let modes = choices().children(
            [
                (FeaturedMode::ForYou, "For You"),
                (FeaturedMode::RecentlyAdded, "Recently Added"),
                (FeaturedMode::CurrentMix, "Current Mix"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (mode, name))| {
                let on = prefs.mode == mode;
                self.settings_button(
                    named_pill(
                        ("featured-mode", i),
                        name,
                        None,
                        on,
                        format!("{name}{}", if on { ", selected" } else { "" }),
                    ),
                    cx,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.prefs.home.featured.mode != mode {
                        s.prefs.home.featured.mode = mode;
                        s.change_featured(true, w, cx);
                    }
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
        let description = match prefs.mode {
            FeaturedMode::ForYou => {
                "Recommended · Picks from your favourites, watch history and feedback."
            }
            FeaturedMode::RecentlyAdded => "The newest additions to your movie and TV libraries.",
            FeaturedMode::CurrentMix => {
                "Alternates recently added movies, TV and Continue Watching."
            }
        };
        let mut controls = group()
            .child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(modes)
                    .child(label(description, 13., META))
                    .child(title("Content", 14.).mt_2())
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
        if prefs.mode == FeaturedMode::ForYou {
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
                        s.focus_page_button(("featured-mode", 0usize), w);
                    })),
                );
            }
        }
        section_card("Featured on Discover", controls)
    }

    pub(super) fn home_pin_libraries(&self) -> impl Iterator<Item = &Item> {
        self.libraries.iter().filter(|item| {
            !matches!(
                item.collection_type.as_deref(),
                Some("boxsets" | "playlists")
            )
        })
    }

    pub(super) fn home_settings(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let layout = &self.prefs.home.layout;
        let order = layout.shelf_order();
        let mut shelves = group();
        for (index, kind) in order.iter().copied().enumerate() {
            let visible = layout.visible(kind);
            let mut controls = div().flex_none().flex().items_center().gap_1().pr_2();
            for (direction, name, available) in [
                (-1, "Move up", index > 0),
                (1, "Move down", index + 1 < order.len()),
            ] {
                if available {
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
                            s.prefs.home.layout.move_shelf(kind, direction);
                            s.save_home(cx);
                            s.focus_page_button(kind.title(), w);
                        })),
                    );
                } else {
                    // Reserve the slot so switches and arrows align across all shelves.
                    controls = controls.child(div().flex_none().size(px(34.)));
                }
            }
            shelves = shelves.child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        self.settings_row(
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
                        })),
                    )
                    .child(controls),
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

        let mut shortcuts = section_stack()
            .child(self.featured_settings(cx))
            .child(section_card("Pinned shortcuts", pins));
        let reset = group().child(
            self.settings_row(
                cx,
                "reset-home",
                REFRESH,
                "Restore default layout",
                "",
                div(),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.prefs.home.layout = Default::default();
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
                        s.focus_page_button("reset-home", w);
                    })),
                );
            }
            shortcuts = shortcuts.child(section_card("Removed from Continue Watching", dismissed));
        }
        div()
            .w_full()
            .child(label("Changes apply to this profile.", 14., META).mb_4())
            .child(settings_columns(
                wide,
                section_stack()
                    .child(section_card("Shelves", shelves))
                    .child(reset),
                shortcuts,
            ))
    }
}
