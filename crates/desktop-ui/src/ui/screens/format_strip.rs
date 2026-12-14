use super::*;
use crate::jellyfin::formats::Formats;

fn tint(value: &str) -> u32 {
    match value {
        "DV" | "Dolby Vision" => 0xdac3ff,
        "HDR10+" => 0xffda90,
        "HDR" | "HDR10" | "HLG" => 0xffba86,
        "SDR" => 0xe2e8ee,
        _ => 0xf7f9fb,
    }
}

pub(super) fn strip(formats: &Formats, compact: bool) -> Option<Div> {
    let labels = if formats.mixed() {
        vec!["Mixed formats"]
    } else {
        formats.labels().collect()
    };
    let mut values = labels.into_iter().peekable();
    values.peek()?;
    let mut bar = div()
        .flex()
        .items_center()
        .flex_none()
        .rounded(px(5.))
        .bg(rgba(0x06090cee))
        .border_1()
        .border_color(rgba(0xffffff24))
        .px(px(1.))
        .py(px(2.));
    for (index, value) in values.enumerate() {
        if index != 0 {
            bar = bar.child(div().w(px(1.)).h(px(9.)).bg(rgba(0xffffff47)));
        }
        bar = bar.child(
            metadata_label(
                value.to_owned(),
                if compact { 10. } else { 11. },
                tint(value),
            )
            .font_weight(if index == 0 {
                FontWeight::BOLD
            } else {
                FontWeight::SEMIBOLD
            })
            .line_height(px(13.))
            .px(px(if compact { 3. } else { 4. })),
        );
    }
    Some(bar)
}

impl Library {
    pub(super) fn card_formats(&self, item: &Item) -> Option<Formats> {
        if !self.prefs.appearance.show_technical_badges {
            return None;
        }
        if matches!(self.state.screen, Screen::Downloads) {
            return self.downloads.saved_formats(item);
        }
        self.formats.for_item(item)
    }

    pub(super) fn card_format_strip(
        &self,
        item: &Item,
        card: &ElementId,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let formats = self.card_formats(item)?;
        let compact = width < 155.;
        let inset = px(CARD_INSET);
        let key = (card.clone(), item.id.clone());
        let open = self.formats.expanded.as_ref() == Some(&key);
        let name = if item.kind == "Episode" {
            self.episode_display_name(item)
        } else {
            item.name.clone()
        };
        let mixed = formats.mixed();
        let summary = if mixed {
            formats
                .details()
                .map(|(field, value)| format!("{field} · {value}"))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            formats.labels().collect::<Vec<_>>().join(" · ")
        };
        let caption = if mixed {
            "Mixed formats"
        } else {
            "Format details"
        };
        let badge = strip(&formats, compact)?
            .when(mixed, |badge| {
                badge.child(icon(if open { "\u{e70e}" } else { "\u{e70d}" }, 9.).mr_1())
            })
            .id("card-formats")
            .absolute()
            .top(inset)
            .left(inset)
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .aria_expanded(open)
            .hover(|d| d.border_color(rgb(META)))
            .focus_visible(|d| {
                d.border_color(rgb(FOCUS))
                    .shadow(vec![illumination(rgb(FOCUS), 1.)])
            });
        let label_text = format!("{caption} for {name}. {summary}");
        let mut button = accessibility::button(badge, label_text, None, false)
            .when(mixed && self.formats.expanded.is_none(), |d| {
                d.tooltip(move |w, cx| Tooltip::new(summary.clone()).build(w, cx))
            });
        if open {
            // Defer the breakdown past the card's rounded image clip and shelf mask.
            let mut detail = glass_panel(div())
                .bg(rgba(0x0c0f15fa))
                .p_3()
                .w(px(if mixed { 310. } else { 230. }))
                .flex()
                .flex_col()
                .gap_1()
                .block_mouse_except_scroll();
            for (field, value) in formats.details() {
                detail = detail.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(label(field, 12., BODY).w(px(77.)).flex_none())
                        .child(title(value, 12.).flex_1().min_w_0()),
                );
            }
            button = button
                .border_color(rgb(FOCUS))
                .child(
                    div().absolute().top(relative(1.)).left_0().child(
                        deferred(anchored().snap_to_window_with_margin(px(8.)).child(
                            reveal_panel(detail, "format-information", point(px(0.), px(-3.)), cx),
                        ))
                        .with_priority(2),
                    ),
                )
                .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                    s.formats.expanded = None;
                    cx.notify();
                }))
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" {
                        s.formats.expanded = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }));
        }
        Some(
            button
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.formats.expanded = if open { None } else { Some(key.clone()) };
                    cx.notify();
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_known_ranges_have_a_tint() {
        use super::tint;
        assert_ne!(tint("DV"), tint("HDR10"));
        assert_ne!(tint("HDR10"), tint("HDR10+"));
        assert_eq!(tint("Unknown"), tint("HEVC"));
        assert_eq!(tint("4K"), tint("AV1"));
    }
}
