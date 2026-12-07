use super::{settings::group, *};
use crate::hardware_codecs::{self, Adapter, Codec, Scan};

impl Library {
    pub(super) fn scan_hardware_codecs(&mut self, window: &Window, cx: &mut Context<Self>) {
        if matches!(self.hardware_codec_scan, Scan::Running) {
            return;
        }
        self.hardware_codec_scan = Scan::Running;
        let scan = cx
            .background_executor()
            .spawn(async { hardware_codecs::scan() });
        cx.spawn_in(window, async move |view, cx| {
            let adapters = scan.await;
            let _ = view.update_in(cx, |this, _, cx| {
                this.hardware_codec_scan = Scan::Complete(adapters);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn hardware_codec_settings(&self, cx: &mut Context<Self>) -> Div {
        const SUMMARY: &str = "Profiles reported by your video drivers. Playback also depends on the file’s resolution, bit depth and chroma format.";
        let running = matches!(self.hardware_codec_scan, Scan::Running);
        super::settings::section_stack()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(accessibility::readable_text(
                        label(SUMMARY, 14., META).flex_1().min_w_0(),
                        "codec-support-summary",
                        SUMMARY,
                        false,
                    ))
                    .when(!running, |bar| {
                        bar.child(
                            self.settings_button(
                                glyph_button("Refresh codec support", REFRESH),
                                cx,
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.scan_hardware_codecs(w, cx))),
                        )
                    }),
            )
            .map(|body| match &self.hardware_codec_scan {
                Scan::Pending | Scan::Running => {
                    body.child(scan_status("Checking hardware decoding…"))
                }
                Scan::Complete(adapters) if adapters.is_empty() => {
                    body.child(scan_status("No hardware video driver could be queried."))
                }
                Scan::Complete(adapters) => {
                    let first_table = adapters.iter().position(|a| a.profiles.is_some());
                    body.children(adapters.iter().enumerate().map(|(index, adapter)| {
                        let toggle =
                            (Some(index) == first_table).then(|| self.profile_checkbox(cx));
                        div().id(("codec-adapter", index)).child(adapter_card(
                            adapter,
                            self.show_decode_profiles,
                            toggle,
                        ))
                    }))
                }
            })
    }
    fn profile_checkbox(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        const NAME: &str = "Decode profiles";
        let on = self.show_decode_profiles;
        let control = div()
            .id("show-decode-profiles")
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(28.))
            .rounded(px(5.))
            .border_1()
            .border_color(transparent_black())
            .hover(|d| d.bg(rgba(HOVER_FILL)))
            .focus_visible(|d| d.border_color(rgb(FOCUS)))
            .child(
                div()
                    .flex_none()
                    .size(px(16.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(if on { BODY } else { META }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(on, |d| {
                        d.bg(rgb(BODY))
                            .child(icon("\u{e73e}", 12.).text_color(rgb(BG)))
                    }),
            )
            .child(label(NAME, 13., BODY).font_weight(FontWeight::SEMIBOLD));
        self.settings_button(accessibility::checkbox(control, NAME, on), cx)
            .on_click(cx.listener(|s, _, _, cx| {
                s.show_decode_profiles = !s.show_decode_profiles;
                cx.notify();
            }))
    }
}

fn scan_status(message: &'static str) -> Div {
    group()
        .child(label(message, 14., META).px(px(12.)).py(px(10.)))
        .children(accessibility::status(message))
}

fn table_row() -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .border_t_1()
        .border_color(rgba(MICRO_FILL))
        .px(px(13.))
        .py(px(9.))
}

fn adapter_card(adapter: &Adapter, show_profiles: bool, toggle: Option<Stateful<Div>>) -> Div {
    let mut card = group().child(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px(px(13.))
            .py(px(11.))
            .child(section_heading(adapter.name.clone(), 17.))
            .child(accessibility::readable_text(
                label(adapter.api, 13., META),
                "codec-driver-api",
                adapter.api,
                false,
            )),
    );
    let Some(profiles) = &adapter.profiles else {
        const UNAVAILABLE: &str = "Hardware decoding information is unavailable for this driver.";
        return card.child(accessibility::readable_text(
            label(UNAVAILABLE, 14., META).px(px(13.)).py(px(10.)),
            "codec-driver-unavailable",
            UNAVAILABLE,
            false,
        ));
    };
    const CODEC_WIDTH: f32 = 112.;
    const SUPPORT_WIDTH: f32 = 91.;
    let mut header = table_row()
        .child(
            metadata_label("Codec", 13., BODY)
                .w(px(CODEC_WIDTH))
                .flex_none(),
        )
        .child(
            metadata_label("Support", 13., BODY)
                .w(px(SUPPORT_WIDTH))
                .flex_none(),
        );
    if let Some(toggle) = toggle {
        header = header.child(toggle);
    } else if show_profiles {
        header = header.child(metadata_label("Decode profiles", 13., BODY));
    }
    card = card.child(header);
    for codec in Codec::ALL {
        let details = profiles
            .iter()
            .filter(|(family, _)| *family == codec)
            .map(|(_, profile)| *profile)
            .collect::<Vec<_>>()
            .join(", ");
        let supported = !details.is_empty();
        let status = if supported {
            "Supported"
        } else {
            "Not reported"
        };
        let readout = if show_profiles && supported {
            format!("{}. {status}. {details}", codec.label())
        } else {
            format!("{}. {status}", codec.label())
        };
        let status_cell = div().w(px(SUPPORT_WIDTH)).flex_none();
        let row = table_row()
            .child(
                label(codec.label(), 14., TEXT)
                    .w(px(CODEC_WIDTH))
                    .flex_none(),
            )
            .child(if supported {
                status_cell.child(icon("\u{e73e}", 16.).text_color(rgb(0xa7d5c7)))
            } else {
                status_cell.child(label(status, 13., META))
            })
            .when(show_profiles, |row| {
                row.child(
                    label(if supported { details } else { "—".into() }, 13., META)
                        .flex_1()
                        .min_w_0(),
                )
            });
        card = card.child(accessibility::readable_text(
            row,
            codec.label(),
            &readout,
            false,
        ));
    }
    card
}
