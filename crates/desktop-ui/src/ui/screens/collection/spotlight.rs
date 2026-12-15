use super::*;

pub(super) const ROW_HEIGHT: f32 = 111.;

impl CollectionLayout {
    pub(super) fn spotlight(viewport: Size<Pixels>) -> Self {
        let width = (f32::from(viewport.width) - 2. * CONTENT_GUTTER).clamp(1., 2200.);
        let split = width >= 1020. && viewport.height >= px(700.);
        let card_width = if split {
            (width * 0.40).clamp(395., 640.)
        } else {
            width
        };
        Self {
            width,
            hero_height: if split {
                0.
            } else if width < 710. {
                348.
            } else {
                290.
            },
            columns: 1,
            card_width,
            art_height: 0.,
            spotlight: true,
            split,
        }
    }
}

impl Library {
    fn spotlight_row(
        &self,
        item: &Item,
        index: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.state.selection == index;
        let accent = self.collection_accent();
        let id: ElementId = ("spotlight-film", index).into();
        let progress = fraction(item);
        let mut meta = Vec::new();
        if let Some(y) = item.collection_year() {
            meta.push(y.to_string());
        }
        if let Some(t) = item.run_time_ticks.filter(|t| *t > 0) {
            meta.push(duration(t));
        }
        if watched(item) {
            meta.push("Watched".into());
        } else if item.position() > 0 {
            meta.push(resume_at(item));
        }
        let line = meta.join("  ·  ");
        let art_width = (width * 0.29).clamp(110., 154.);
        let still = self.artwork.get(collection_still(item));
        let image = div()
            .relative()
            .flex_none()
            .rounded(px(8.))
            .overflow_hidden()
            .bg(rgb(BG))
            .w(px(art_width))
            .h(px(82.))
            .when(still.is_none(), |d| {
                d.child(self.film_number(index, 24.).rounded(px(8.)))
            })
            .when_some(still, |d, image| {
                d.child(
                    img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(px(8.))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(progress > 0., |d| {
                d.child(
                    progress_track(&[progress], accent)
                        .absolute()
                        .left(px(6.))
                        .right(px(6.))
                        .bottom(px(6.)),
                )
            })
            .children(
                self.downloaded_badge(item)
                    .map(|b| b.absolute().top(px(6.)).right(px(6.))),
            );
        accessibility::keyboard_focus(
            named_button(
                div().id(id.clone()),
                format!("Select {}, {line}", item.name),
            ),
            cx,
        )
        .cursor_pointer()
        .w_full()
        .h(px(ROW_HEIGHT - 8.))
        .rounded(px(12.))
        .flex()
        .gap_3()
        .items_center()
        .px_2()
        .border_1()
        .border_color(if selected { accent } else { rgba(0xffffff16) })
        .bg(if selected {
            Rgba { a: 0.14, ..accent }
        } else {
            rgba(0xffffff09)
        })
        .hover(|d| d.bg(rgba(0xffffff21)))
        .when(!self.can_play_title(item), |d| d.opacity(0.6))
        .child(image)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(title(item.name.clone(), 16.).truncate())
                .child(label(line, 12., BODY).truncate())
                .when_some(self.format_control(item, &id, None, cx), |d, badge| {
                    d.child(div().flex().child(badge))
                }),
        )
        .on_click(cx.listener(move |s, _, w, cx| s.select_film(index, w, cx)))
    }

    pub(super) fn film_spotlight(
        &self,
        item: &Item,
        layout: &CollectionLayout,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let members = self.collection_members();
        let index = self.state.selection.min(members.len() - 1);
        let film = &members[index];
        let visible = self.collection_range(w);
        let nav = NavSize::for_width(w.viewport_size().width).clearance();
        let inset = ((f32::from(w.viewport_size().width) - layout.width) / 2.).max(CONTENT_GUTTER);
        let mut copy = div()
            .relative()
            .flex()
            .flex_col()
            .items_start()
            .gap_3()
            .min_w_0()
            .when(layout.split, |d| d.flex_1().justify_end().pb(px(48.)))
            .when(!layout.split, |d| {
                d.w_full().h(px(layout.hero_height)).justify_center()
            })
            .child(self.eyebrow(format!(
                "{} {} of {}",
                if film.kind == "Movie" && members.iter().all(|i| i.kind == "Movie") {
                    "Film"
                } else {
                    "Title"
                },
                index + 1,
                members.len()
            )))
            .child(accessibility::heading(
                title(film.name.clone(), if layout.split { 39. } else { 29. })
                    .line_clamp(2)
                    .text_ellipsis(),
                film.name.clone().into(),
                2,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(film.collection_year(), |d, y| {
                        d.child(label(y.to_string(), 14., BODY))
                    })
                    .when_some(film.run_time_ticks.filter(|t| *t > 0), |d, t| {
                        d.child(label(duration(t), 14., BODY))
                    })
                    .children(self.format_control(film, &"collection-hero".into(), None, cx)),
            )
            .when_some(film.overview.as_ref(), |d, text| {
                d.child(
                    label(text.clone(), 16., BODY)
                        .line_height(px(23.))
                        .line_clamp(if layout.split { 4 } else { 3 })
                        .text_ellipsis()
                        .max_w(px(640.)),
                )
            })
            .child(self.collection_actions(item, cx));
        let list = div()
            .w_full()
            .child(div().h(px(visible.start as f32 * ROW_HEIGHT)))
            .children(visible.clone().map(|i| {
                div().h(px(ROW_HEIGHT)).child(self.spotlight_row(
                    &members[i],
                    i,
                    layout.card_width,
                    cx,
                ))
            }))
            .child(div().h(px((members.len() - visible.end) as f32 * ROW_HEIGHT)));
        let scroll = div()
            .id("collection-spotlight")
            .track_scroll(&self.state.scroll)
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let heading = div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_none()
            .child(accessibility::heading(
                self.title_logo(item, 260., 58.)
                    .unwrap_or_else(|| title(item.name.clone(), 22.).line_clamp(2).text_ellipsis()),
                item.name.clone().into(),
                1,
            ))
            .child(self.collection_stats());
        let content = if layout.split {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap_5()
                .items_center()
                .child(copy.h_full())
                .child(
                    div()
                        .w(px(layout.card_width))
                        .h_full()
                        .max_h(px(184. + members.len() as f32 * ROW_HEIGHT))
                        .flex_none()
                        .rounded(px(18.))
                        .bg(rgba(0x0b0e15ea))
                        .border_1()
                        .border_color(rgba(0xffffff20))
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(heading)
                        .child(scroll.child(list)),
                )
        } else {
            copy = copy.px_3();
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap_2()
                .child(heading)
                .child(scroll.child(copy).child(list))
        };
        div()
            .relative()
            .size_full()
            .child(self.collection_backdrop(layout, w))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x00000000), 0.30),
                linear_color_stop(rgba(0x030508cc), 1.),
            )))
            .child(
                div()
                    .absolute()
                    .top(px(nav + 8.))
                    .left(px(inset))
                    .right(px(inset))
                    .bottom(px(24.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.collection_toolbar(cx))
                    .child(content),
            )
    }
}
