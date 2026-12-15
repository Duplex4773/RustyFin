use super::*;
use std::ops::Range;

fn chapter_page(width: f32, count: usize, cursor: usize) -> Range<usize> {
    if count == 0 {
        return 0..0;
    }
    let slots = ((width - 2. * OSD_MARGIN_X) / 156.).floor().clamp(2., 10.) as usize;
    let start = (cursor.min(count - 1) / slots) * slots;
    start..(start + slots).min(count)
}

impl Library {
    pub(super) fn has_chapter_strip(&self, p: &Player) -> bool {
        !p.audio_only
            && p.seekable
            && self
                .playing
                .as_ref()
                .and_then(|item| item.chapters.as_ref())
                .is_some_and(|c| !c.is_empty())
    }

    pub(in crate::ui) fn filmstrip_range(&self, w: &Window) -> Option<Range<usize>> {
        let p = self.player.as_ref()?;
        if !p.panel_open
            || self.controls.menu != PlayerMenu::Chapters
            || self.menu_focus.origin != PlayerMenu::Chapters
            || !self.has_chapter_strip(p)
            || self.controls.mini
            || w.viewport_size().height < px(420.)
            || w.viewport_size().width < px(510.)
        {
            return None;
        }
        let count = self.playing.as_ref()?.chapters.as_ref()?.len();
        Some(chapter_page(
            f32::from(w.viewport_size().width),
            count,
            self.controls.chapter_cursor,
        ))
    }

    fn jump_to_chapter(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .player
            .as_ref()
            .is_some_and(|p| p.panel_open && p.seekable)
            && let Some(chapter) = self
                .playing
                .as_ref()
                .and_then(|p| p.chapters.as_ref())
                .and_then(|c| c.get(i))
        {
            self.seek_to(chapter.start_seconds(), cx);
            self.close_player_menu(w, cx);
        }
    }

    pub(in crate::ui) fn filmstrip_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(range) = self.filmstrip_range(w) else {
            return false;
        };
        let count = self
            .playing
            .as_ref()
            .and_then(|i| i.chapters.as_ref())
            .map_or(0, Vec::len);
        let cursor = self.controls.chapter_cursor.min(count - 1);
        self.controls.chapter_cursor = match key {
            "right" | "down" => (cursor + 1).min(count - 1),
            "left" | "up" => cursor.saturating_sub(1),
            "pagedown" => range.end.min(count - 1),
            "pageup" => range.start.saturating_sub(1),
            "home" => 0,
            "end" => count - 1,
            "enter"
                if self.menu_focus.scope.is_focused(w)
                    || self.menu_focus.current.is_focused(w)
                    || self.focus.is_focused(w) =>
            {
                self.jump_to_chapter(cursor, w, cx);
                return true;
            }
            _ => return false,
        };
        self.menu_focus.entering.set(true);
        cx.notify();
        true
    }

    pub(super) fn chapter_strip(
        &self,
        p: &Player,
        range: Range<usize>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(item) = self.playing.as_ref() else {
            return div();
        };
        let chapters = item.chapters.as_deref().unwrap_or_default();
        let count = chapters.len();
        let Some(last) = count.checked_sub(1) else {
            return div();
        };
        let cursor = self.controls.chapter_cursor.min(last);
        let active =
            rustyfin_core::timeline::chapter_navigation(chapters, p.status.position).current;
        let accent = self.cinema_accent();
        let size = w.viewport_size();
        let card_width = ((f32::from(size.width) - 2. * OSD_MARGIN_X + 10.) / range.len() as f32
            - 10.)
            .min(268.);
        let height = (card_width * 0.57).clamp(72., (f32::from(size.height) * 0.20).min(144.));
        if self.menu_focus.entering.replace(false) {
            self.menu_focus.rows.borrow_mut().clear();
            let weak = cx.weak_entity();
            w.on_next_frame(move |w, cx| {
                let _ = weak.update(cx, |s, cx| {
                    if s.filmstrip_range(w).is_some() {
                        s.menu_focus.current.focus(w, cx);
                        cx.notify();
                    }
                });
            });
        }
        let chapter_name = |i: usize| {
            chapters[i]
                .name
                .as_ref()
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| format!("Chapter {}", i + 1))
        };
        let mut heading = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                label(format!("{} / {}", cursor + 1, count), 13., TEXT)
                    .font(tabular_font())
                    .text_color(accent),
            )
            .child(
                title(chapter_name(cursor), 17.)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            );
        for (show, action, glyph, key) in [
            (range.start > 0, "Previous chapters", PREV, "pageup"),
            (range.end < count, "Next chapters", NEXT, "pagedown"),
        ] {
            if show {
                heading = heading.child(glyph_button(action, glyph).on_click(cx.listener(
                    move |s, _, w, cx| {
                        s.filmstrip_key(key, w, cx);
                    },
                )));
            }
        }
        heading = heading.child(
            glyph_button("Close chapters", "\u{e711}")
                .track_focus(&self.menu_focus.close)
                .on_click(cx.listener(|s, _, w, cx| s.close_player_menu(w, cx))),
        );
        let mut cards = div().flex().gap(px(10.));
        for i in range {
            let at = chapters[i].start_seconds();
            let text = chapter_name(i);
            let current = active == Some(i);
            let selected = i == cursor;
            let art = self
                .artwork
                .get(item.art(ArtKind::Chapter(i)))
                .or_else(|| self.artwork.chapter_tiles.get(i));
            let card = div()
                .id(("filmstrip", i))
                .w(px(card_width))
                .h(px(height))
                .flex_none()
                .relative()
                .flex()
                .flex_col()
                .justify_end()
                .overflow_hidden()
                .cursor_pointer()
                .rounded_lg()
                .border_2()
                .border_color(if selected { accent } else { rgba(0xffffff22) })
                .focusable()
                .tab_stop(true)
                .focus_visible(|d| d.border_color(rgb(FOCUS)))
                .hover(|d| d.border_color(rgb(TEXT)))
                .when(selected, |d| d.track_focus(&self.menu_focus.current))
                .bg(linear_gradient(
                    132.,
                    linear_color_stop(Rgba { a: 0.48, ..accent }, 0.),
                    linear_color_stop(rgb(0x10141b), 0.94),
                ))
                .when_else(
                    art.is_some(),
                    |d| {
                        d.children(art.map(|image| {
                            img(image)
                                .absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .rounded_md()
                        }))
                    },
                    |d| {
                        d.child(
                            title(format!("{:02}", i + 1), 24.)
                                .absolute()
                                .top(px(3.))
                                .right(px(9.))
                                .opacity(0.65),
                        )
                    },
                )
                .child(coat(180., 0, 0x000000f6, 0.05, 1.).rounded_md())
                .child(
                    div()
                        .relative()
                        .px_2()
                        .pb_1()
                        .flex()
                        .flex_col()
                        .child(title(text.clone(), 13.).truncate())
                        .child(label(clock(at), 12., BODY).font(tabular_font())),
                )
                .when(current, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_2()
                            .right_2()
                            .h(px(3.))
                            .rounded_full()
                            .bg(accent),
                    )
                });
            let action = named_button(card, format!("Seek to {} · {text}", clock(at)))
                .on_click(cx.listener(move |s, _, w, cx| s.jump_to_chapter(i, w, cx)));
            cards = cards.child(tip(action, text));
        }
        div()
            .absolute()
            .left(px(OSD_MARGIN_X))
            .right(px(OSD_MARGIN_X))
            .bottom(px(CONTROLS_HEIGHT + 4.))
            .track_focus(&self.menu_focus.scope)
            .flex()
            .flex_col()
            .gap_2()
            .occlude()
            .child(heading)
            .child(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::chapter_page;
    #[test]
    fn cursor_is_visible_across_page_boundaries_and_resize() {
        for w in [510., 920., 1920., 3072.] {
            assert!(chapter_page(w, 0, 0).is_empty());
            for cursor in 0..47 {
                let range = chapter_page(w, 47, cursor);
                assert!(range.contains(&cursor) && range.end <= 47 && range.len() <= 10);
            }
            assert!(chapter_page(w, 3, 34).contains(&2));
        }
    }
}
