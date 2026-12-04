use super::*;
use gpui_component::Sizable;
use std::sync::{Arc, OnceLock};

const MINT: u32 = 0xafd7d0;
const PANEL: u32 = 0x0d1115;
const PANEL_EDGE: u32 = 0x2e3b40;
const FIELD: u32 = 0x090d14;
const CONTROL: u32 = 0x202635;
const CONNECTION_TEXT: u32 = 0xbec7d3;

pub(super) fn backdrop() -> Div {
    // The sign-in backdrop is local and static. Build the texture once, including the soft light.
    static IMAGE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    let image = IMAGE.get_or_init(|| {
        const WIDTH: u32 = 960;
        const HEIGHT: u32 = 560;
        let (copper_sin, copper_cos) = 0.26_f32.sin_cos();
        let (teal_sin, teal_cos) = (-0.31_f32).sin_cos();
        let pixels = image::RgbaImage::from_fn(WIDTH, HEIGHT, |ix, iy| {
            let x = (ix as f32 / (WIDTH - 1) as f32 - 0.5) * 1.7;
            let y = iy as f32 / (HEIGHT - 1) as f32;
            let pool = |x: f32, y: f32| (-3.0 * (x * x + y * y)).exp();
            let copper = 0.19 * pool((x + 0.31) / 0.86, (y - 0.43) / 0.52)
                + orbit(x, y - 0.57, copper_sin, copper_cos, 1.04, 0.34);
            let teal = 0.16 * pool((x - 0.40) / 0.83, (y - 0.62) / 0.55)
                + orbit(x, y - 0.62, teal_sin, teal_cos, 1.24, 0.30);
            // GPUI's colour atlas stores channels in BGRA order.
            let channel = |warm: f32, cool: f32| (warm * copper + cool * teal).round() as u8;
            image::Rgba([
                channel(71., 180.),
                channel(136., 199.),
                channel(231., 104.),
                255,
            ])
        });
        Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
    });
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(rgb(0))
        .child(img(image.clone()).size_full().object_fit(ObjectFit::Fill))
}

fn orbit(x: f32, y: f32, sin: f32, cos: f32, major: f32, minor: f32) -> f32 {
    let u = (x * cos + y * sin) / major;
    let v = (y * cos - x * sin) / minor;
    let distance = ((u * u + v * v).sqrt() - 1.).abs();
    let edge = 0.28 * (1. - distance / 0.004).max(0.);
    let glow = 0.035 * (-(distance / 0.085).powi(2)).exp();
    edge + glow
}

fn connection_control(id: &'static str, size: NavSize) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .flex_none()
        .min_w_0()
        .h(px(size.scale(38.)))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(size.scale(6.)))
        .px(px(size.scale(10.)))
        .rounded(px(size.scale(8.)))
        .border_1()
        .border_color(rgba(0))
        .text_size(px(size.scale(13.)))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .focus(|d| d.border_color(rgb(MINT)))
}

fn sign_in_method(
    id: &'static str,
    name: &'static str,
    glyph: &'static str,
    selected: bool,
    size: NavSize,
    cx: &App,
) -> Stateful<Div> {
    let tab = connection_control(id, size)
        .flex_1()
        .text_color(rgb(CONNECTION_TEXT))
        .when(selected, |d| {
            d.bg(rgb(CONTROL))
                .border_color(rgb(0x374051))
                .text_color(rgb(TEXT))
        })
        .hover(|d| d.border_color(rgb(MINT)))
        .child(svg_icon(
            glyph,
            size.scale(14.),
            if selected { TEXT } else { CONNECTION_TEXT },
        ))
        .child(name);
    accessibility::keyboard_focus(accessibility::switch(tab, name.into(), selected, None), cx)
}

fn connection_action(
    id: &'static str,
    name: &'static str,
    size: NavSize,
    busy: bool,
    cx: &App,
) -> Stateful<Div> {
    let button = connection_control(id, size)
        .w_full()
        .h(px(size.scale(43.)))
        .justify_between()
        .px(px(size.scale(13.)))
        .bg(rgb(MINT))
        .text_color(rgb(0x0c1618))
        .font_weight(FontWeight::BOLD)
        .focus(|d| d.border_color(rgb(TEXT)))
        .when(busy, |d| d.opacity(0.64).tab_stop(false).cursor_default())
        .when(!busy, |d| d.hover(|d| d.bg(rgb(0xc8e7e2))))
        .child(name)
        .child(svg_icon("connection/arrow-right", size.scale(15.), 0x0c1618));
    accessibility::keyboard_focus(accessibility::button(button, name, None, false), cx)
}

fn connection_link(
    id: &'static str,
    name: &'static str,
    glyph: Option<&'static str>,
    size: NavSize,
    cx: &App,
) -> Stateful<Div> {
    let button = connection_control(id, size)
        .h(px(size.scale(32.)))
        .justify_start()
        .px_2()
        .text_color(rgb(CONNECTION_TEXT))
        .hover(|d| d.bg(rgba(HOVER_FILL)).text_color(rgb(MINT)))
        .when_some(glyph, |d, glyph| d.child(icon(glyph, size.scale(13.))))
        .child(name);
    accessibility::keyboard_focus(accessibility::button(button, name, None, false), cx)
}

fn connection_field(
    name: &'static str,
    value: &Entity<InputState>,
    masked: bool,
    busy: bool,
    size: NavSize,
    cx: &App,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .child(label(name, size.scale(13.), TEXT).font_weight(FontWeight::SEMIBOLD))
        .child(accessibility::field(
            Input::new(value)
                .large()
                .disabled(busy)
                .bg(rgb(FIELD))
                .border_color(rgb(0x353d4a))
                .rounded(px(8.)),
            value,
            name,
            masked,
            cx,
        ))
}

impl Library {
    pub(super) fn connection(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let size = NavSize::for_width(w.viewport_size().width);
        let adding = self.adding_connection.as_ref();
        let saving = adding.is_some_and(|flow| flow.saving);
        let mut panel = div()
            .w(px(size.scale(394.)))
            .max_w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(size.scale(14.)))
            .p(px(size.scale(30.)))
            .rounded(px(size.scale(18.)))
            .border_1()
            .border_color(rgb(PANEL_EDGE))
            .bg(rgb(PANEL))
            .shadow(vec![panel_shadow()])
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .pb(px(size.scale(4.)))
                    .child(crate::navigation_icons::waterline(
                        size.scale(158.),
                        size.scale(39.),
                    )),
            );
        if let Some(code) = &self.code {
            panel = panel.child(self.connection_pairing(code, size, cx));
        } else {
            panel = panel.child(self.connection_form(adding.is_some(), saving, size, cx));
        }
        if !self.message.is_empty() {
            panel = panel.child(
                div()
                    .w_full()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(CONTROL))
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        label(self.message.clone(), size.scale(13.), TEXT)
                            .flex_1()
                            .min_w_0(),
                    )
                    .children(accessibility::status(&self.message))
                    .child(
                        glyph_button("Dismiss sign-in message", "\u{e711}")
                            .size(px(24.))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.message.clear();
                                s.failed_action = None;
                                cx.notify();
                            })),
                    ),
            );
        }
        if adding.is_some() && !saving {
            panel = panel.child(
                div().w_full().flex().justify_center().child(
                    connection_link("cancel-add-connection", "Cancel", None, size, cx)
                        .on_click(cx.listener(|s, _, w, cx| s.end_add_connection(w, cx))),
                ),
            );
        }
        div().size_full().child(
            div()
                .id("pair-scroll")
                .track_scroll(adding.map_or(&self.state.scroll, |flow| &flow.scroll))
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .min_h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_5()
                        .child(panel),
                ),
        )
    }

    fn connection_form(
        &self,
        adding: bool,
        saving: bool,
        size: NavSize,
        cx: &mut Context<Self>,
    ) -> Div {
        let password = self.password_sign_in.as_ref();
        let quick = password.is_none();
        let methods = div()
            .w_full()
            .flex()
            .gap_1()
            .p_1()
            .rounded(px(11.))
            .border_1()
            .border_color(rgb(0x282e3a))
            .bg(rgb(FIELD))
            .child(
                sign_in_method(
                    "connection-quick",
                    "Quick Connect",
                    "connection/link",
                    quick,
                    size,
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    if !s.busy && s.password_sign_in.is_some() {
                        s.message.clear();
                        s.cancel_pairing(w, cx);
                    }
                })),
            )
            .child(
                sign_in_method(
                    "connection-password",
                    "Password",
                    "connection/key",
                    !quick,
                    size,
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    if !s.busy && s.password_sign_in.is_none() {
                        s.show_password_sign_in(w, cx);
                    }
                })),
            );
        let heading = if adding {
            "Add connection"
        } else {
            "Connect to Jellyfin"
        };
        let mut form = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(size.scale(13.)))
            .child(page_heading(heading, size.scale(32.)).text_center())
            .when(adding, |d| {
                d.child(
                    label(
                        "Your current account stays signed in.",
                        size.scale(13.),
                        CONNECTION_TEXT,
                    )
                    .text_center(),
                )
            })
            .child(methods)
            .child(connection_field(
                "Server address",
                &self.address,
                false,
                self.busy,
                size,
                cx,
            ));
        if let Some(password) = password {
            form = form
                .child(connection_field(
                    "Username",
                    &password.username,
                    false,
                    self.busy,
                    size,
                    cx,
                ))
                .child(connection_field(
                    "Password",
                    &password.password,
                    true,
                    self.busy,
                    size,
                    cx,
                ))
                .child(
                    connection_action(
                        "password-submit",
                        if saving {
                            "Saving connection…"
                        } else if self.busy {
                            "Signing in…"
                        } else {
                            "Sign in"
                        },
                        size,
                        self.busy,
                        cx,
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.sign_in_with_password(w, cx))),
                );
        } else {
            form = form.child(
                connection_action(
                    "connect",
                    if saving {
                        "Saving connection…"
                    } else if self.busy {
                        "Connecting…"
                    } else {
                        "Get pairing code"
                    },
                    size,
                    self.busy,
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| s.connect(w, cx))),
            );
            if !saving {
                form = form.child(self.connection_servers(adding, size, cx));
            }
        }
        form
    }

    fn connection_pairing(&self, code: &str, size: NavSize, cx: &mut Context<Self>) -> Div {
        let instructions = "Open Quick Connect in a signed-in Jellyfin client and enter this code.";
        let digits = code.chars().map(|c| c.to_string()).collect::<Vec<_>>();
        let readout = div()
            .w_full()
            .flex()
            .gap_1()
            .children(digits.iter().map(|digit| {
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(size.scale(47.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(0x344752))
                    .bg(rgb(0x141d24))
                    .text_color(rgb(MINT))
                    .font(tabular_font())
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(size.scale(24.)))
                    .child(digit.clone())
            }));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(size.scale(12.)))
            .child(page_heading("Pair this device", size.scale(30.)).text_center())
            .child(accessibility::readable_text(
                label(instructions, size.scale(14.), CONNECTION_TEXT),
                "pair-instructions",
                instructions,
                false,
            ))
            .child(accessibility::readable_text(
                readout,
                "pair-code",
                &format!("Pairing code {}", digits.join(" ")),
                true,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(
                        connection_link("pair-back", "Back", Some(BACK), size, cx)
                            .on_click(cx.listener(|s, _, w, cx| s.cancel_pairing(w, cx))),
                    )
                    .child(
                        connection_link("pair-password", "Use password", None, size, cx)
                            .on_click(cx.listener(|s, _, w, cx| s.show_password_sign_in(w, cx))),
                    ),
            )
    }

    fn connection_servers(&self, adding: bool, size: NavSize, cx: &mut Context<Self>) -> Div {
        let mut servers = div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(connection_link("detect", "Find local servers", Some(SEARCH), size, cx)
                .on_click(cx.listener(|s, _, w, cx| {
                    if !s.busy {
                        s.work(w, cx, crate::jellyfin::discovery::nearby, |s, devices, _, _| {
                            s.nearby = devices;
                            if s.nearby.is_empty() {
                                s.message = "No servers replied on this network. Enter the server address to connect.".into();
                            }
                            Ok(())
                        });
                    }
                })));
        for (i, device) in self.nearby.iter().enumerate() {
            let address = device.address.clone();
            servers = servers.child(
                pill(
                    ("local-server", i),
                    format!("{} · {}", device.name, address),
                    None,
                    false,
                )
                .w_full()
                .truncate()
                .on_click(cx.listener(move |s, _, w, cx| {
                    if !s.busy {
                        s.address
                            .update(cx, |input, cx| input.set_value(address.clone(), w, cx));
                        s.address.read(cx).focus_handle(cx).focus(w, cx);
                        cx.notify();
                    }
                })),
            );
        }
        if !adding {
            for (i, account) in self.accounts.iter().enumerate() {
                let account = account.profile();
                let key = account.key();
                servers = servers.child(
                    pill(
                        ("saved-profile", i),
                        format!(
                            "{} · {}",
                            account.username.as_deref().unwrap_or("Jellyfin"),
                            account.server
                        ),
                        None,
                        false,
                    )
                    .w_full()
                    .truncate()
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_account(&key, w, cx))),
                );
            }
        }
        servers
    }
}
