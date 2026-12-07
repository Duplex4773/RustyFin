use super::*;
use rustyfin_core::timeline::{chapter_at_ticks, seconds_from_ticks};
use std::ops::Range;

fn visible_chapters(
    len: usize,
    count: usize,
    first: Option<usize>,
    current: Option<usize>,
) -> Range<usize> {
    let start = first
        .unwrap_or_else(|| current.unwrap_or(0).saturating_sub(count / 2))
        .min(len.saturating_sub(count));
    start..(start + count).min(len)
}

fn chapter_progress(position: u64, start: u64, end: Option<u64>) -> Option<f32> {
    let duration = end?.checked_sub(start).filter(|n| *n > 0)?;
    Some((position.saturating_sub(start).min(duration) as f64 / duration as f64) as f32)
}

impl Library {
    pub(in crate::ui) fn chapter_window(&self, item: &Item, w: &Window) -> Range<usize> {
        let chapters = item.chapters.as_deref().unwrap_or_default();
        let count = ((series::content_width(w) / 200.) as usize).clamp(1, 6);
        visible_chapters(
            chapters.len(),
            count,
            self.state.chapter_start,
            chapter_at_ticks(chapters, item.position()),
        )
    }

    pub(super) fn chapter_programme(
        &self,
        item: &Item,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let chapters = item.chapters.as_deref()?;
        if chapters.is_empty() || item.kind != "Movie" {
            return None;
        }
        let range = self.chapter_window(item, w);
        let current = (item.position() > 0)
            .then(|| chapter_at_ticks(chapters, item.position()))
            .flatten();
        let count = range.len();
        let width =
            ((series::content_width(w) - 12. * (count - 1) as f32) / count as f32).min(356.);
        let can_play = self.can_play_title(item);
        let accent = self
            .marquee_image(item, w)
            .as_deref()
            .and_then(|art| self.artwork.episode_accent(art))
            .unwrap_or(rgb(0xdab782));
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(section_heading("Chapters", 22.))
            .when_some(current, |d, i| {
                d.child(metadata_label(
                    format!("{} of {}", i + 1, chapters.len()),
                    13.,
                    BODY,
                ))
            });
        for (name, glyph, start, show) in [
            (
                "Previous chapters",
                PREV,
                range.start.saturating_sub(count),
                range.start > 0,
            ),
            ("Next chapters", NEXT, range.end, range.end < chapters.len()),
        ] {
            if show {
                header = header.child(glyph_button(name, glyph).on_click(cx.listener(
                    move |s, _, w, cx| {
                        s.state.chapter_start = Some(start);
                        s.load_artwork(w, cx);
                        cx.notify();
                    },
                )));
            }
        }
        let cards = div()
            .flex()
            .gap(px(12.))
            .children(range.enumerate().map(|(slot, i)| {
                let chapter = &chapters[i];
                let at = chapter.start_seconds();
                let stamp = clock(at);
                let name = chapter
                    .name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Chapter {}", i + 1));
                let active = Some(i) == current;
                let focus = self.chapter_focus[slot].clone();
                let saved = active.then(|| clock(seconds_from_ticks(item.position())));
                let progress = active
                    .then(|| {
                        chapter_progress(
                            item.position(),
                            chapter.start_position_ticks,
                            chapters
                                .get(i + 1)
                                .map(|c| c.start_position_ticks)
                                .or(item.run_time_ticks),
                        )
                    })
                    .flatten();
                let art = self
                    .artwork
                    .get(item.art(ArtKind::Chapter(i)))
                    .or_else(|| self.artwork.chapter_tiles.get(i));
                let title_art = art.is_none().then(|| self.marquee_image(item, w)).flatten();
                let caption = saved.clone();
                let accessible = format!(
                    "Play chapter {}, {name}, from {stamp}{}",
                    i + 1,
                    saved
                        .map(|s| format!(". Resume is at {s}"))
                        .unwrap_or_default()
                );
                let face = MotionFace {
                    active: false,
                    pointer: can_play,
                    focus: can_play.then(|| focus.clone()),
                    duration: (0.18, 0.14),
                    draw: Box::new(move |t, animate| {
                        let still = div()
                            .relative()
                            .w_full()
                            .h(px(width * 9. / 16.))
                            .rounded(px(6.))
                            .overflow_hidden()
                            .bg(rgb(SURFACE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(art.is_none(), |d| {
                                d.when_some(title_art, |d, im| {
                                    d.child(
                                        img(im)
                                            .absolute()
                                            .inset_0()
                                            .size_full()
                                            .object_fit(ObjectFit::Cover)
                                            .rounded(px(6.))
                                            .opacity(0.17),
                                    )
                                })
                                .child(
                                    div()
                                        .relative()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .child(label("CHAPTER", 11., BODY))
                                        .child(
                                            title(format!("{:02}", i + 1), 32.).text_color(accent),
                                        ),
                                )
                            })
                            .when_some(art, |d, im| {
                                d.child(
                                    canvas(
                                        |_, _, _| (),
                                        move |bounds, _, w, _| {
                                            // Zoom the sampled image underneath a stationary rounded frame.
                                            let fit =
                                                ObjectFit::Cover.get_bounds(bounds, im.size(0));
                                            let zoom = if animate { 1. + 0.035 * t } else { 1. };
                                            let image_bounds = Bounds::centered_at(
                                                bounds.center(),
                                                fit.size.map(|side| side * zoom),
                                            );
                                            let _ = w.paint_image(
                                                bounds,
                                                image_bounds,
                                                gpui::Corners::all(px(6.)),
                                                im,
                                                0,
                                                false,
                                            );
                                        },
                                    )
                                    .absolute()
                                    .inset_0()
                                    .size_full(),
                                )
                            })
                            .when_some(caption, |d, at| {
                                d.child(
                                    metadata_label(format!("You’re here · {at}"), 12., TEXT)
                                        .absolute()
                                        .left_1()
                                        .top_1()
                                        .px_2()
                                        .rounded_md()
                                        .bg(rgba(0x08090cee)),
                                )
                            })
                            .child(
                                label(
                                    if t > 0.01 {
                                        format!("Play from {stamp}")
                                    } else {
                                        stamp
                                    },
                                    12.,
                                    TEXT,
                                )
                                .absolute()
                                .bottom_2()
                                .right_1()
                                .px_2()
                                .rounded_md()
                                .bg(rgba(INK_BACKING)),
                            )
                            .when_some(progress, |d, fraction| {
                                d.child(
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .left(px(6.))
                                        .right(px(6.))
                                        .h(px(3.))
                                        .bg(rgba(0xffffff45))
                                        .child(div().h_full().w(relative(fraction)).bg(accent)),
                                )
                            });
                        div()
                            .min_w_0()
                            .w_full()
                            .child(still)
                            .child(title(name, 15.).mt_1().truncate())
                    }),
                };
                if !can_play {
                    return div()
                        .id(("offline-chapter", i))
                        .w(px(width))
                        .opacity(0.65)
                        .child(face)
                        .into_any_element();
                }
                let control = div()
                    .id(("movie-chapter", i))
                    .tab_stop(true)
                    .rounded_md()
                    .cursor_pointer()
                    .border_2()
                    .border_color(if active { accent } else { rgba(0) })
                    .min_w_0()
                    .flex_1()
                    .max_w(px(width))
                    .overflow_hidden()
                    .hover(|d| d.border_color(rgb(MUTED)))
                    .focus(|d| d.border_color(rgb(FOCUS)))
                    .child(face);
                let target = item.clone();
                accessibility::focus(
                    accessibility::button(control, accessible, Some(focus.clone()), false),
                    &focus,
                )
                .on_click(
                    cx.listener(move |s, _, w, cx| s.play_item_at(target.clone(), Some(at), w, cx)),
                )
                .into_any_element()
            }));
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .py_4()
                .child(
                    div()
                        .w(px(series::content_width(w)))
                        .child(header)
                        .child(cards.mt_2()),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{chapter_progress, visible_chapters};
    #[test]
    fn saved_progress_is_relative_to_this_chapter() {
        assert_eq!(chapter_progress(347, 295, Some(420)), Some(52. / 125.));
        assert_eq!(chapter_progress(421, 295, Some(420)), Some(1.));
        assert_eq!(chapter_progress(347, 295, None), None);
        assert_eq!(chapter_progress(347, 295, Some(295)), None);
    }
    #[test]
    fn chapter_pages_follow_resume_and_clamp_after_resize() {
        assert_eq!(visible_chapters(12, 4, None, Some(7)), 5..9);
        assert_eq!(visible_chapters(12, 4, Some(10), None), 8..12);
        assert_eq!(visible_chapters(2, 6, Some(10), None), 0..2);
        assert_eq!(visible_chapters(0, 1, None, None), 0..0);
    }
}
