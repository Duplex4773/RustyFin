use super::*;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};

const WHEEL_DURATION: Duration = Duration::from_millis(125);
const SHELF_DURATION: Duration = Duration::from_millis(165);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Page,
    Settings,
    SettingsSidebar,
    Shelf(ShelfKind),
    PlayerMenu(PlayerMenu),
    Lyrics,
}

impl Surface {
    fn duration(self) -> Duration {
        match self {
            Self::Shelf(_) => SHELF_DURATION,
            _ => WHEEL_DURATION,
        }
    }
}

pub(super) struct WheelMotion {
    surface: Surface,
    start: Pixels,
    position: Pixels,
    target: Pixels,
    initial_speed: f32,
    started: Instant,
}

impl WheelMotion {
    fn push(
        previous: Option<Self>,
        surface: Surface,
        position: Pixels,
        delta: Pixels,
        limit: Pixels,
        now: Instant,
    ) -> Option<Self> {
        let previous = previous.filter(|motion| {
            motion.surface == surface
                && motion.position == position
                && (motion.target > position) == (delta > px(0.))
        });
        let base = previous.as_ref().map_or(position, |motion| motion.target);
        let target = (base + delta).clamp(-limit, px(0.));
        if position == target {
            return None;
        }
        let shelf = matches!(surface, Surface::Shelf(_));
        // Repeated input against an already queued edge doesn't extend the animation.
        if previous
            .as_ref()
            .is_some_and(|motion| motion.target == target)
        {
            return previous;
        }
        // Advance the outgoing curve to the event time. Inputs can arrive between
        // frames, and each must extend the destination without jumping the offset
        // or repeatedly restarting the curve from the last painted frame.
        let outgoing = previous.as_ref().map(|motion| motion.sample(now));
        let start = if shelf {
            position
        } else {
            outgoing.map_or(position, |(at, _)| at.clamp(-limit, px(0.)))
        };
        let speed = f32::from(target - start) / surface.duration().as_secs_f32();
        let initial_speed = outgoing
            .map_or(speed * if shelf { 1.6 } else { 1.25 }, |(_, velocity)| {
                velocity.clamp((3. * speed).min(0.), (3. * speed).max(0.))
            });
        Some(Self {
            surface,
            start,
            position: start,
            target,
            initial_speed,
            started: now,
        })
    }

    fn sample(&self, now: Instant) -> (Pixels, f32) {
        let duration = self.surface.duration().as_secs_f32();
        let t = (now.saturating_duration_since(self.started).as_secs_f32() / duration).min(1.);
        let remaining = 1. - t;
        let distance = f32::from(self.target - self.start);
        let tangent = self.initial_speed * duration;
        // A monotone cubic eases into rest with a bounded initial slope, so
        // rapid notches carry their motion without overshooting an edge.
        let offset = t * t * (3. - 2. * t) * distance + t * remaining * remaining * tangent;
        let speed = remaining * (6. * t * distance + (1. - 3. * t) * tangent) / duration;
        (self.start + px(offset), speed)
    }

    fn advance(&mut self, now: Instant, limit: Pixels, animate: bool) -> bool {
        let target = self.target.clamp(-limit, px(0.));
        self.position =
            if animate && now.saturating_duration_since(self.started) < self.surface.duration() {
                self.sample(now).0.clamp(-limit, px(0.))
            } else {
                target
            };
        self.position != target
    }
}

#[derive(Default)]
struct ReduceMotion(bool);

impl Global for ReduceMotion {}

pub(super) fn apply_motion_preference(reduce: bool, cx: &mut App) {
    if cx
        .try_global::<ReduceMotion>()
        .is_none_or(|current| current.0 != reduce)
    {
        cx.set_global(ReduceMotion(reduce));
    }
}

pub(super) fn animations_enabled(cx: &App) -> bool {
    !cx.try_global::<ReduceMotion>().is_some_and(|value| value.0) && system_animations_enabled()
}

pub(super) fn system_animations_enabled() -> bool {
    // Every visible card uses this preference. Refresh it periodically to respect
    // Windows changes without a system call for every card on every frame.
    thread_local! { static CACHED: std::cell::Cell<Option<(Instant, bool)>> = const { std::cell::Cell::new(None) }; }
    CACHED.with(|cache| {
        let now = Instant::now();
        if let Some((last, enabled)) = cache.get()
            && now.duration_since(last) < Duration::from_millis(500)
        {
            return enabled;
        }
        let enabled = read_animation_preference();
        cache.set(Some((now, enabled)));
        enabled
    })
}

#[cfg(target_os = "windows")]
fn read_animation_preference() -> bool {
    let mut enabled = windows::core::BOOL::default();
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
    }
    .is_ok()
        && enabled.as_bool()
}

impl ViewState {
    fn wheel_input(
        &mut self,
        surface: Surface,
        handle: &ScrollHandle,
        delta: ScrollDelta,
        before: Pixels,
        now: Instant,
        animate: bool,
    ) {
        let previous = self.wheel_motion.take();
        self.shelf_motion = None;
        let offset = handle.offset();
        if !matches!(delta, ScrollDelta::Lines(_)) || offset.y == before || !animate {
            return;
        }
        // GPUI has already picked the scroll target and converted lines to
        // pixels. Use that distance for ordinary and high-resolution wheels.
        let limit = handle.max_offset().y;
        let position = before.clamp(-limit, px(0.));
        self.wheel_motion =
            WheelMotion::push(previous, surface, position, offset.y - before, limit, now);
        let applied = self.wheel_motion.as_ref().map_or(position, |m| m.position);
        handle.set_offset(point(offset.x, applied));
    }

    pub(super) fn page_scroll(&self) -> ScrollHandle {
        if matches!(self.screen, Screen::Library(..)) {
            self.wall.scroll.0.borrow().base_handle.clone()
        } else {
            self.scroll.clone()
        }
    }
}

impl Library {
    pub(super) fn page_shelf(
        &mut self,
        kind: ShelfKind,
        handle: &ScrollHandle,
        delta: Pixels,
        cx: &mut Context<Self>,
    ) {
        let offset = handle.offset();
        let limit = handle.max_offset().x;
        self.state.wheel_motion = None;
        self.state.shelf_motion = if animations_enabled(cx) {
            WheelMotion::push(
                self.state.shelf_motion.take(),
                Surface::Shelf(kind),
                offset.x,
                delta,
                limit,
                Instant::now(),
            )
        } else {
            handle.set_offset(point((offset.x + delta).clamp(-limit, px(0.)), offset.y));
            None
        };
        cx.notify();
    }

    pub(super) fn advance_shelf(&mut self, animate: bool, w: &Window) {
        let Some(mut motion) = self.state.shelf_motion.take() else {
            return;
        };
        let Some((_, handle)) = self
            .shelves
            .iter()
            .zip(&self.shelf_scroll)
            .find(|(shelf, _)| motion.surface == Surface::Shelf(shelf.kind))
        else {
            return;
        };
        let offset = handle.offset();
        if offset.x != motion.position {
            return;
        }
        let moving = motion.advance(Instant::now(), handle.max_offset().x, animate);
        handle.set_offset(point(motion.position, offset.y));
        if moving {
            self.state.shelf_motion = Some(motion);
            w.request_animation_frame();
        }
    }

    fn primary_scroll_surface(&self) -> Option<(Surface, ScrollHandle)> {
        Some(match self.player.as_ref().filter(|_| !self.controls.mini) {
            Some(p) if p.panel_open => (
                Surface::PlayerMenu(self.controls.menu),
                self.menu_focus.scroll.clone(),
            ),
            Some(p) if p.audio_only => (Surface::Lyrics, self.controls.lyric_scroll.clone()),
            Some(_) => return None,
            None => self
                .settings_overlay
                .as_ref()
                .filter(|_| self.adding_connection.is_none())
                .map_or_else(
                    || (Surface::Page, self.state.page_scroll()),
                    |overlay| (Surface::Settings, overlay.scroll.clone()),
                ),
        })
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn scroll_with_controller(
        &mut self,
        delta: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.server.is_none()
            || self.gallery.session.is_some()
            || self.adding_connection.is_some()
            || self.popup_menu.is_some()
            || self.downloads.activity_open
            || self.search_keyboard.is_some()
            || self.state.editor.is_some()
            || self.filters_open
            || w.has_active_dialog(cx)
        {
            return;
        }
        self.gallery.input();
        let Some((surface, mut handle)) = self.primary_scroll_surface() else {
            return;
        };
        if surface == Surface::Settings
            && let Some(overlay) = &self.settings_overlay
        {
            handle = overlay.controller_scroll_handle(w, cx);
        }
        let offset = handle.offset();
        let next = (offset.y + px(delta)).clamp(-handle.max_offset().y, px(0.));
        if next != offset.y {
            self.state.wheel_motion = None;
            handle.set_offset(point(offset.x, next));
            cx.notify();
        }
    }

    pub(super) fn smooth_scrolling(
        &mut self,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Some(primary) = self.primary_scroll_surface() else {
            self.state.wheel_motion = None;
            return None;
        };
        let sidebar = self
            .settings_overlay
            .as_ref()
            .filter(|_| self.adding_connection.is_none() && primary.0 == Surface::Settings)
            .map(|overlay| (Surface::SettingsSidebar, overlay.sidebar_scroll.clone()));
        let surfaces = [Some(primary), sidebar];
        if let Some(mut motion) = self.state.wheel_motion.take()
            && let Some((_, handle)) = surfaces
                .iter()
                .flatten()
                .find(|(surface, _)| *surface == motion.surface)
            && motion.position == handle.offset().y
        {
            let moving = motion.advance(
                Instant::now(),
                handle.max_offset().y,
                animations_enabled(cx),
            );
            handle.set_offset(point(handle.offset().x, motion.position));
            if moving {
                self.state.wheel_motion = Some(motion);
                w.request_animation_frame();
            }
        }

        let view = cx.weak_entity();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    let mut before = [px(0.); 2];
                    // The root is painted before the scroll containers. Observe the offset
                    // around GPUI's wheel dispatch so its hit testing selects the recipient,
                    // including when a popup or the alphabet rail owns the gesture.
                    w.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            for (index, (_, handle)) in surfaces.iter().flatten().enumerate() {
                                before[index] = handle.offset().y;
                            }
                        } else if let Some((index, (surface, handle))) = surfaces
                            .iter()
                            .flatten()
                            .enumerate()
                            .find(|(index, (_, handle))| {
                                handle.offset().y != before[*index]
                                    || (event.delta.precise()
                                        && handle.bounds().contains(&event.position))
                            })
                        {
                            let _ = view.update(cx, |s, cx| {
                                s.formats.expanded = None;
                                s.artwork.glass.lighting.scrolling();
                                s.state.wheel_input(
                                    *surface,
                                    handle,
                                    event.delta,
                                    before[index],
                                    Instant::now(),
                                    animations_enabled(cx),
                                );
                                if s.state.wheel_motion.is_some() {
                                    cx.notify();
                                }
                            });
                        }
                    });
                },
            )
            .absolute()
            .size(px(0.)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Screen, ScrollDelta, ShelfKind, Surface, ViewState, WheelMotion};
    use gpui::{point, px};
    use std::time::{Duration, Instant};

    #[test]
    fn wheel_notches_accumulate_and_reversing_discards_pending_distance() {
        let start = Instant::now();
        let limit = px(400.);
        let mut m =
            WheelMotion::push(None, Surface::Page, px(-80.), px(-50.), limit, start).unwrap();
        let next = start + Duration::from_millis(16);
        m.advance(next, limit, true);
        let position = m.position;
        assert!(position < px(-80.) && position > px(-130.));
        let m = WheelMotion::push(Some(m), Surface::Page, position, px(-50.), limit, next).unwrap();
        assert_eq!(m.target, px(-180.));
        let mut m =
            WheelMotion::push(Some(m), Surface::Page, position, px(30.), limit, next).unwrap();
        assert_eq!(m.target, position + px(30.));
        m.advance(next + Duration::from_millis(8), limit, true);
        assert!(m.position > position);
        assert!(WheelMotion::push(None, Surface::Page, -limit, px(-40.), limit, start).is_none());
    }

    #[test]
    fn queued_notches_are_continuous_independent_of_frame_rate() {
        let now = Instant::now();
        let limit = px(500.);
        let mut m = WheelMotion::push(None, Surface::Page, px(0.), px(-40.), limit, now).unwrap();
        m = WheelMotion::push(Some(m), Surface::Page, px(0.), px(-40.), limit, now).unwrap();
        assert_eq!(m.position, px(0.));
        assert_eq!(m.target, px(-80.));
        let event = now + Duration::from_millis(9);
        let (position, speed) = m.sample(event);
        assert!(position < px(0.) && position > px(-15.));
        // A third notch arrives before any animation frame has been painted.
        m = WheelMotion::push(Some(m), Surface::Page, px(0.), px(-40.), limit, event).unwrap();
        assert_eq!(m.position, position);
        assert_eq!(m.sample(event).1, speed);
        assert_eq!(m.target, px(-120.));
        assert!(!m.advance(event + super::WHEEL_DURATION, limit, true));
        assert_eq!(m.position, px(-120.));
    }

    #[test]
    fn repeated_notches_at_the_edge_preserve_the_arrival_time() {
        let now = Instant::now();
        let limit = px(50.);
        let m = WheelMotion::push(None, Surface::Page, px(-20.), px(-40.), limit, now).unwrap();
        let mut m = WheelMotion::push(
            Some(m),
            Surface::Page,
            px(-20.),
            px(-40.),
            limit,
            now + Duration::from_millis(60),
        )
        .unwrap();
        assert!(!m.advance(now + super::WHEEL_DURATION, limit, true));
        assert_eq!(m.position, -limit);
    }

    #[test]
    fn shelf_page_buttons_still_animate_across_the_full_page() {
        let now = Instant::now();
        let limit = px(500.);
        let mut m = WheelMotion::push(
            None,
            Surface::Shelf(ShelfKind::Continue),
            px(0.),
            -limit,
            limit,
            now,
        )
        .unwrap();
        assert_eq!(m.position, px(0.));
        assert!(m.advance(now + Duration::from_millis(100), limit, true));
        assert!(!m.advance(now + Duration::from_millis(165), limit, true));
        assert_eq!(m.position, -limit);
    }

    #[test]
    fn travel_depends_on_elapsed_time_and_settles_at_the_edge() {
        let start = Instant::now();
        let limit = px(500.);
        let at = |millis| start + Duration::from_millis(millis);
        let motion =
            || WheelMotion::push(None, Surface::Page, px(-350.), px(-300.), limit, start).unwrap();
        let mut a = motion();
        let mut b = motion();
        a.advance(at(48), limit, true);
        for millis in [8, 16, 24, 32, 40, 48] {
            b.advance(at(millis), limit, true);
        }
        assert!((a.position - b.position).abs() < px(0.01));
        assert!(!b.advance(at(165), limit, true));
        assert_eq!(b.position, -limit);
    }

    #[test]
    fn pixel_gestures_cancel_the_wheel_and_keep_the_native_offset() {
        let now = Instant::now();
        let mut view = ViewState::new(Screen::Discover);
        let handle = view.page_scroll();
        view.wheel_motion =
            WheelMotion::push(None, Surface::Page, px(-24.), px(-96.), px(400.), now);
        let native = point(px(0.), px(-28.5));
        handle.set_offset(native);
        view.wheel_input(
            Surface::Page,
            &handle,
            ScrollDelta::Pixels(point(px(0.), px(-4.5))),
            px(-24.),
            now,
            true,
        );
        assert!(view.wheel_motion.is_none());
        assert_eq!(handle.offset(), native);
    }

    #[test]
    fn fractional_travel_is_monotone_and_respects_reduced_motion_and_new_bounds() {
        let start = Instant::now();
        let limit = px(200.);
        let mut motion =
            WheelMotion::push(None, Surface::Page, px(-100.), px(-11.5), limit, start).unwrap();
        for millis in [8, 16, 32, 64, 80] {
            let before = motion.position;
            assert!(motion.advance(start + Duration::from_millis(millis), limit, true));
            assert!(motion.position < before && motion.position > px(-111.5));
        }
        assert!(!motion.advance(start + Duration::from_millis(130), px(109.), false));
        assert_eq!(motion.position, px(-109.));
    }
}

#[cfg(target_os = "linux")]
fn read_animation_preference() -> bool {
    true
}
