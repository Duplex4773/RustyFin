use super::*;
use std::{cell::Cell, rc::Rc};

/// The hit target owns the transition. A size change affects only the painted face.
#[derive(IntoElement)]
pub(super) struct MotionFace {
    pub active: bool,
    pub pointer: bool,
    pub focus: Option<FocusHandle>,
    pub duration: (f32, f32),
    pub draw: Box<dyn FnOnce(f32, bool) -> Div>,
}

// Exact critically damped spring in wall-clock time. Carry velocity across
// direction changes so crossing several cards quickly never resets a face to rest.
pub(super) struct Spring {
    from: f32,
    target: f32,
    velocity: f32,
    started: Instant,
}

impl Spring {
    pub fn settled(at: f32, now: Instant) -> Self {
        Self {
            from: at,
            target: at,
            velocity: 0.,
            started: now,
        }
    }

    pub fn advance(
        &mut self,
        target: f32,
        now: Instant,
        durations: (f32, f32),
        animate: bool,
    ) -> (f32, bool) {
        if !animate {
            *self = Self::settled(target, now);
            return (target, false);
        }
        let duration = if self.target >= self.from {
            durations.0
        } else {
            durations.1
        };
        let omega = 9. / duration.max(0.001);
        let dt = now.duration_since(self.started).as_secs_f32();
        let offset = self.from - self.target;
        let speed = self.velocity + omega * offset;
        let decay = (-omega * dt).exp();
        let x = self.target + (offset + speed * dt) * decay;
        let v = (self.velocity - omega * speed * dt) * decay;
        if (x - target).abs() < 0.001 && v.abs() < 0.06 {
            *self = Self::settled(target, now);
            return (target, false);
        }
        if self.target != target {
            *self = Self {
                from: x,
                target,
                velocity: v,
                started: now,
            };
        }
        (x.clamp(0., 1.), true)
    }
}

struct Travel {
    inside: Rc<Cell<bool>>,
    spring: Spring,
}

impl RenderOnce for MotionFace {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let focused = self.active
            || self
                .focus
                .as_ref()
                .is_some_and(|h| h.contains_focused(w, cx));
        let animate = scrolling::animations_enabled(cx);
        let (inside, value) = w.with_global_id("face-motion".into(), |id, w| {
            w.with_element_state(id, |last: Option<Travel>, w| {
                let now = Instant::now();
                let mut state = last.unwrap_or_else(|| Travel {
                    inside: Default::default(),
                    spring: Spring::settled(0., now),
                });
                let target = if focused || state.inside.get() {
                    1.
                } else {
                    0.
                };
                let (value, moving) = state.spring.advance(target, now, self.duration, animate);
                if moving {
                    w.request_animation_frame();
                }
                ((state.inside.clone(), value), state)
            })
        });
        (self.draw)(value, animate)
            .id("face-pointer")
            .when(self.pointer, |d| {
                d.on_hover(move |hot, w, _| {
                    if inside.replace(*hot) != *hot {
                        w.refresh();
                    }
                })
            })
    }
}

pub(super) fn raised_bounds(slot: Bounds<Pixels>, value: f32, animate: bool) -> Bounds<Pixels> {
    if value == 0. || !animate {
        return slot;
    }
    lift_bounds(slot, value)
}

fn lift_bounds(slot: Bounds<Pixels>, value: f32) -> Bounds<Pixels> {
    let grow_x = slot.size.width * 0.015;
    let grow_y = slot.size.height * 0.015;
    let rise = px(2.);
    // The zoom and translation share the space above the artwork. Leave room for rounding.
    let lift = value * (px(POSTER_HEADROOM - 0.5) / (grow_y + rise)).min(1.);
    let dx = grow_x * lift;
    let dy = grow_y * lift;
    Bounds::new(
        slot.origin - point(dx, dy + rise * lift),
        size(slot.size.width + dx * 2., slot.size.height + dy * 2.),
    )
}

pub(super) fn raised_art(face: Div, bounds: Bounds<Pixels>, value: f32) -> Div {
    face.absolute()
        .left(bounds.left())
        .top(bounds.top())
        .w(bounds.size.width)
        .h(bounds.size.height)
        .when(value > 0., |d| {
            d.shadow(vec![BoxShadow {
                inset: false,
                color: Rgba {
                    a: 0.28 * value,
                    ..rgb(0)
                }
                .into(),
                offset: point(px(0.), px(4. * value)),
                blur_radius: px(12. * value),
                spread_radius: px(0.),
            }])
        })
}

pub(super) fn art_slot(art: Div, width: f32, height: f32, selected: bool) -> Div {
    art_actions(art, width, height, selected, None)
}

pub(super) fn art_actions(
    art: Div,
    width: f32,
    height: f32,
    selected: bool,
    action: Option<AnyElement>,
) -> Div {
    art_card(art, width, height, selected, action, None)
}

pub(super) fn art_card(
    art: Div,
    width: f32,
    height: f32,
    selected: bool,
    action: Option<AnyElement>,
    progress: Option<f32>,
) -> Div {
    let slot = Bounds::new(Point::default(), size(px(width), px(height)));
    div()
        .relative()
        .flex_none()
        .w(slot.size.width)
        .h(slot.size.height)
        .child(MotionFace {
            active: selected,
            pointer: true,
            focus: None,
            duration: (0.205, 0.175),
            draw: Box::new(move |t, animate| {
                div().relative().size_full().child(
                    raised_art(art, raised_bounds(slot, t, animate), t)
                        .when_some(progress, |d, progress| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(px(4.))
                                    .right(px(4.))
                                    .bottom(px(3.))
                                    .h(px(2. + t * 2.))
                                    .overflow_hidden()
                                    .rounded_full()
                                    .bg(rgba(0x000000b0))
                                    .child(div().h_full().w(relative(progress)).bg(rgb(TEXT))),
                            )
                        })
                        .when_some(action.filter(|_| t > 0.), |d, button| {
                            d.child(
                                action_reveal(t)
                                    .absolute()
                                    .bottom(px(7.))
                                    .right(px(7.))
                                    .child(button),
                            )
                        })
                        .when(!selected && t > 0., |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(Rgba {
                                        a: 0.10 + 0.58 * t,
                                        ..rgb(0xffffff)
                                    }),
                            )
                        }),
                )
            }),
        })
}

pub(super) fn action_reveal(progress: f32) -> Div {
    div().opacity(progress).when(progress < 1., |d| {
        d.layer_translate(point(px(0.), px(5. * (1. - progress))))
    })
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Duration, Instant, POSTER_HEADROOM, Spring, lift_bounds, point, px, size};

    #[test]
    fn card_artwork_keeps_its_top_inside_the_reserved_space_at_full_lift() {
        for (width, height) in [(232., 130.), (155., 233.), (254., 381.), (360., 540.)] {
            let slot = Bounds::new(
                point(px(24.), px(POSTER_HEADROOM)),
                size(px(width), px(height)),
            );
            let raised = lift_bounds(slot, 1.);
            assert_eq!(lift_bounds(slot, 0.), slot);
            assert!(raised.top() >= px(0.49) && raised.top() < slot.top());
            assert!(raised.size.width > slot.size.width && raised.size.height > slot.size.height);
        }
    }

    #[test]
    fn focus_spring_retargets_in_place_and_snaps_for_reduced_motion() {
        let now = Instant::now();
        let mut spring = Spring::settled(0., now);
        let duration = (0.20, 0.16);
        assert_eq!(spring.advance(1., now, duration, true), (0., true));
        let later = now + Duration::from_millis(50);
        let (before, _) = spring.advance(1., later, duration, true);
        assert!(before > 0. && before < 1.);
        assert_eq!(spring.advance(0., later, duration, true).0, before);
        assert_eq!(
            spring.advance(0., later + Duration::from_millis(220), duration, true),
            (0., false)
        );
        assert_eq!(
            spring.advance(1., later + Duration::from_millis(240), duration, false),
            (1., false)
        );
    }
}
