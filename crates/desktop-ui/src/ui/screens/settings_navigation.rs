use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsRegion {
    Content,
    Tabs,
    Header,
}

type Target = (FocusHandle, Bounds<Pixels>, SettingsRegion);

struct SettingsLocation {
    page: SettingsPage,
    scroll: ScrollHandle,
    focus: Option<FocusHandle>,
}

pub(in crate::ui) struct SettingsOverlay {
    pub(super) page: SettingsPage,
    pub(super) compare_off: bool,
    pub(super) preview_started: Option<std::time::Instant>,
    pub(in crate::ui) scroll: ScrollHandle,
    pub(super) preview_glass: RefCell<crate::ui::glass::ArtworkGlass>,
    pub(super) preview_item: Option<(Option<String>, String)>,
    pub(super) blur_drag: Option<u8>,
    pub(super) focus: FocusHandle,
    pub(super) nav: SettingsNavigation,
    launcher: FocusHandle,
    history: Vec<SettingsLocation>,
    last_focus: Rc<RefCell<Option<FocusHandle>>>,
}

impl SettingsOverlay {
    pub(super) fn has_parent(&self) -> bool {
        !self.history.is_empty()
    }

    pub(super) fn reveal_focused(&self) -> impl IntoElement + use<> {
        let last_focus = self.last_focus.clone();
        let targets = self.nav.painted.clone();
        let content = self.scroll.clone();
        canvas(
            move |_, w, cx| {
                let focused = w.focused(cx);
                if *last_focus.borrow() == focused {
                    return;
                }
                last_focus.replace(focused.clone());
                let targets = targets.borrow();
                let Some((handle, bounds, region)) =
                    targets.iter().find(|(h, _, _)| Some(h) == focused.as_ref())
                else {
                    return;
                };
                let scroll = match region {
                    SettingsRegion::Content => &content,
                    SettingsRegion::Tabs | SettingsRegion::Header => return,
                };
                let offset = scroll.offset();
                let next = visible_offset(scroll, *bounds, px(8.));
                if next != offset.y {
                    let handle = handle.clone();
                    let scroll = scroll.clone();
                    // The layout is already prepainted. Reveal the target on the next frame.
                    w.defer(cx, move |w, _| {
                        if handle.is_focused(w) && scroll.offset() == offset {
                            scroll.set_offset(point(offset.x, next));
                            w.refresh();
                        }
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size(px(0.))
    }
}

fn visible_offset(scroll: &ScrollHandle, bounds: Bounds<Pixels>, padding: Pixels) -> Pixels {
    let viewport = scroll.bounds();
    let top = viewport.top() + padding;
    let bottom = viewport.bottom() - padding;
    let delta = if bounds.top() < top {
        top - bounds.top()
    } else if bounds.bottom() > bottom {
        bottom - bounds.bottom()
    } else {
        px(0.)
    };
    (scroll.offset().y + delta).clamp(-scroll.max_offset().y, px(0.))
}

#[derive(Default)]
pub(in crate::ui) struct SettingsNavigation {
    handles: RefCell<HashMap<ElementId, FocusHandle>>,
    painted: Rc<RefCell<Vec<Target>>>,
    return_to: Option<FocusHandle>,
    pub(super) shelf_announcement: String,
    pub(super) collapsed: std::collections::HashSet<&'static str>,
}

impl SettingsNavigation {
    fn button(&self, button: Stateful<Div>, region: SettingsRegion, cx: &App) -> Stateful<Div> {
        let id = Element::id(&button).expect("page controls have stable IDs");
        let handle = self.scope(id, cx).tab_stop(true);
        accessibility::focus(button, &handle)
            .relative()
            .child(self.marker(&handle, region))
    }

    pub(super) fn scope(&self, id: ElementId, cx: &App) -> FocusHandle {
        self.handles
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    pub(super) fn begin_layout(&self) {
        self.painted.borrow_mut().clear();
    }

    fn marker(&self, handle: &FocusHandle, region: SettingsRegion) -> AnyElement {
        let painted = self.painted.clone();
        let handle = handle.clone();
        canvas(
            move |bounds, _, _| painted.borrow_mut().push((handle, bounds, region)),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element()
    }

    pub(in crate::ui) fn remember(&mut self, w: &Window, cx: &App) {
        self.return_to = w
            .focused(cx)
            .filter(|h| self.painted.borrow().iter().any(|(f, _, _)| f == h));
    }

    pub(in crate::ui) fn restore(&mut self, w: &mut Window, cx: &mut App) -> bool {
        let Some(handle) = self.return_to.take() else {
            return false;
        };
        handle.focus(w, cx);
        true
    }
}

// Buttons may wrap into a new row when the window is resized. Pick the nearest
// control in the requested direction from the bounds of the current layout.
fn distance(key: &str, from: Bounds<Pixels>, to: Bounds<Pixels>) -> Option<(Pixels, Pixels)> {
    let row_overlap = from.top() < to.bottom() && to.top() < from.bottom();
    let horizontal_gap = (to.left() - from.right())
        .max(from.left() - to.right())
        .max(px(0.));
    match key {
        "left" if row_overlap && to.right() <= from.left() => {
            Some((from.left() - to.right(), px(0.)))
        }
        "right" if row_overlap && to.left() >= from.right() => {
            Some((to.left() - from.right(), px(0.)))
        }
        "up" if to.bottom() <= from.top() => Some((from.top() - to.bottom(), horizontal_gap)),
        "down" if to.top() >= from.bottom() => Some((to.top() - from.bottom(), horizontal_gap)),
        _ => None,
    }
}

impl Library {
    pub(in crate::ui) fn open_settings(
        &mut self,
        page: SettingsPage,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.popup_menu = None;
        self.downloads.set_activity_open(false);
        self.state.wheel_motion = None;
        self.state.shelf_motion = None;
        self.rebind = None;
        let active = w.focused(cx);
        if let Some(overlay) = self.settings_overlay.as_mut() {
            if overlay.page == page {
                return;
            }
            let focus = active.map(|handle| {
                if overlay
                    .nav
                    .painted
                    .borrow()
                    .iter()
                    .any(|(candidate, _, region)| {
                        *region == SettingsRegion::Tabs && *candidate == handle
                    })
                {
                    overlay.nav.scope(overlay.page.tab_target().into(), cx)
                } else {
                    handle
                }
            });
            overlay.history.push(SettingsLocation {
                page: overlay.page,
                scroll: std::mem::replace(&mut overlay.scroll, ScrollHandle::new()),
                focus,
            });
            overlay.page = page;
            overlay.blur_drag = None;
            overlay.compare_off = false;
            overlay.preview_started = None;
            overlay.focus.focus(w, cx);
        } else {
            let focus = cx.focus_handle();
            let nav = SettingsNavigation::default();
            nav.scope(page.tab_target().into(), cx).focus(w, cx);
            self.settings_overlay = Some(SettingsOverlay {
                page,
                compare_off: false,
                preview_started: None,
                scroll: ScrollHandle::new(),
                preview_glass: Default::default(),
                preview_item: None,
                blur_drag: None,
                focus,
                nav,
                launcher: active.unwrap_or_else(|| self.focus.clone()),
                history: Vec::new(),
                last_focus: Default::default(),
            });
        }
        if page == SettingsPage::Appearance {
            self.preview_motion(w, cx);
        }
        if matches!(page, SettingsPage::Display | SettingsPage::VideoQuality)
            && crate::player::PLAYBACK_CAPS.display_controls
        {
            self.read_display(w, cx);
        }
        if page == SettingsPage::Codecs
            && matches!(
                self.hardware_codec_scan,
                crate::hardware_codecs::Scan::Pending
            )
        {
            self.scan_hardware_codecs(w, cx);
        }
        cx.notify();
    }

    pub(in crate::ui) fn take_settings(
        &mut self,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<SettingsOverlay> {
        let mut overlay = self.settings_overlay.take()?;
        overlay.preview_glass.get_mut().clear(w, cx);
        Some(overlay)
    }

    pub(in crate::ui) fn close_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = self.take_settings(w, cx) {
            self.rebind = None;
            self.popup_menu = None;
            self.state.wheel_motion = None;
            overlay.launcher.focus(w, cx);
            cx.notify();
        }
    }

    pub(in crate::ui) fn back_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = self.settings_overlay.as_mut()
            && let Some(previous) = overlay.history.pop()
        {
            overlay.page = previous.page;
            overlay.compare_off = false;
            overlay.preview_started = None;
            overlay.blur_drag = None;
            overlay.scroll = previous.scroll;
            self.rebind = None;
            self.state.wheel_motion = None;
            previous
                .focus
                .unwrap_or_else(|| overlay.focus.clone())
                .focus(w, cx);
            cx.notify();
            return;
        }
        self.close_settings(w, cx);
    }

    pub(in crate::ui) fn settings_overlay_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx) || self.popup_menu.is_some() {
            return;
        }
        let typing = [
            &self.explore.address,
            &self.explore.key,
            &self.anime.app_id,
            &self.anime.pin,
            &self.services.mdb_input,
            &self.services.discord_input,
        ]
        .into_iter()
        .any(|input| input.read(cx).focus_handle(cx).is_focused(w))
            || self
                .custom_mpv_editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).focus_handle(cx).is_focused(w));
        match key {
            "escape" => self.close_settings(w, cx),
            "backspace" if !typing => self.back_settings(w, cx),
            _ if !typing && self.settings_blur_key(key, w, cx) => {}
            _ if !typing && self.settings_key(key, w, cx) => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn service_button(
        &self,
        cx: &App,
        id: &'static str,
        text: &'static str,
        glyph: Option<&'static str>,
        active: bool,
        in_settings: bool,
    ) -> Stateful<Div> {
        let button = pill(id, text, glyph, active);
        if in_settings {
            self.settings_button(button, cx)
        } else {
            button
        }
    }
    pub(super) fn settings_button(&self, button: Stateful<Div>, cx: &App) -> Stateful<Div> {
        if let Some(overlay) = &self.settings_overlay {
            overlay.nav.button(button, SettingsRegion::Content, cx)
        } else {
            button
        }
    }

    pub(super) fn tab_button(
        &self,
        overlay: &SettingsOverlay,
        button: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        overlay.nav.button(button, SettingsRegion::Tabs, cx)
    }

    pub(super) fn settings_header_button(
        &self,
        overlay: &SettingsOverlay,
        name: &'static str,
        glyph: &'static str,
        cx: &App,
    ) -> Stateful<Div> {
        let button = glyph_button(name, glyph)
            .w(px(44.))
            .h(px(42.))
            .focusable()
            .tab_stop(true)
            .border_1()
            .border_color(transparent_black())
            .hover(|d| d.bg(rgba(MICRO_FILL)))
            .active(|d| d.bg(rgba(GLASS_FILL)))
            .focus_visible(|d| d.border_color(rgb(FOCUS)));
        overlay.nav.button(button, SettingsRegion::Header, cx)
    }

    pub(super) fn page_button(&self, button: Stateful<Div>, cx: &App) -> Stateful<Div> {
        self.state
            .settings_nav
            .button(button, SettingsRegion::Content, cx)
    }

    pub(super) fn focus_page_button(&self, id: impl Into<ElementId>, w: &mut Window, cx: &mut App) {
        let nav = self
            .settings_overlay
            .as_ref()
            .map_or(&self.state.settings_nav, |overlay| &overlay.nav);
        if let Some(handle) = nav.handles.borrow().get(&id.into()) {
            handle.focus(w, cx);
        }
    }

    pub(super) fn settings_input(
        &self,
        input: &Entity<InputState>,
        name: &'static str,
        masked: bool,
        in_settings: bool,
        cx: &App,
    ) -> Div {
        // The Services panel owns these input entities when their forms are also
        // visible in the backdrop. Keep the background field out of its focus tree.
        if !in_settings
            && self
                .settings_overlay
                .as_ref()
                .is_some_and(|overlay| overlay.page == SettingsPage::Services)
        {
            return div()
                .w_full()
                .h(px(34.))
                .rounded_md()
                .border_1()
                .border_color(rgba(REST_EDGE))
                .px_3()
                .flex()
                .items_center()
                .child(label(name, 14., META));
        }
        let field = accessibility::field(Input::new(input), input, name, masked, cx);
        field.when_some(
            self.settings_overlay.as_ref().filter(|_| in_settings),
            |d, overlay| {
                d.child(
                    overlay
                        .nav
                        .marker(&input.read(cx).focus_handle(cx), SettingsRegion::Content),
                )
            },
        )
    }

    pub(in crate::ui) fn settings_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(key, "up" | "down" | "left" | "right") {
            return false;
        }
        let discover = self.settings_overlay.is_none()
            && matches!(self.state.screen, Screen::Discover)
            && self.popup_menu.is_none()
            && !self.navigation_focus.contains_focused(w, cx);
        if !discover && self.settings_overlay.is_none() {
            return false;
        }
        let (nav, scroll) = self
            .settings_overlay
            .as_ref()
            .map_or((&self.state.settings_nav, &self.state.scroll), |overlay| {
                (&overlay.nav, &overlay.scroll)
            });
        let painted = nav.painted.borrow();
        let current = painted.iter().find(|(h, _, _)| h.is_focused(w));
        if discover && current.is_none() && (key != "up" || self.state.shelf.is_some()) {
            return false;
        }
        let target = match current {
            None if !discover => painted
                .iter()
                .find(|(_, bounds, region)| {
                    *region == SettingsRegion::Content && bounds.top() >= scroll.bounds().top()
                })
                .or(painted.first()),
            None => painted.first(),
            Some((_, from, region)) => painted
                .iter()
                // Scrolled rows can sit behind the fixed header in layout coordinates.
                // Only enter content through the visible part of its viewport.
                .filter(|(_, bounds, candidate)| {
                    *region == SettingsRegion::Content
                        || *candidate != SettingsRegion::Content
                        || (key == "down" && bounds.bottom() > scroll.bounds().top())
                })
                .filter_map(|target| {
                    distance(key, *from, target.1).map(|distance| (distance, target))
                })
                .min_by_key(|(distance, _)| *distance)
                .map(|(_, target)| target),
        };
        if let Some((handle, bounds, _)) = target {
            handle.focus(w, cx);
            self.state.wheel_motion = None;
            if discover {
                scroll.set_offset(point(
                    scroll.offset().x,
                    visible_offset(scroll, *bounds, px(0.)),
                ));
            }
        } else if discover && key == "down" {
            return false;
        } else if discover && key == "up" && current.is_some() {
            self.navigation_focus.focus(w, cx);
            w.focus_next(cx);
        }
        if discover {
            self.keyboard = true;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::distance;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn directional_focus_prefers_a_same_column_control_in_the_next_row() {
        let bounds = |x, y| Bounds::new(point(px(x), px(y)), size(px(40.), px(30.)));
        let here = bounds(50., 0.);
        let adjacent = bounds(100., 0.);
        let below = bounds(50., 40.);
        let diagonal = bounds(0., 40.);
        assert!(distance("right", here, adjacent).is_some());
        assert!(distance("down", here, adjacent).is_none());
        assert!(distance("left", here, diagonal).is_none());
        assert!(distance("down", here, below).unwrap() < distance("down", here, diagonal).unwrap());
    }
}
