use super::*;

const BUTTON_HEIGHT: f32 = 36.;

#[derive(Clone)]
struct Link {
    name: SharedString,
    glyph: &'static str,
    screen: Screen,
    active: bool,
}

fn nav_button(id: ElementId, width: f32, active: bool, accent: Option<Rgba>) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .flex_none()
        .w(px(width))
        .h(px(BUTTON_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .px(px(6.))
        .rounded_md()
        .cursor_pointer()
        .relative()
        .text_color(rgb(BODY))
        .when(active, |d| d.text_color(rgb(TEXT)))
        .child(div().absolute().inset_0().child(MotionFace {
            active,
            pointer: false,
            focus: None,
            duration: (0.20, 0.16),
            draw: Box::new(move |t, _| {
                div().size_full().rounded_md().when(t > 0., |d| {
                    let background = if accent.is_some() {
                        rgb(SELECTED)
                    } else {
                        rgba(MICRO_FILL)
                    };
                    d.bg(background)
                        .when(accent.is_none(), |d| d.opacity(t))
                        .child(
                            div()
                                .absolute()
                                .bottom(px(2.))
                                .left(relative(0.5 - t * 0.37))
                                .right(relative(0.5 - t * 0.37))
                                .h(px(2.))
                                .rounded_full()
                                .bg(accent.unwrap_or_else(|| rgb(TEXT))),
                        )
                })
            }),
        }))
        .hover(|d| d.bg(rgba(HOVER_FILL)).text_color(rgb(TEXT)))
        .focus(|d| d.border_1().border_color(rgb(FOCUS)))
}

impl Link {
    fn new(
        name: impl Into<SharedString>,
        glyph: &'static str,
        screen: Screen,
        active: bool,
    ) -> Self {
        Self {
            name: name.into(),
            glyph,
            screen,
            active,
        }
    }

    fn button(
        &self,
        id: ElementId,
        width: f32,
        show_name: bool,
        accent: Option<Rgba>,
        cx: &Context<Library>,
    ) -> Stateful<Div> {
        let target = self.screen.clone();
        let button = nav_button(id, width, self.active, accent)
            .child(
                svg()
                    .path(self.glyph)
                    .size(px(17.))
                    .flex_none()
                    .text_color(rgb(if self.active { TEXT } else { BODY })),
            )
            .when(show_name, |d| {
                d.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.name.clone()),
                )
            });
        let button = tip(button, self.name.clone());
        let button = if matches!(self.screen, Screen::Search(_)) {
            button
        } else {
            accessibility::keyboard_focus(button, cx)
        };
        button.on_click(cx.listener(move |s, _, w, cx| s.navigate(target.clone(), w, cx)))
    }
}

impl Library {
    pub(super) fn top_navigation(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let width = f32::from(w.viewport_size().width);
        let screen = &self.state.screen;
        let scroll = self.state.page_scroll();
        let distance = (f32::from(w.viewport_size().height) * 0.32).clamp(120., 320.);
        let progress = move |y: Pixels| (-f32::from(y) / distance).clamp(0., 1.);
        let docked = progress(scroll.offset().y);
        let floating = 1. - docked;
        let margin = (width * 0.016).clamp(7., 16.);
        // Keep the originating library highlighted as users drill into titles and their cast.
        let section = if matches!(screen, Screen::Detail(..) | Screen::Copies { .. }) {
            self.history
                .back
                .iter()
                .rev()
                .map(|v| &v.screen)
                .find(|s| !matches!(s, Screen::Detail(..) | Screen::Copies { .. }))
                .unwrap_or(screen)
        } else {
            screen
        };
        let library = match section {
            Screen::Library(tab, q) => Some((*tab, q)),
            _ => None,
        };
        let accent = self.artwork.glass.featured_accent();
        let home = nav_button(
            "nav-home".into(),
            112.,
            matches!(section, Screen::Discover),
            accent,
        )
        .child(crate::navigation_icons::waterline(96., 24.));
        let mut tabs = vec![
            Link::new(
                "Favourites",
                "nav/heart",
                Screen::Library(Tab::Browse, CatalogQuery::favourites()),
                library.is_some_and(|(tab, q)| tab == Tab::Browse && q.favorites),
            ),
            Link::new(
                "Collections",
                "nav/libraries",
                Screen::Library(Tab::Collections, Default::default()),
                library.is_some_and(|(tab, _)| tab == Tab::Collections),
            ),
        ];
        for lib in &self.libraries {
            if matches!(
                lib.collection_type.as_deref(),
                Some("boxsets" | "playlists")
            ) {
                continue;
            }
            let kind = lib.catalog_kind().unwrap_or("Folder");
            let glyph = match kind {
                "Movie" | "MusicVideo" => "nav/movies",
                "Series" => "nav/shows",
                "MusicAlbum" => "nav/music",
                _ => "nav/folder",
            };
            tabs.push(Link::new(
                lib.name.clone(),
                glyph,
                Screen::Library(
                    Tab::Browse,
                    CatalogQuery {
                        kind,
                        library: Some(lib.id.clone()),
                        ..Default::default()
                    },
                ),
                library.is_some_and(|(tab, q)| {
                    matches!(tab, Tab::Browse | Tab::Recommended)
                        && !q.favorites
                        && q.library.as_ref() == Some(&lib.id)
                }),
            ));
        }
        let inset = (width * 0.014).clamp(6., 22.);
        let controls_width = if !titlebar::visible(w) {
            0.
        } else {
            titlebar::BUTTONS_WIDTH
        };
        let gutter = inset + margin * floating;
        let vertical_padding = (NAV_HEIGHT - BUTTON_HEIGHT) / 2.;
        let button_top = NAV_TOP_INSET * floating + vertical_padding;
        // Explicit spacers give Windows caption hitboxes between the clickable controls.
        let space = |width| titlebar::drag_area(w).flex_none().w(px(width)).h_full();
        let mut bar = div()
            .track_focus(&self.navigation_focus)
            .tab_group()
            .tab_stop(false)
            .relative()
            .w_full()
            .block_mouse_except_scroll()
            .h(px(BUTTON_HEIGHT))
            .flex()
            .items_center()
            .child(space(gutter))
            .child(
                accessibility::keyboard_focus(tip(home, "Home"), cx)
                    .on_click(cx.listener(|s, _, w, cx| s.navigate(Screen::Discover, w, cx))),
            );
        let mut overflow = Vec::new();
        // Reserve the home link, More and the utility buttons before fitting library names.
        // Budget for the floating width even while docked to keep the shortcuts in place.
        let connection = self
            .server
            .as_ref()
            .filter(|_| matches!(screen, Screen::Discover))
            .and_then(|server| {
                let status = self.home.server_status(&server.identity()?.key());
                Some((status, format!("{status} · {}", server.host())))
            });
        let status_width = if connection.is_none() {
            0.
        } else if width >= 920. {
            162.
        } else {
            20.
        };
        let mut remaining = width
            - controls_width
            - 2. * (inset + margin + 1.)
            - 112.
            - 76.
            - 4. * 36.
            - 36.
            - status_width;
        if titlebar::visible(w) {
            remaining -= titlebar::MIN_DRAG_WIDTH + 4.;
        }
        for (i, link) in tabs.into_iter().enumerate() {
            // Keep the library names legible on small windows. The two fixed shortcuts have distinct icons.
            let show_name = width >= 900. || i >= 2;
            let tab_width = if show_name {
                (45. + link.name.chars().count() as f32 * 8.).clamp(76., 158.)
            } else {
                36.
            };
            if remaining >= tab_width && overflow.is_empty() {
                bar = bar.child(space(4.)).child(link.button(
                    ("nav-tab", i).into(),
                    tab_width,
                    show_name,
                    accent,
                    cx,
                ));
                remaining -= tab_width + 4.;
            } else {
                overflow.push(link);
            }
        }
        overflow.extend([
            Link::new(
                "Watch Later",
                "nav/libraries",
                Screen::Library(Tab::Browse, CatalogQuery::watch_later()),
                library.is_some_and(|(tab, q)| tab == Tab::Browse && q.filters.watch_later),
            ),
            Link::new(
                "Playlists",
                "nav/libraries",
                Screen::Library(Tab::Playlists, Default::default()),
                library.is_some_and(|(tab, _)| tab == Tab::Playlists),
            ),
            Link::new(
                "All libraries",
                "nav/libraries",
                Screen::Library(Tab::Browse, Default::default()),
                library.is_some_and(|(tab, q)| {
                    matches!(tab, Tab::Browse | Tab::Recommended | Tab::Playlists)
                        && q.library.is_none()
                        && tab != Tab::Playlists
                        && !q.filters.watch_later
                        && !q.favorites
                }),
            ),
            Link::new(
                "Explore",
                "nav/explore",
                Screen::Explore,
                matches!(
                    section,
                    Screen::Explore
                        | Screen::ExploreTitle(_)
                        | Screen::Anime
                        | Screen::AnimeTitle(_)
                ),
            ),
            Link::new(
                "Live TV",
                "nav/live",
                Screen::Live(false),
                matches!(
                    section,
                    Screen::Live(_) | Screen::Guide(_) | Screen::Timers(_)
                ),
            ),
        ]);
        let active = overflow.iter().any(|link| link.active);
        let more = ElementId::from("more-navigation");
        let open = self.popup_menu.as_ref().is_some_and(|(id, _)| *id == more);
        let more_button = nav_button(more.clone(), 76., active, accent)
            .when(open, |d| d.bg(rgb(SELECTED)))
            .text_size(px(14.))
            .child("More")
            .child(icon("\u{e70d}", 10.));
        let more_button = accessibility::keyboard_focus(
            accessibility::button(more_button, "More navigation", None, false),
            cx,
        );
        bar = bar
            .child(space(4.))
            .child(self.popup_trigger(
                more,
                more_button,
                None,
                move |mut menu, owner| {
                    menu = menu.min_w(px(195.));
                    for link in &overflow {
                        let target = link.screen.clone();
                        let owner = owner.clone();
                        menu = menu.item(
                            accessibility::menu_item(link.name.clone())
                                .checked(link.active)
                                .on_click(move |_, w, cx| {
                                    let _ =
                                        owner.update(cx, |s, cx| s.navigate(target.clone(), w, cx));
                                }),
                        );
                    }
                    menu
                },
                cx,
            ))
            .child(space(4.))
            .child(
                titlebar::drag_area(w)
                    .flex_1()
                    .h_full()
                    .when(titlebar::visible(w), |d| {
                        d.min_w(px(titlebar::MIN_DRAG_WIDTH))
                    }),
            )
            .when_some(connection, |d, (state, text)| {
                let dot = if state == "Connected" { 0xa7d5c7 } else { META };
                d.child(space(4.)).child(
                    titlebar::drag_area(w).flex().items_center().h_full().child(
                        div()
                            .id("home-server-status")
                            .relative()
                            .max_w(px(status_width))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .px(px(6.))
                            .rounded_full()
                            .bg(rgba(OSD_GLASS))
                            .border_1()
                            .border_color(rgba(REST_EDGE))
                            .child(div().flex_none().size(px(6.)).rounded_full().bg(rgb(dot)))
                            .when(width >= 920., |p| {
                                p.child(label(text.clone(), 12., BODY).min_w_0().truncate())
                            })
                            .children(accessibility::status(&text))
                            .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx)),
                    ),
                )
            });
        for link in [
            Link::new(
                "Search",
                "nav/search",
                Screen::Search(String::new()),
                matches!(section, Screen::Search(_)),
            ),
            Link::new(
                "Downloads",
                "nav/downloads",
                Screen::Downloads,
                matches!(section, Screen::Downloads),
            ),
            Link::new(
                "Settings",
                "nav/settings",
                Screen::Settings(SettingsPage::Overview),
                matches!(section, Screen::Settings(page) if *page != SettingsPage::Profiles),
            ),
            Link::new(
                "Profiles",
                "nav/profiles",
                Screen::Settings(SettingsPage::Profiles),
                matches!(section, Screen::Settings(SettingsPage::Profiles)),
            ),
        ] {
            bar = bar.child(space(4.)).child(
                link.button(link.glyph.into(), 36., false, accent, cx)
                    .when(matches!(link.screen, Screen::Search(_)), |b| {
                        accessibility::focus(b, &self.search_link_focus)
                    }),
            );
        }
        // Programmatic keyboard/Back scrolls can settle in prepaint, after render read the handle.
        let bar = bar.child(space(gutter + controls_width)).child(
            canvas(
                move |_, w, _| {
                    let actual = progress(scroll.offset().y);
                    if (actual - docked).abs() > 0.001 {
                        w.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size(px(1.)),
        );
        let height = NAV_HEIGHT + 48.;
        let background = if self.prefs.appearance.oled_surfaces
            || (self.state.organizer.is_none()
                && (screen.cinematic_detail()
                    || (matches!(screen, Screen::Discover)
                        && self.featured.get(self.hero).is_some())))
        {
            ARTWORK_HERO_BG
        } else {
            BG
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(height))
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgba((background << 8) | (199. + 50. * docked) as u32), 0.22),
                linear_color_stop(rgba(background << 8), 1.),
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(titlebar::drag_area(w).h(px(button_top)))
                    .child(bar)
                    .child(titlebar::drag_area(w).h(px(vertical_padding))),
            )
            .when(titlebar::visible(w), |d| d.child(titlebar::buttons(w, cx)))
            .when(!w.is_maximized() && titlebar::visible(w), |d| {
                d.child(titlebar::top_resize_edge())
            })
    }
}
