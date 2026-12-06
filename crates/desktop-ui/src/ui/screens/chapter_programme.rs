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
                d.child(label(format!("{} of {}", i + 1, chapters.len()), 13., BODY))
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
        let cards = div().flex().gap(px(12.)).children(range.map(|i| {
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
            let still = div()
                .relative()
                .w_full()
                .h(px(width * 9. / 16.))
                .rounded_md()
                .overflow_hidden()
                .bg(rgb(SURFACE))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(VIDEO, 20.).text_color(rgb(MUTED)))
                .when_some(self.artwork.get(item.art(ArtKind::Chapter(i))), |d, art| {
                    d.child(
                        img(art)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .child(
                    label(stamp.clone(), 12., TEXT)
                        .absolute()
                        .bottom_1()
                        .right_1()
                        .px_2()
                        .rounded_md()
                        .bg(rgba(INK_BACKING)),
                );
            let content = div()
                .w(px(width))
                .min_w_0()
                .child(still)
                .child(title(name.clone(), 15.).mt_1().truncate())
                .when(active, |d| {
                    d.child(
                        label(
                            format!("Resume at {}", clock(seconds_from_ticks(item.position()))),
                            12.,
                            TEXT,
                        )
                        .text_color(accent),
                    )
                });
            if !can_play {
                return content.opacity(0.65).into_any_element();
            }
            let control = div()
                .id(("movie-chapter", i))
                .focusable()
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
                .child(content);
            let target = item.clone();
            accessibility::keyboard_focus(
                accessibility::button(
                    control,
                    format!("Play chapter {}, {name}, {stamp}", i + 1),
                    None,
                    false,
                ),
                cx,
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
    use super::visible_chapters;
    #[test]
    fn chapter_pages_follow_resume_and_clamp_after_resize() {
        assert_eq!(visible_chapters(12, 4, None, Some(7)), 5..9);
        assert_eq!(visible_chapters(12, 4, Some(10), None), 8..12);
        assert_eq!(visible_chapters(2, 6, Some(10), None), 0..2);
        assert_eq!(visible_chapters(0, 1, None, None), 0..0);
    }
}
