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
        let picture = slide.picture(&self.artwork);
        let portrait = picture.as_ref().is_some_and(|(image, poster)| {
            let source = image.size(0);
            *poster || source.width.0 as f32 / (source.height.0.max(1) as f32) < 1.25
        });
        let beside_art = portrait && width >= 1000. && width / height.max(1.) >= 1.40;
        let copy_width = if beside_art {
            width * 0.40
        } else {
            width - 2. * gutter
        };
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
                    size(px(copy_width.min(620.)), px((height * 0.14).min(158.))),
                ),
                logo.size(0),
            );
            div().child(img(logo).w(fitted.size.width).h(fitted.size.height))
        } else {
            let font = (width * 0.042).clamp(28., 76.);
            title(slide.name.clone(), font)
                .max_w(px(copy_width.min(900.)))
                .line_height(px(font * 1.12))
                .line_clamp(2)
        };
        div()
            .absolute()
            .inset_0()
            .bg(gpui::black())
            .when_some(picture, |layer, (image, _)| {
                if portrait {
                    layer.child(
                        div()
                            .absolute()
                            .top(px(height * 0.055))
                            .h(px(height * if beside_art { 0.89 } else { 0.66 }))
                            .left(px(if beside_art { width * 0.47 } else { gutter }))
                            .right(px(gutter))
                            .flex()
                            .justify_center()
                            .items_center()
                            .child(img(image).size_full().object_fit(ObjectFit::Contain)),
                    )
                } else {
                    let source = image.size(0);
                    let aspect = source.width.0 as f32 / source.height.0.max(1) as f32;
                    let art_width = width.min(height * aspect * 1.25);
                    let margin = (width - art_width) / 2.;
                    layer.child(
                        div()
                            .absolute()
                            .left(px(margin))
                            .top_0()
                            .h_full()
                            .w(px(art_width))
                            .child(img(image).size_full().object_fit(ObjectFit::Cover))
                            .when(margin > 1., |d| {
                                d.child(coat(90., 0x000000ff, 0x00000000, 0., 0.13))
                                    .child(coat(90., 0x00000000, 0x000000ff, 0.87, 1.))
                            }),
                    )
                }
            })
            .when(!portrait, |layer| layer.child(artwork_hero_scrim()))
            .child(
                div()
                    .absolute()
                    .left(px(gutter))
                    .bottom(px((height
                        * if portrait && !beside_art {
                            0.055
                        } else {
                            0.085
                        })
                    .clamp(24., 120.)))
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
