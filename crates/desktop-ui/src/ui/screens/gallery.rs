use super::*;
use crate::ui::gallery::{DISSOLVE, Slide};

impl Library {
    pub(super) fn gallery_pointer_input(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let pointer = view.clone();
                w.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = pointer.update(cx, |s, _| s.gallery.input());
                    }
                });
                w.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = view.update(cx, |s, _| s.gallery.input());
                    }
                });
            },
        )
        .absolute()
        .size(px(0.))
    }

    fn gallery_slide(&self, slide: &Slide, w: &Window) -> Div {
        let viewport = w.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let gutter = (width * 0.05).clamp(24., 240.);
        let mut metadata = slide.kind.to_owned();
        if let Some(year) = slide.year {
            metadata.push_str(&format!("  ·  {year}"));
        }
        if let Some(minutes) = slide.minutes {
            metadata.push_str(&format!("  ·  {minutes} min"));
        }
        let wordmark = if let Some(logo) = self.artwork.get(slide.logo.clone()) {
            let fitted = ObjectFit::Contain.get_bounds(
                Bounds::new(
                    Point::default(),
                    size(px((width * 0.40).min(620.)), px((height * 0.16).min(170.))),
                ),
                logo.size(0),
            );
            div().child(img(logo).w(fitted.size.width).h(fitted.size.height))
        } else {
            let font = (width * 0.042).clamp(28., 76.);
            title(slide.name.clone(), font)
                .max_w(px((width * 0.72).min(1100.)))
                .line_height(px(font * 1.12))
                .line_clamp(2)
        };
        div()
            .absolute()
            .inset_0()
            .bg(gpui::black())
            .when_some(slide.picture(&self.artwork), |layer, (image, poster)| {
                if poster {
                    layer.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .justify_center()
                            .items_center()
                            .child(
                                img(image)
                                    .w(px(width * 0.62))
                                    .h(px(height * 0.84))
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                } else {
                    layer.child(
                        img(image)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                }
            })
            .child(artwork_hero_scrim())
            .child(
                div()
                    .absolute()
                    .left(px(gutter))
                    .bottom(px((height * 0.085).clamp(32., 120.)))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(accessibility::heading(
                        wordmark,
                        slide.name.clone().into(),
                        1,
                    ))
                    .child(label(metadata, 18., BODY)),
            )
    }

    pub(super) fn gallery_screen(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let session = self.gallery.session.as_ref().expect("active gallery");
        let animate = scrolling::animations_enabled(cx);
        let progress = |since: Instant| {
            if animate {
                ease_in_out((since.elapsed().as_secs_f32() / DISSOLVE.as_secs_f32()).min(1.))
            } else {
                1.
            }
        };
        let black = session.black_since.map_or(0., progress);
        let previous = session.previous();
        let mix = previous.map_or(1., |_| progress(session.changed));
        if black < 1. && (session.black_since.is_some() || mix < 1.) {
            w.request_animation_frame();
        }
        let wake = cx.listener(|s, _: &ScrollEvent, w, cx| {
            s.end_gallery(w, cx);
            cx.stop_propagation();
        });
        div()
            .track_focus(&self.focus)
            .children(accessibility::frame())
            .size_full()
            .relative()
            .overflow_hidden()
            .font_family(UI_FONT)
            .bg(gpui::black())
            .capture_key_down(|_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .capture_key_up(cx.listener(|s, _, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
                s.end_gallery(w, cx);
            }))
            .capture_any_mouse_down(cx.listener(|s, _, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
                s.end_gallery(w, cx);
            }))
            .on_mouse_move(cx.listener(|s, event: &MouseMoveEvent, w, cx| {
                if s.gallery.pointer_moved(event.position) {
                    s.end_gallery(w, cx);
                }
            }))
            .on_scroll(wake)
            .when(black < 1., |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(1. - black)
                        .when_some(previous.filter(|_| mix < 1.), |layer, slide| {
                            layer.child(self.gallery_slide(slide, w))
                        })
                        .child(self.gallery_slide(session.slide(), w).opacity(mix)),
                )
            })
    }
}
