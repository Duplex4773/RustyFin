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
    format_bar(labels, compact)
}

fn format_bar(labels: Vec<&str>, compact: bool) -> Option<Div> {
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

fn episode_numbers(numbers: &std::collections::BTreeSet<(u32, u32)>) -> String {
    let mut ranges = Vec::new();
    let mut remaining = numbers.iter().copied().peekable();
    while let Some((season, first)) = remaining.next() {
        let mut last = first;
        while remaining
            .next_if(|&(s, e)| s == season && last.checked_add(1) == Some(e))
            .is_some()
        {
            last += 1;
        }
        let mut text = format!("S{season} E{first}");
        if first != last {
            text.push_str(&format!("–E{last}"));
        }
        ranges.push(text);
    }
    ranges.join(", ")
}

fn episode_rows(formats: &Formats) -> (impl IntoElement, String) {
    let mut description = Vec::new();
    let mut rows = div()
        .id("format-episodes")
        .max_h(px(242.))
        .overflow_y_scroll();
    let mut groups: Vec<_> = formats.episode_formats().collect();
    groups.sort_by_key(|(_, numbers)| numbers.first().copied());
    for (group, numbers) in groups {
        let fields = [
            group.resolution.as_deref(),
            group.range.as_deref(),
            group.codec.as_deref(),
        ];
        let values = if fields.iter().all(Option::is_none) {
            vec!["Not reported"]
        } else {
            fields.map(|value| value.unwrap_or("Unknown")).to_vec()
        };
        let episodes = episode_numbers(numbers);
        description.push(format!("{episodes} · {}", values.join(" · ")));
        rows = rows.child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap_2()
                .py_2()
                .border_t_1()
                .border_color(rgba(REST_EDGE))
                .children(format_bar(values, true))
                .child(label(episodes, 12., BODY).min_w_0().flex_1().text_right()),
        );
    }
    (rows, description.join("\n"))
}

impl Library {
    pub(super) fn card_formats(&self, item: &Item) -> Option<Formats> {
        if !self.prefs.appearance.show_technical_badges {
            return None;
        }
        if matches!(self.state.screen, Screen::Downloads) {
            return self.downloads.saved_formats(item);
        }
        if self.state.screen.collection_gallery() {
            return self.state.wall.sets.formats(item);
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
        self.format_control(item, card, Some(width), cx)
    }

    pub(super) fn format_control(
        &self,
        item: &Item,
        card: &ElementId,
        overlay_width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let formats = self.card_formats(item)?;
        let compact = overlay_width.is_some_and(|w| w < 155.);
        let inset = px(CARD_INSET);
        let key = (card.clone(), item.id.clone());
        let open = self.formats.expanded.as_ref() == Some(&key);
        let name = if item.kind == "Episode" {
            self.episode_display_name(item)
        } else {
            item.name.clone()
        };
        let mixed = formats.mixed();
        let grouped = (open && mixed && formats.episode_formats().next().is_some())
            .then(|| episode_rows(&formats));
        let summary = if let Some((_, description)) = &grouped {
            description.clone()
        } else if mixed {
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
            .when(overlay_width.is_some(), |d| {
                d.absolute().top(inset).left(inset)
            })
            .when(overlay_width.is_none(), |d| d.relative())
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
                .w(px(if grouped.is_some() {
                    342.
                } else if mixed {
                    310.
                } else {
                    230.
                }))
                .flex()
                .flex_col()
                .gap_1()
                .block_mouse_except_scroll();
            if let Some((rows, _)) = grouped {
                detail = detail
                    .child(title(item.name.clone(), 15.).line_clamp(2).text_ellipsis())
                    .child(label("Episode file formats", 12., BODY))
                    .child(rows)
                    .when(formats.has_unnumbered_episodes(), |d| {
                        d.child(label("Some files have no episode number.", 12., META))
                    });
            } else {
                for (field, value) in formats.details() {
                    detail = detail.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(label(field, 12., BODY).w(px(77.)).flex_none())
                            .child(title(value, 12.).flex_1().min_w_0()),
                    );
                }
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
    fn episode_ranges_keep_gaps_and_seasons_separate() {
        let episodes = [(2, 1), (1, 1), (1, 2), (1, 4), (1, 5), (1, 6), (0, 3)]
            .into_iter()
            .collect();
        assert_eq!(
            super::episode_numbers(&episodes),
            "S0 E3, S1 E1–E2, S1 E4–E6, S2 E1"
        );
    }

    #[test]
    fn only_known_ranges_have_a_tint() {
        use super::tint;
        assert_ne!(tint("DV"), tint("HDR10"));
        assert_ne!(tint("HDR10"), tint("HDR10+"));
        assert_eq!(tint("Unknown"), tint("HEVC"));
        assert_eq!(tint("4K"), tint("AV1"));
    }
}
