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
    progress: Option<(f32, Rgba)>,
) -> Div {
    let face = art
        .relative()
        .size_full()
        .when_some(progress, |d, (progress, accent)| {
            d.child(
                div()
                    .absolute()
                    .left(px(CARD_INSET))
                    .right(px(CARD_INSET))
                    .bottom(px(CARD_PROGRESS_BOTTOM))
                    .h(px(CARD_PROGRESS_HEIGHT))
                    .overflow_hidden()
                    .rounded_full()
                    .bg(rgba(0x000000aa))
                    .child(
                        div()
                            .h_full()
                            .w(relative(progress))
                            .rounded_full()
                            .bg(accent),
                    ),
            )
        });
    let frame = div().relative().flex_none().w(px(width)).h(px(height));
    let Some(action) = action else {
        return frame.child(face);
    };
    frame.child(MotionFace {
        active: selected,
        pointer: true,
        focus: None,
        duration: (0.16, 0.12),
        draw: Box::new(move |t, animate| {
            face.when(t > 0., |d| {
                let d = d.when(animate, |d| d.layer_translate(point(px(0.), px(-2. * t))));
                d.child(
                    action_reveal(t)
                        .absolute()
                        .bottom(px(if progress.is_some() {
                            CARD_PROGRESS_BOTTOM + CARD_PROGRESS_HEIGHT + CARD_INSET
                        } else {
                            CARD_INSET
                        }))
                        .left(px(CARD_INSET))
                        .child(action),
                )
            })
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
    use super::{Duration, Instant, Spring};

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
