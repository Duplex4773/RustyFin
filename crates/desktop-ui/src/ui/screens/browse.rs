use super::*;
use gpui_component::menu::PopupMenu;

const VIEWS: [(Tab, &str); 4] = [
    (Tab::Recommended, "Recommended"),
    (Tab::Browse, "Browse"),
    (Tab::Collections, "Collections"),
    (Tab::Playlists, "Playlists"),
];
const SORTS: [((&str, bool), &str); 4] = [
    (("SortName", false), "Title A–Z"),
    (("SortName", true), "Title Z–A"),
    (("DateCreated", true), "Recently added"),
    (("CommunityRating", true), "Highest rated"),
];
const KINDS: [(&str, &str); 10] = [
    ("Movie", "Movies"),
    ("Series", "TV shows"),
    ("Episode", "Episodes"),
    ("MusicAlbum", "Albums"),
    ("MusicArtist", "Artists"),
    ("Audio", "Songs"),
    ("MusicVideo", "Music videos"),
    ("Folder", "Folders"),
    ("BoxSet", "Collections"),
    ("Playlist", "Playlists"),
];

fn kind_name(kind: &str) -> &'static str {
    KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("All media", |(_, name)| *name)
}

fn tool(
    id: &'static str,
    text: impl Into<SharedString>,
    glyph: Option<&'static str>,
    active: bool,
) -> Stateful<Div> {
    pill(id, text, glyph, active)
        .h(px(30.))
        .px(px(10.))
        .gap(px(5.))
}

impl Library {
    fn browse_choice<T: Clone + PartialEq + 'static, N: Clone + Into<SharedString> + 'static>(
        &self,
        id: &'static str,
        trigger: Stateful<Div>,
        selected: T,
        options: impl IntoIterator<Item = (T, N)> + Clone + 'static,
        choose: fn(&mut Self, T, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Div {
        self.popup_trigger(
            id.into(),
            trigger.child(icon("\u{e70d}", 9.)),
            None,
            move |mut menu, owner| {
                for (value, label) in options.clone() {
                    let owner = owner.clone();
                    let checked = value == selected;
                    menu = menu.item(accessibility::menu_item(label).checked(checked).on_click(
                        move |_, w, cx| {
                            cx.stop_propagation();
                            if !checked {
                                let _ = owner.update(cx, |s, cx| choose(s, value.clone(), w, cx));
                            }
                        },
                    ));
                }
                menu
            },
            cx,
        )
    }

    pub(super) fn popup_trigger(
        &self,
        id: ElementId,
        trigger: Stateful<Div>,
        hint: Option<&'static str>,
        build: impl Fn(PopupMenu, WeakEntity<Library>) -> PopupMenu + Clone + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let open = self.popup_menu.as_ref().filter(|(key, _)| *key == id);
        let was_open = open.is_some();
        let toggle = move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            if was_open {
                s.popup_menu = None;
                cx.notify();
            } else {
                s.show_popup(id.clone(), &build, w, cx);
            }
        };
        // The menu confirms on key-down and returns focus to this button.
        // Handling activation on key-down also prevents key-up from reopening it.
        let key_toggle = toggle.clone();
        // Removing the builder clears any visible or pending tooltip before it can cover the menu.
        let hint = hint.filter(|_| self.popup_menu.is_none());
        let button = trigger
            .when_some(hint, |d, hint| {
                d.tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
            })
            .on_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space")
                    && !event.keystroke.modifiers.modified()
                {
                    if !event.is_held {
                        key_toggle(s, w, cx);
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(move |s, event: &gpui::ClickEvent, w, cx| {
                cx.stop_propagation();
                if matches!(event, gpui::ClickEvent::Mouse(_)) {
                    toggle(s, w, cx);
                }
            }));
        div()
            .relative()
            .flex_none()
            .child(button)
            .when_some(open, |d, (_, menu)| {
                d.child(
                    div().absolute().left_0().top(relative(1.)).child(
                        deferred(anchored().snap_to_window_with_margin(px(8.)).child(
                            reveal_panel(
                                div().child(menu.clone()),
                                ("popup-reveal", menu.entity_id()),
                                point(px(0.), px(-5.)),
                                cx,
                            ),
                        ))
                        .with_priority(2),
                    ),
                )
            })
    }

    pub(super) fn show_popup(
        &mut self,
        id: ElementId,
        build: impl FnOnce(PopupMenu, WeakEntity<Library>) -> PopupMenu,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        self.downloads.set_activity_open(false);
        let launcher = w.focused(cx).unwrap_or_else(|| self.focus.clone());
        let menu = PopupMenu::build(w, cx, |menu, w, _| {
            build(
                menu.action_context(launcher)
                    .min_w(px(168.))
                    .max_h((w.viewport_size().height - px(170.)).max(px(100.)))
                    .scrollable(true),
                owner,
            )
        });
        cx.subscribe(&menu, |s, source, _: &DismissEvent, cx| {
            if s.popup_menu
                .as_ref()
                .is_some_and(|(_, current)| current == &source)
            {
                s.popup_menu = None;
                cx.notify();
            }
        })
        .detach();
        menu.focus_handle(cx).focus(w, cx);
        self.popup_menu = Some((id, menu));
        cx.notify();
    }

    pub(super) fn browse(
        &self,
        tab: Tab,
        q: &CatalogQuery,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scope = self
            .libraries
            .iter()
            .find(|lib| Some(&lib.id) == q.library.as_ref());
        let view_name = VIEWS.iter().find(|(t, _)| *t == tab).unwrap().1;
        let heading = scope
            .map(|lib| lib.name.as_str())
            .unwrap_or_else(|| match tab {
                Tab::Browse if q.filters.watch_later => "Watch Later",
                Tab::Browse if q.favorites => "Favourites",
                Tab::Browse => kind_name(q.kind),
                Tab::Collections => "Collections",
                _ => "Library",
            });
        let compact = w.viewport_size().width < px(800.);
        let title_block = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(
                page_heading(heading.to_owned(), if compact { 18. } else { 22. })
                    .min_w_0()
                    .truncate(),
            )
            .when_some(self.state.wall.pages.total, |d, count| {
                d.child(
                    label(
                        format!(
                            "{count} {}",
                            match (self.state.screen.collection_gallery(), count) {
                                (true, 1) => "set",
                                (true, _) => "sets",
                                (false, 1) => "title",
                                _ => "titles",
                            }
                        ),
                        12.,
                        MUTED,
                    )
                    .flex_none(),
                )
            });
        let mut row = div()
            .flex()
            .when(compact, |row| row.flex_wrap())
            .items_center()
            .gap_1()
            .child(title_block)
            .child(self.browse_choice(
                "view",
                tool("browse-view", view_name, None, false),
                tab,
                VIEWS,
                |s, next, w, cx| {
                    if let Screen::Library(_, q) = &s.state.screen {
                        let mut q = q.clone();
                        if next != Tab::Browse {
                            q.filters = Default::default();
                        }
                        s.navigate(Screen::Library(next, q), w, cx);
                    }
                },
                cx,
            ))
            .child(
                tool("filters", "Filters", Some(FILTER), self.filters_open).on_click(cx.listener(
                    |s, _, w, cx| {
                        s.filters_open = !s.filters_open;
                        if s.filters_open
                            && s.genres.is_empty()
                            && s.genre_job.is_none()
                            && let Some(server) = s.server.clone()
                        {
                            let task = cx
                                .background_executor()
                                .spawn(async move { server.browse_genres() });
                            s.genre_job = Some(cx.spawn_in(w, async move |view, cx| {
                                let genres = task.await.unwrap_or_default();
                                let _ = view.update_in(cx, |s, _, cx| {
                                    s.genres = genres;
                                    s.genre_job = None;
                                    cx.notify();
                                });
                            }));
                        }
                        cx.notify();
                    },
                )),
            );
        if tab != Tab::Recommended {
            row = row.child(self.browse_choice(
                "sort",
                tool(
                    "browse-sort",
                    if w.viewport_size().width >= px(960.) {
                        SORTS
                            .iter()
                            .find(|(key, _)| *key == (q.sort, q.descending))
                            .map_or("Sort", |(_, label)| *label)
                    } else {
                        "Sort"
                    },
                    Some(SORT),
                    false,
                ),
                (q.sort, q.descending),
                SORTS,
                |s, sort, w, cx| s.change_filter(|q| (q.sort, q.descending) = sort, w, cx),
                cx,
            ));
        }
        if self.poster_gallery_available(w) {
            let enabled = self.prefs.appearance.poster_gallery;
            row = row.child(
                tool("poster-gallery", "Poster gallery", None, enabled).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.state.wall.preview_pending = None;
                        s.prefs.appearance.poster_gallery = !s.prefs.appearance.poster_gallery;
                        s.state.wheel_motion = None;
                        s.state.wall.needs_prefetch = true;
                        s.save_preferences(cx);
                        cx.notify();
                    },
                )),
            );
        }
        row = row.child(self.browse_choice(
            "size",
            tool("poster-size", "Poster size", None, false),
            self.prefs.poster_size,
            [
                (PosterSize::Small, "Small"),
                (PosterSize::Medium, "Medium"),
                (PosterSize::Large, "Large"),
            ],
            |s, size, _, cx| {
                s.state.wheel_motion = None;
                s.state.wall.needs_prefetch = true;
                s.prefs.poster_size = size;
                s.save_preferences(cx);
            },
            cx,
        ));
        if tab == Tab::Browse && !self.prefs.saved_views.is_empty() {
            row = row.child(
                self.browse_choice(
                    "saved-browse",
                    tool("open-saved-view", "Saved views", None, false),
                    None,
                    self.prefs
                        .saved_views
                        .keys()
                        .map(|name| (Some(name.clone()), name.clone()))
                        .collect::<Vec<_>>(),
                    |s, name, w, cx| {
                        if let Some(q) = name.and_then(|n| s.prefs.saved_views.get(&n).cloned()) {
                            s.change_filter(|active| *active = q, w, cx);
                        }
                    },
                    cx,
                ),
            );
        }
        if tab == Tab::Browse {
            let query = q.clone();
            row = row.child(
                glyph_button("Shuffle library", "\u{e8b1}")
                    .size(px(30.))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.play_queue(Some(query.clone()), None, true, false, w, cx)
                    })),
            );
        }
        row = row.child(
            glyph_button("Refresh", REFRESH)
                .size(px(30.))
                .on_click(cx.listener(|s, _, w, cx| s.refresh(w, cx))),
        );
        let mut header = div()
            .px(px(CONTENT_GUTTER))
            .py_2()
            .flex()
            .flex_col()
            .gap_2()
            .flex_none()
            .child(row);
        if self.filters_open {
            header = header.child(reveal_panel(
                self.browse_filters(tab, q, cx),
                "browse-filters-reveal",
                point(px(0.), px(-4.)),
                cx,
            ));
        } else {
            let mut chips = Vec::new();
            if q.unwatched {
                chips.push(
                    tool("clear-unwatched", "Unwatched  ×", None, false).on_click(
                        cx.listener(|s, _, w, cx| s.change_filter(|q| q.unwatched = false, w, cx)),
                    ),
                );
            }
            if q.favorites {
                chips.push(
                    tool("clear-favourites", "Favourites  ×", None, false).on_click(
                        cx.listener(|s, _, w, cx| s.change_filter(|q| q.favorites = false, w, cx)),
                    ),
                );
            }
            if let Some(letter) = q.initial {
                chips.push(
                    tool(
                        "clear-initial",
                        format!("Starts with {letter}  ×"),
                        None,
                        false,
                    )
                    .on_click(
                        cx.listener(|s, _, w, cx| s.change_filter(|q| q.initial = None, w, cx)),
                    ),
                );
            }
            if matches!(tab, Tab::Browse | Tab::Recommended)
                && let Some(default_kind) = scope.map(|lib| lib.catalog_kind().unwrap_or("Folder"))
                && default_kind != q.kind
            {
                chips.push(
                    tool(
                        "clear-kind",
                        format!("{}  ×", kind_name(q.kind)),
                        None,
                        false,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.change_filter(|q| q.kind = default_kind, w, cx)
                    })),
                );
            }
            if tab == Tab::Browse && q.filters != Default::default() {
                let desc = filter_summary(q);
                chips.push(
                    tool("clear-advanced", format!("{desc}  ×"), None, false).on_click(
                        cx.listener(|s, _, w, cx| {
                            s.change_filter(|q| q.filters = Default::default(), w, cx)
                        }),
                    ),
                );
            }
            if !chips.is_empty() {
                header = header.child(div().flex().gap_1().flex_wrap().children(chips));
            }
        }
        let preview = self.catalog_preview_panel(w, cx);
        let mut page = div().flex_1().min_w_0().min_h_0().flex().flex_col();
        if self.state.screen.spotlight() {
            page = page
                .children(preview)
                .child(header)
                .child(self.catalog_wall(q, w, cx));
        } else {
            page = page
                .child(header)
                .child(self.catalog_wall(q, w, cx))
                .children(preview);
        }
        page
    }

    fn browse_filters(&self, tab: Tab, q: &CatalogQuery, cx: &Context<Self>) -> Div {
        let libraries: Vec<_> = std::iter::once((None, "All libraries".to_owned()))
            .chain(
                self.libraries
                    .iter()
                    .map(|lib| (Some(lib.id.clone()), lib.name.clone())),
            )
            .collect();
        let scope = libraries
            .iter()
            .find(|(id, _)| id == &q.library)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| "Library".into());
        let mut filters =
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(self.browse_choice(
                    "scope",
                    tool("filter-library", format!("Library · {scope}"), None, false),
                    q.library.clone(),
                    libraries,
                    |s, id, w, cx| {
                        let kind = s
                            .libraries
                            .iter()
                            .find(|l| Some(&l.id) == id.as_ref())
                            .map(|l| l.catalog_kind().unwrap_or("Folder"));
                        s.change_filter(
                            |q| {
                                q.library = id;
                                if let Some(kind) = kind {
                                    q.kind = kind;
                                }
                            },
                            w,
                            cx,
                        );
                    },
                    cx,
                ));
        if matches!(tab, Tab::Browse | Tab::Recommended) {
            let all = CatalogQuery::favourites().kind;
            let kinds: Vec<_> = std::iter::once((all, "All media")).chain(KINDS).collect();
            filters = filters.child(self.browse_choice(
                "kind",
                tool(
                    "filter-kind",
                    format!("Type · {}", kind_name(q.kind)),
                    None,
                    false,
                ),
                q.kind,
                kinds,
                |s, kind, w, cx| s.change_filter(|q| q.kind = kind, w, cx),
                cx,
            ));
        }
        if tab == Tab::Browse {
            filters = filters.child(self.advanced_filters(q, cx));
        }
        let letters: Vec<_> = std::iter::once((None, "Any initial".to_owned()))
            .chain(('A'..='Z').map(|c| (Some(c), c.to_string())))
            .collect();
        filters
            .child(
                self.browse_choice(
                    "initial",
                    tool(
                        "filter-initial",
                        q.initial
                            .map_or_else(|| "Starts with".into(), |c| format!("Starts with {c}")),
                        None,
                        false,
                    ),
                    q.initial,
                    letters,
                    |s, initial, w, cx| s.change_filter(|q| q.initial = initial, w, cx),
                    cx,
                ),
            )
            .child(tool("unwatched", "Unwatched", None, q.unwatched).on_click(
                cx.listener(|s, _, w, cx| s.change_filter(|q| q.unwatched = !q.unwatched, w, cx)),
            ))
            .child(tool("favorites", "Favourites", None, q.favorites).on_click(
                cx.listener(|s, _, w, cx| s.change_filter(|q| q.favorites = !q.favorites, w, cx)),
            ))
    }
}

fn filter_summary(q: &CatalogQuery) -> String {
    let f = &q.filters;
    let mut parts = Vec::new();
    parts.extend(f.genre.clone());
    parts.extend(f.year.map(|n| n.to_string()));
    parts.extend(f.under_minutes.map(|n| format!("Under {n} min")));
    if f.uhd {
        parts.push("4K+".into());
    }
    if f.hdr {
        parts.push("HDR".into());
    }
    if f.watch_later {
        parts.push("Watch Later".into());
    }
    parts.join(" · ")
}

impl Library {
    fn update_saved_view(
        &mut self,
        name: String,
        query: Option<CatalogQuery>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut updated = self.prefs.clone();
        updated.rotate = self.rotate;
        let message = if let Some(query) = &query {
            updated.saved_views.insert(name.clone(), query.clone());
            format!("Saved view “{name}”.")
        } else {
            updated.saved_views.remove(&name);
            format!("Deleted saved view “{name}”.")
        };
        let result = self
            .server
            .as_ref()
            .context("Jellyfin is signed out.")
            .and_then(|server| server.profile_path())
            .and_then(|profile| preferences::save(&profile.join("preferences.json"), &updated));
        match result {
            Ok(()) => {
                self.prefs = updated;
                self.message.clear();
                self.failed_action = None;
                w.push_notification(
                    gpui_component::notification::Notification::success(message),
                    cx,
                );
            }
            Err(error) => self.failed_notice(
                format!("Could not update saved view “{name}”. {error:#}"),
                false,
                Box::new(move |s, w, cx| s.update_saved_view(name, query, w, cx)),
            ),
        }
        cx.notify();
    }

    fn advanced_filters(&self, q: &CatalogQuery, cx: &Context<Self>) -> Div {
        let f = &q.filters;
        let years = std::iter::once((None, "Any year".to_owned()))
            .chain(
                (1888..=chrono::Datelike::year(&chrono::Utc::now()) as u32 + 1)
                    .rev()
                    .map(|y| (Some(y), y.to_string())),
            )
            .collect::<Vec<_>>();
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .when(self.genres.is_empty(), |row| {
                row.child(div().w(px(140.)).child(Input::new(&self.genre_input)))
                    .child(
                        tool(
                            "set-genre",
                            f.genre.as_deref().unwrap_or("Apply genre").to_owned(),
                            None,
                            f.genre.is_some(),
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            let value = s.genre_input.read(cx).value().trim().to_owned();
                            s.change_filter(
                                |q| q.filters.genre = (!value.is_empty()).then_some(value),
                                w,
                                cx,
                            );
                        })),
                    )
            })
            .when(!self.genres.is_empty(), |row| {
                row.child(
                    self.browse_choice(
                        "genre-filter",
                        tool(
                            "choose-genre",
                            f.genre.clone().unwrap_or_else(|| "Genre".into()),
                            None,
                            f.genre.is_some(),
                        ),
                        f.genre.clone(),
                        std::iter::once((None, "Any genre".to_owned()))
                            .chain(self.genres.iter().map(|g| (Some(g.clone()), g.clone())))
                            .collect::<Vec<_>>(),
                        |s, g, w, cx| s.change_filter(|q| q.filters.genre = g, w, cx),
                        cx,
                    ),
                )
            })
            .child(self.browse_choice(
                "year-filter",
                tool(
                    "choose-year",
                    f.year.map_or("Year".into(), |n| n.to_string()),
                    None,
                    f.year.is_some(),
                ),
                f.year,
                years,
                |s, y, w, cx| s.change_filter(|q| q.filters.year = y, w, cx),
                cx,
            ))
            .child(
                self.browse_choice(
                    "runtime-filter",
                    tool(
                        "choose-runtime",
                        f.under_minutes
                            .map_or("Runtime".into(), |n| format!("Under {n} min")),
                        None,
                        f.under_minutes.is_some(),
                    ),
                    f.under_minutes,
                    [
                        (None, "Any runtime"),
                        (Some(30), "Under 30 min"),
                        (Some(60), "Under 1 hour"),
                        (Some(90), "Under 90 min"),
                        (Some(120), "Under 2 hours"),
                        (Some(180), "Under 3 hours"),
                    ],
                    |s, n, w, cx| s.change_filter(|q| q.filters.under_minutes = n, w, cx),
                    cx,
                ),
            )
            .child(
                tool("uhd-filter", "4K+", None, f.uhd).on_click(cx.listener(|s, _, w, cx| {
                    s.change_filter(|q| q.filters.uhd = !q.filters.uhd, w, cx)
                })),
            )
            .child(
                tool("hdr-filter", "HDR", None, f.hdr).on_click(cx.listener(|s, _, w, cx| {
                    s.change_filter(|q| q.filters.hdr = !q.filters.hdr, w, cx)
                })),
            )
            .child(
                tool("later-filter", "Watch Later", None, f.watch_later).on_click(cx.listener(
                    |s, _, w, cx| {
                        s.change_filter(|q| q.filters.watch_later = !q.filters.watch_later, w, cx)
                    },
                )),
            )
            .child(div().w(px(148.)).child(Input::new(&self.view_name)))
            .child(
                tool("save-view", "Save view", None, false).on_click(cx.listener(|s, _, w, cx| {
                    let name = s.view_name.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        s.message = "Enter a name for this view.".into();
                        cx.notify();
                        return;
                    }
                    if let Screen::Library(_, q) = &s.state.screen {
                        let query = q.clone();
                        if s.prefs.saved_views.contains_key(&name) {
                            confirm_destructive(
                                "Replace this saved view?".into(),
                                format!("Replace the filters and sorting saved in “{name}” with the current view."),
                                "Replace",
                                w,
                                cx,
                                move |s, w, cx| s.update_saved_view(name.clone(), Some(query.clone()), w, cx),
                            );
                        } else {
                            s.update_saved_view(name, Some(query), w, cx);
                        }
                    }
                })),
            );
        if !self.prefs.saved_views.is_empty() {
            row = row.child(
                self.browse_choice(
                    "forget-view",
                    tool("remove-saved-view", "Delete saved view", None, false),
                    None,
                    self.prefs
                        .saved_views
                        .keys()
                        .map(|n| (Some(n.clone()), n.clone()))
                        .collect::<Vec<_>>(),
                    |_, name, w, cx| {
                        if let Some(name) = name {
                            confirm_destructive(
                                "Delete this saved view?".into(),
                                format!("Remove “{name}” from Saved views. Your media stays in the library."),
                                "Delete view",
                                w,
                                cx,
                                move |s, w, cx| s.update_saved_view(name.clone(), None, w, cx),
                            );
                        }
                    },
                    cx,
                ),
            );
        }
        row
    }
}
