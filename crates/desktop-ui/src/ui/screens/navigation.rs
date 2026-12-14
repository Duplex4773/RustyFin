use super::*;

const BUTTON_HEIGHT: f32 = 36.;
const BUTTON_GAP: f32 = 7.;
const BUTTON_PADDING: f32 = 6.;
const ICON_SIZE: f32 = 17.;
const LABEL_SIZE: f32 = 13.;
const BRAND_WIDTH: f32 = 112.;
const MORE_WIDTH: f32 = 68.;
const GROUP_INSET: f32 = 4.;
const TAB_GAP: f32 = 4.;
const GROUP_GAP: f32 = 8.;
const TOOLS_WIDTH: f32 = 4. * BUTTON_HEIGHT + 3. * TAB_GAP + 2. * GROUP_INSET;
const COPPER: u32 = 0xeda36f;

#[derive(Clone, Copy)]
struct NavStyle {
    size: NavSize,
    accent: Rgba,
    glass_tint: Option<Rgba>,
    travelling: bool,
}

impl NavStyle {
    fn group(self) -> Div {
        let size = self.size;
        div()
            .flex_none()
            .h(px(size.scale(BUTTON_HEIGHT + 2. * GROUP_INSET)))
            .flex()
            .items_center()
            .gap(px(size.scale(TAB_GAP)))
            .px(px(size.scale(GROUP_INSET) - 1.))
            .border_1()
            .border_color(rgba(0))
            .rounded(px(size.scale(12.)))
            .when_some(self.glass_tint, |d, tint| {
                let top = rgb(0x191b20).blend(Rgba { a: 0.13, ..tint });
                let bottom = rgb(0x111217).blend(Rgba { a: 0.07, ..tint });
                d.border_color(Rgba { a: 0.26, ..tint }).bg(linear_gradient(
                    180.,
                    linear_color_stop(Rgba { a: 0.82, ..top }, 0.),
                    linear_color_stop(Rgba { a: 0.90, ..bottom }, 1.),
                ))
            })
    }
}

#[derive(Clone, Copy)]
struct NavSpace {
    width: f32,
    left: f32,
    right: f32,
    after_min: f32,
}

impl NavSpace {
    fn tab_budget(self) -> f32 {
        self.width - self.left - self.right - GROUP_GAP - self.after_min
    }

    fn gaps(self, tabs: f32) -> (f32, f32) {
        let free = self.width - self.left - self.right - tabs;
        // Center in the window when it fits. On smaller windows, stop before the tools.
        let before = ((self.width - tabs) / 2. - self.left)
            .clamp(GROUP_GAP, (free - self.after_min).max(GROUP_GAP));
        (before, (free - before).max(self.after_min))
    }
}

#[derive(Clone)]
struct Link {
    name: SharedString,
    glyph: &'static str,
    screen: Screen,
    active: bool,
}

fn tab_label_font() -> Font {
    Font {
        weight: FontWeight::SEMIBOLD,
        ..font(UI_FONT)
    }
}

fn named_tab_width(name: &SharedString, size: NavSize, text: &WindowTextSystem) -> f32 {
    let run = TextRun {
        len: name.len(),
        font: tab_label_font(),
        color: rgb(BODY).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let label = text.shape_line(name.clone(), px(size.scale(LABEL_SIZE)), &[run], None);
    let chrome = size.scale(ICON_SIZE + BUTTON_GAP + 2. * BUTTON_PADDING);
    // Allow for the two borders and fractional glyph and layout rounding.
    (f32::from(label.width) + chrome + 4.)
        .ceil()
        .max(size.scale(70.))
}

fn nav_button(id: ElementId, width: f32, active: bool, style: NavStyle) -> Stateful<Div> {
    let size = style.size;
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .flex_none()
        .w(px(width))
        .h(px(size.scale(BUTTON_HEIGHT)))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(size.scale(BUTTON_GAP)))
        .px(px(size.scale(BUTTON_PADDING)))
        .rounded_md()
        .border_1()
        .border_color(rgba(0))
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
                    let glass = style.glass_tint.is_some();
                    let edge = relative(0.5 - t * if glass { 0.15 } else { 0.37 });
                    d.when(glass, |d| {
                        d.bg(Rgba {
                            a: 0.16 * t,
                            ..style.accent
                        })
                    })
                    .when(!style.travelling, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(size.scale(2.)))
                                .left(edge)
                                .right(edge)
                                .h(px(size.scale(2.)))
                                .rounded_full()
                                .bg(Rgba {
                                    a: t,
                                    ..style.accent
                                }),
                        )
                    })
                })
            }),
        }))
        .hover(|d| d.bg(rgba(HOVER_FILL)).text_color(rgb(TEXT)))
        .focus_visible(|d| {
            d.border_1()
                .border_color(rgb(FOCUS))
                .shadow(vec![illumination(rgb(FOCUS), 1.)])
        })
}

impl Link {
    fn menu_item(&self, owner: WeakEntity<Library>) -> gpui_component::menu::PopupMenuItem {
        let target = self.screen.clone();
        accessibility::menu_item(self.name.clone())
            .icon(gpui_component::Icon::empty().path(self.glyph))
            .checked(self.active)
            .on_click(move |_, w, cx| {
                let _ = owner.update(cx, |s, cx| s.navigate(target.clone(), w, cx));
            })
    }

    fn new(
        name: impl Into<SharedString>,
        glyph: &'static str,
        screen: Screen,
        active: bool,
    ) -> Self {
        let name = name.into();
        Self {
            name: if name.contains(['\r', '\n']) {
                name.lines().collect::<Vec<_>>().join(" ").into()
            } else {
                name
            },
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
        style: NavStyle,
        cx: &Context<Library>,
    ) -> Stateful<Div> {
        let target = self.screen.clone();
        let button = nav_button(id, width, self.active, style)
            .child(svg_icon(
                self.glyph,
                style.size.scale(ICON_SIZE),
                if self.active { TEXT } else { BODY },
            ))
            .when(show_name, |d| {
                d.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(px(style.size.scale(LABEL_SIZE)))
                        .font(tab_label_font())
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
        let viewport_width = w.viewport_size().width;
        let width = f32::from(viewport_width);
        let nav_size = NavSize::for_width(viewport_width);
        let button_height = nav_size.scale(BUTTON_HEIGHT);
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
        let palette = self.artwork.glass.featured_accent();
        let glass = self.prefs.appearance.artwork_glass_navigation;
        let style = NavStyle {
            size: nav_size,
            accent: if self.prefs.appearance.artwork_accent_colours {
                palette.unwrap_or_else(|| rgb(COPPER))
            } else {
                rgb(COPPER)
            },
            travelling: false,
            glass_tint: glass.then(|| palette.unwrap_or_else(|| rgb(COPPER))),
        };
        let brand_width = nav_size.scale(BRAND_WIDTH);
        let home = nav_button("nav-home".into(), brand_width, false, style).child(
            crate::navigation_icons::waterline(nav_size.scale(96.), nav_size.scale(24.)),
        );
        let mut tabs = vec![
            Link::new(
                "Discover",
                "nav/home",
                Screen::Discover,
                matches!(section, Screen::Discover),
            ),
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
        let vertical_padding = (nav_size.height() - button_height) / 2.;
        let button_top = nav_size.top_inset() * floating + vertical_padding;
        let drag_width = if titlebar::visible(w) {
            titlebar::MIN_DRAG_WIDTH
        } else {
            GROUP_GAP
        };
        let space_for = |gutter| NavSpace {
            width,
            left: gutter + brand_width,
            right: gutter + controls_width + nav_size.scale(TOOLS_WIDTH),
            after_min: drag_width,
        };
        // Explicit spacers give Windows caption hitboxes between the clickable controls.
        let space = |width| titlebar::drag_area(w).flex_none().w(px(width)).h_full();
        let tab_style = NavStyle {
            travelling: true,
            ..style
        };
        let mut marker = None;
        let mut tab_group = style.group().relative();
        let mut overflow = Vec::new();
        // Fit the same tabs while scrolling between the floating and docked positions.
        let budget = space_for(inset + margin).tab_budget();
        let more_width = nav_size.scale(MORE_WIDTH);
        let tab_gap = nav_size.scale(TAB_GAP);
        let mut tabs_width = more_width + 2. * nav_size.scale(GROUP_INSET);
        for (i, link) in tabs.into_iter().enumerate() {
            if !overflow.is_empty() {
                overflow.push(link);
                continue;
            }
            // The fixed shortcuts have distinct icons. Keep user-defined library names legible.
            let show_name = budget >= nav_size.scale(530.)
                || i >= 3
                || (i == 0 && budget >= nav_size.scale(260.));
            let tab_width = if show_name {
                named_tab_width(&link.name, nav_size, w.text_system())
            } else {
                button_height
            };
            if tabs_width + tab_width + tab_gap <= budget {
                if link.active {
                    marker = Some((
                        tabs_width - more_width - nav_size.scale(GROUP_INSET),
                        tab_width,
                    ));
                }
                tab_group = tab_group.child(link.button(
                    ("nav-tab", i).into(),
                    tab_width,
                    show_name,
                    tab_style,
                    cx,
                ));
                tabs_width += tab_width + tab_gap;
            } else {
                overflow.push(link);
            }
        }
        let destinations = [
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
        ];
        let downloaded = matches!(section, Screen::Downloads | Screen::DownloadedTitle(_));
        let active = downloaded || overflow.iter().chain(&destinations).any(|link| link.active);
        let more = ElementId::from("more-navigation");
        let open = self.popup_menu.as_ref().is_some_and(|(id, _)| *id == more);
        if active {
            marker = Some((
                tabs_width - more_width - nav_size.scale(GROUP_INSET),
                more_width,
            ));
        }
        let more_button = nav_button(more.clone(), more_width, active, tab_style)
            .when(open, |d| d.bg(rgb(SELECTED)))
            .text_size(px(nav_size.scale(14.)))
            .child("More")
            .child(icon("\u{e70d}", nav_size.scale(10.)));
        let more_button = accessibility::keyboard_focus(
            accessibility::button(more_button, "More navigation", None, false),
            cx,
        );
        tab_group = tab_group.child(self.popup_trigger(
            more,
            more_button,
            None,
            move |mut menu, owner| {
                menu = menu
                    .min_w(px(244.))
                    .max_w(px(300.))
                    .check_side(gpui_component::Side::Right);
                if !overflow.is_empty() {
                    menu = menu.label("Libraries and tabs");
                }
                for link in &overflow {
                    menu = menu.item(link.menu_item(owner.clone()));
                }
                if !overflow.is_empty() {
                    menu = menu.separator();
                }
                menu = menu.label("Browse");
                for link in &destinations {
                    menu = menu.item(link.menu_item(owner.clone()));
                }
                menu.separator().label("On this device").item(
                    Link::new(
                        "Downloaded library",
                        DOWNLOAD_ICON,
                        Screen::Downloads,
                        downloaded,
                    )
                    .menu_item(owner),
                )
            },
            cx,
        ));
        let connection = self
            .server
            .as_ref()
            .filter(|_| matches!(screen, Screen::Discover))
            .and_then(|server| {
                let status = if self.is_offline(None) {
                    "Offline"
                } else {
                    self.home.server_status(&server.identity()?.key())
                };
                Some((status, format!("Profiles · {status} · {}", server.host())))
            });
        let profiles_label = connection
            .as_ref()
            .map_or_else(|| "Profiles".into(), |(_, label)| label.clone());
        let search = Link::new(
            "Search",
            "nav/search",
            Screen::Search(String::new()),
            matches!(section, Screen::Search(_)),
        )
        .button("nav/search".into(), button_height, false, style, cx);
        let mut utilities = style
            .group()
            .child(accessibility::focus(search, &self.search_link_focus));
        let button = nav_button("nav-downloads".into(), button_height, false, style)
            .child(svg_icon(
                DOWNLOAD_ICON,
                nav_size.scale(ICON_SIZE),
                if self.downloads.activity_open {
                    TEXT
                } else {
                    BODY
                },
            ))
            .when(self.downloads.active.is_some(), |b| {
                b.child(
                    div()
                        .absolute()
                        .right(px(nav_size.scale(6.)))
                        .bottom(px(nav_size.scale(7.)))
                        .size(px(nav_size.scale(7.)))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(0x17181c))
                        .bg(rgb(0xa7d5c7)),
                )
            });
        let button = if self.downloads.activity_open {
            accessibility::button(button, "Download activity", None, false)
        } else {
            tip(button, "Download activity")
        };
        utilities = utilities
            .child(self.download_activity_trigger(accessibility::keyboard_focus(button, cx), cx));
        for (page, glyph, label) in [
            (
                SettingsPage::VideoQuality,
                "nav/settings",
                "Settings".to_owned(),
            ),
            (SettingsPage::Profiles, "nav/profiles", profiles_label),
        ] {
            let active = self.settings_overlay.as_ref().is_some_and(|overlay| {
                (overlay.page.category() == SettingsPage::Profiles)
                    == (page == SettingsPage::Profiles)
            });
            let button = nav_button(glyph.into(), button_height, active, style)
                .child(svg_icon(
                    glyph,
                    nav_size.scale(ICON_SIZE),
                    if active { TEXT } else { BODY },
                ))
                .when_some(
                    connection
                        .as_ref()
                        .filter(|_| page == SettingsPage::Profiles),
                    |b, (status, _)| {
                        b.child(
                            div()
                                .absolute()
                                .right(px(nav_size.scale(6.)))
                                .bottom(px(nav_size.scale(7.)))
                                .size(px(nav_size.scale(7.)))
                                .rounded_full()
                                .border_1()
                                .border_color(rgb(0x17181c))
                                .bg(rgb(if *status == "Connected" {
                                    0xa7d5c7
                                } else {
                                    META
                                })),
                        )
                    },
                );
            // A tooltip from the launcher would sit above the modal after opening.
            let button = if self.settings_overlay.is_some() {
                accessibility::button(button, label, None, false)
            } else {
                tip(button, label)
            };
            let launcher = self
                .state
                .settings_nav
                .scope(glyph.into(), cx)
                .tab_stop(true);
            utilities = utilities.child(
                accessibility::focus(button, &launcher)
                    .on_click(cx.listener(move |s, _, w, cx| s.open_settings(page, w, cx))),
            );
        }
        // Programmatic keyboard/Back scrolls can settle in prepaint, after render read the handle.
        if let Some((left, width)) = marker {
            let length = width * if glass { 0.30 } else { 0.74 };
            let target = (px(left + (width - length) / 2.), px(length));
            let animate = scrolling::animations_enabled(cx);
            tab_group = tab_group.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let (x, width) =
                            face_motion::underline(w, "main-tab-underline", target, animate);
                        let track = Bounds::new(
                            point(
                                bounds.left() + x,
                                bounds.bottom() - px(nav_size.scale(GROUP_INSET + 5.)),
                            ),
                            size(width, px(nav_size.scale(2.))),
                        );
                        w.paint_quad(fill(track, style.accent).corner_radii(px(2.)));
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            );
        }
        let (before, after) = space_for(gutter).gaps(tabs_width);
        let bar = div()
            .track_focus(&self.navigation_focus)
            .tab_group()
            .tab_stop(false)
            .relative()
            .w_full()
            .block_mouse_except_scroll()
            .h(px(button_height))
            .flex()
            .items_center()
            .child(space(gutter))
            .child(
                accessibility::keyboard_focus(tip(home, "Home"), cx)
                    .on_click(cx.listener(|s, _, w, cx| s.navigate(Screen::Discover, w, cx))),
            )
            .child(space(before))
            .child(tab_group)
            .child(space(after))
            .child(utilities)
            .child(space(gutter + controls_width))
            .child(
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
        let height = nav_size.clearance();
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
        let bar_bottom = nav_size.height() + nav_size.top_inset() * floating;
        let cinema = self.state.organizer.is_none()
            && (screen.cinematic_detail()
                || (matches!(screen, Screen::Discover) && self.featured.get(self.hero).is_some()));
        let opacity = if glass {
            70. + 155. * docked
        } else if cinema {
            150. + 105. * docked
        } else {
            255.
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(height))
            .bg(linear_gradient(
                180.,
                linear_color_stop(
                    rgba((background << 8) | opacity as u32),
                    bar_bottom / height,
                ),
                linear_color_stop(rgba(background << 8), 1.),
            ))
            .when(!glass, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(bar_bottom - 1.))
                        .h(px(1.))
                        .bg(rgba(
                            0xffffff00 | if cinema { (24. * docked) as u32 } else { 24 },
                        )),
                )
            })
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

#[cfg(test)]
mod tests {
    use super::{
        BRAND_WIDTH, BUTTON_HEIGHT, GROUP_GAP, GROUP_INSET, MORE_WIDTH, NavSize, NavSpace, TAB_GAP,
        TOOLS_WIDTH, named_tab_width, px, titlebar,
    };
    use gpui::{TextSystem, WindowTextSystem};
    use std::{borrow::Cow, sync::Arc};

    #[test]
    fn measured_navigation_width_accounts_for_wide_glyphs_and_long_names() {
        let platform = gpui_platform::current_platform(cfg!(target_os = "linux"));
        let text = TextSystem::new(platform.text_system());
        text.add_fonts(vec![Cow::Borrowed(include_bytes!(
            "../../../assets/fonts/Manrope-SemiBold.ttf"
        ))])
        .unwrap();
        let text = WindowTextSystem::new(Arc::new(text));

        for width in [1920., 3072.] {
            let nav = NavSize::for_width(px(width));
            let shows = named_tab_width(&"Shows".into(), nav, &text);
            let wide_glyphs = named_tab_width(&"WWWWW".into(), nav, &text);
            let long_name =
                named_tab_width(&"Shows, miniseries and documentaries".into(), nav, &text);
            assert!(wide_glyphs > shows);
            assert!(long_name > nav.scale(158.));
        }
    }

    #[test]
    fn wide_navigation_scales_the_controls_and_the_space_below_them() {
        for width in [650., 1920.] {
            let nav = NavSize::for_width(px(width));
            assert_eq!(nav.scale(BUTTON_HEIGHT), BUTTON_HEIGHT);
            assert_eq!(nav.clearance(), 66.);
        }
        let mid = NavSize::for_width(px(2240.));
        assert!((mid.scale(BUTTON_HEIGHT) - 39.6).abs() < 0.01);

        for width in [2560., 3072., 3840.] {
            let nav = NavSize::for_width(px(width));
            assert!((nav.scale(BUTTON_HEIGHT) - 43.2).abs() < 0.01);
            assert!((nav.clearance() - 79.2).abs() < 0.01);
            let side = NavSpace {
                width,
                left: 38. + nav.scale(BRAND_WIDTH),
                right: 38. + titlebar::BUTTONS_WIDTH + nav.scale(TOOLS_WIDTH),
                after_min: titlebar::MIN_DRAG_WIDTH,
            };
            let tabs = nav.scale(720.);
            assert!(tabs < side.tab_budget());
            let (before, after) = side.gaps(tabs);
            assert!(after >= side.after_min);
            assert!((side.left + before + tabs / 2. - width / 2.).abs() < 0.01);
        }
    }

    #[test]
    fn navigation_centers_when_clear_and_reserves_room_for_window_drag() {
        let side = NavSpace {
            width: 1920.,
            left: 150.,
            right: 355.,
            after_min: titlebar::MIN_DRAG_WIDTH,
        };
        let tabs = 560.;
        let (before, after) = side.gaps(tabs);
        assert_eq!(side.left + before + tabs / 2., side.width / 2.);
        assert_eq!(side.left + before + tabs + after + side.right, side.width);

        let compact = NavSpace {
            width: 650.,
            left: 132.,
            right: 337.,
            ..side
        };
        let tabs = MORE_WIDTH + 2. * GROUP_INSET + BUTTON_HEIGHT + TAB_GAP;
        assert!(tabs <= compact.tab_budget());
        let (before, after) = compact.gaps(tabs);
        assert!(before >= GROUP_GAP);
        assert_eq!(after, titlebar::MIN_DRAG_WIDTH);
        assert_eq!(
            compact.left + before + tabs + after + compact.right,
            compact.width
        );
    }
}
