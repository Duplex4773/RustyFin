use super::*;
use crate::ui::gamepad::Family;

#[derive(Clone, Copy)]
enum Button {
    Select,
    Back,
    Context,
    PlayerSettings,
    Previous,
    Next,
    Menu,
    Guide,
    Direction,
    Stick,
    RightStick,
}

struct Cap {
    name: &'static str,
    glyph: Option<&'static str>,
    color: u32,
}

impl Button {
    fn cap(self, family: Family) -> Cap {
        use Family::{DualSense, Xbox};
        let (name, glyph, color) = match (self, family) {
            (Self::Select, DualSense) => ("Cross", Some("pad/cross"), 0xaacfff),
            (Self::Back, DualSense) => ("Circle", Some("pad/circle"), 0xffaaaa),
            (Self::Context, DualSense) => ("Square", Some("pad/square"), 0xf6b9e0),
            (Self::PlayerSettings, DualSense) => ("Triangle", Some("pad/triangle"), 0xa8eadc),
            (Self::Select, Xbox) => ("A", None, 0xb7e99c),
            (Self::Back, Xbox) => ("B", None, 0xffa9a2),
            (Self::Context, Xbox) => ("X", None, 0xa0ceff),
            (Self::PlayerSettings, Xbox) => ("Y", None, 0xf5d781),
            (Self::Previous, DualSense) => ("L1", None, BODY),
            (Self::Next, DualSense) => ("R1", None, BODY),
            (Self::Previous, Xbox) => ("LB", None, BODY),
            (Self::Next, Xbox) => ("RB", None, BODY),
            (Self::Menu, DualSense) => ("Options", Some("pad/menu"), BODY),
            (Self::Menu, Xbox) => ("Menu", Some("pad/menu"), BODY),
            (Self::Guide, DualSense) => ("Create", Some("pad/create"), BODY),
            (Self::Guide, Xbox) => ("View", Some("pad/view"), BODY),
            (Self::Direction, _) => ("D-pad", Some("pad/dpad"), BODY),
            (Self::RightStick, _) => ("Right stick", None, BODY),
            (Self::Stick, _) => ("Left stick", None, BODY),
        };
        Cap { name, glyph, color }
    }
}

impl Cap {
    fn render(&self) -> Div {
        let cap = div()
            .flex_none()
            .flex()
            .justify_center()
            .items_center()
            .min_w(px(32.))
            .h(px(32.))
            .px(px(6.))
            .rounded_full()
            .bg(rgb(ACTIVE))
            .border_1()
            .border_color(rgba(GLASS_EDGE));
        match self.glyph {
            Some(glyph) => cap.child(svg_icon(glyph, 20., self.color)),
            None => cap.child(label(self.name, 14., self.color).font_weight(FontWeight::BOLD)),
        }
    }
}

impl Library {
    pub(in crate::ui) fn can_show_controller_notice(&self) -> bool {
        self.server.is_some()
            && self.player.is_none()
            && self.gallery.session.is_none()
            && self.adding_connection.is_none()
            && self.settings_overlay.is_none()
            && self.popup_menu.is_none()
            && !self.downloads.activity_open
            && self.startup_timeout.is_none()
            && self.state.editor.is_none()
            && self.search_keyboard.is_none()
    }

    fn acknowledge_controller(&mut self, family: Family, cx: &mut Context<Self>) {
        if !self
            .prefs
            .dismissed_controller_guides
            .contains(family.name())
        {
            self.update_settings(cx, |p| {
                p.dismissed_controller_guides.insert(family.name().into());
            });
        }
    }

    pub(in crate::ui) fn open_controller_guide(
        &mut self,
        family: Family,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.acknowledge_controller(family, cx);
        self.guide_selection = Some(family);
        self.open_settings(SettingsPage::Shortcuts, w, cx);
    }

    pub(super) fn controller_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let family = self.connected_pad?;
        if !self.can_show_controller_notice()
            || self
                .prefs
                .dismissed_controller_guides
                .contains(family.name())
        {
            return None;
        }
        let title = format!("{} controller connected", family.name());
        let guide = Button::Guide.cap(family);
        Some(
            div()
                .absolute()
                .bottom(px(22.))
                .right(px(22.))
                .occlude()
                .rounded_xl()
                .border_1()
                .border_color(rgba(GLASS_EDGE))
                .bg(rgb(SURFACE))
                .shadow_lg()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .children(accessibility::status(&title))
                .child(label(title, 16., TEXT).font_weight(FontWeight::BOLD))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(guide.render())
                        .child(label(
                            format!("Press {} for the button guide", guide.name),
                            14.,
                            BODY,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            pill("open-controller-guide", "View guide", None, true).on_click(
                                cx.listener(move |s, _, w, cx| {
                                    s.open_controller_guide(family, w, cx)
                                }),
                            ),
                        )
                        .child(
                            named_pill(
                                "dismiss-controller-guide",
                                "Dismiss",
                                None,
                                false,
                                "Dismiss controller guide",
                            )
                            .on_click(
                                cx.listener(move |s, _, _, cx| {
                                    s.acknowledge_controller(family, cx)
                                }),
                            ),
                        ),
                ),
        )
    }

    pub(super) fn controller_guide(&self, cx: &mut Context<Self>) -> Div {
        use Button::*;
        let family = self
            .guide_selection
            .or(self.connected_pad)
            .unwrap_or(Family::DualSense);
        let mut switch = div().flex().gap_2();
        for layout in [Family::DualSense, Family::Xbox] {
            let title = if layout == family {
                format!("{}, selected", layout.name())
            } else {
                layout.name().to_owned()
            };
            let button = named_pill(layout.name(), layout.name(), None, family == layout, title)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.guide_selection = Some(layout);
                    cx.notify();
                }));
            switch = switch.child(self.settings_button(button, cx));
        }
        let mut card = settings::group().p_4().gap_2().child(switch);
        for (buttons, action) in [
            (&[Direction, Stick][..], "Move focus"),
            (
                &[RightStick],
                "Scroll up or down. Tilt farther to scroll faster.",
            ),
            (&[Select], "Select the focused item"),
            (&[Back], "Go back or close a panel"),
            (&[Previous, Next], "Focus the previous or next control"),
            (
                &[Context],
                "Open title actions, preview a seek, or delete a search character",
            ),
            (&[PlayerSettings], "Open settings during playback"),
            (&[Menu], "Play or pause during playback, or submit a search"),
            (&[Guide], "Open this guide while browsing"),
        ] {
            let mut icons = div().flex_none().flex().items_center().gap_1().w(px(120.));
            let names = buttons
                .iter()
                .map(|b| b.cap(family).name)
                .collect::<Vec<_>>()
                .join(" / ");
            for b in buttons {
                icons = icons.child(b.cap(family).render());
            }
            let description = format!("{names}. {action}");
            let row = div()
                .flex()
                .items_center()
                .gap_3()
                .py_1()
                .border_t_1()
                .border_color(rgba(REST_EDGE))
                .child(icons)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(label(action, 15., TEXT))
                        .child(label(names, 12., META)),
                );
            card = card.child(accessibility::readable_text(
                row,
                action,
                &description,
                false,
            ));
        }
        self.settings_section("Controller guide", card, cx)
    }
}
