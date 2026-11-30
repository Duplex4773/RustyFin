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
                Scan::Complete(adapters) => body.children(adapters.iter().map(adapter_card)),
            })
    }
}

fn scan_status(message: &'static str) -> Div {
    group()
        .child(label(message, 14., META).px(px(12.)).py(px(10.)))
        .children(accessibility::status(message))
}

fn adapter_card(adapter: &Adapter) -> Div {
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
        let readout = if supported {
            format!("{}. {status}. {details}", codec.label())
        } else {
            format!("{}. {status}", codec.label())
        };
        let row = div()
            .w_full()
            .flex()
            .items_start()
            .gap_3()
            .border_t_1()
            .border_color(rgba(MICRO_FILL))
            .px(px(13.))
            .py(px(9.))
            .child(label(codec.label(), 14., TEXT).w(px(112.)).flex_none())
            .child(
                label(status, 13., if supported { TEXT } else { META })
                    .w(px(91.))
                    .flex_none(),
            )
            .when(supported, |row| {
                row.child(label(details, 13., META).flex_1().min_w_0())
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
