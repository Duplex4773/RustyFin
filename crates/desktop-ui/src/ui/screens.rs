mod anime;
mod browse;
mod organize;
pub(in crate::ui) use organize::Organizer;
mod catalog;
mod catalog_preview;
mod versions;
mod visual_preview;
use catalog_preview::CoverOrigin;
pub(super) use catalog_preview::{CatalogCover, CoverAnchors, CoverReturn, preview_art};
pub(super) use versions::Versions;
mod box_sets;
mod catalog_poster;
mod collection;
pub(super) use box_sets::BoxSets;
mod connection;
mod credits;
pub(super) use credits::credit_ranges;
mod chapter_programme;
mod detail;
use detail::detail_tool;
mod discover;
mod download_activity;
mod gallery;
mod home_settings;
pub(super) use discover::{illustrated_pager, marquee_art};
#[cfg(any(windows, target_os = "linux"))]
mod controller_guide;
mod controller_search;
mod editor;
mod explore;
mod format_strip;
mod hardware_codecs;
mod library_media;
mod live;
mod music;
mod navigation;
mod options;
mod playback_settings;
mod search;
pub(super) use controller_search::SearchKeyboard;
mod series;

mod settings;
mod settings_navigation;
#[cfg(all(windows, target_arch = "x86_64"))]
mod updates;
pub(super) use search::{SearchState, search_grid, visual_search};
#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) use updates::UpdateState;
mod similar;
pub(super) use settings::SettingsPage;
pub(super) use settings_navigation::{SettingsNavigation, SettingsOverlay};
mod player_chrome;
pub(super) use player_chrome::PREVIEW_WIDTH;
#[cfg(target_os = "linux")]
pub(super) use player_chrome::PollRedraw;
mod player_menu;
use super::artwork::background;
use super::glass::{ArtworkSurface, atmosphere};
use super::theme::*;
use super::*;
use crate::{jellyfin::ArtKind, preferences::PosterSize};
use gpui_component::{WindowExt as _, tooltip::Tooltip};

const NAV_HEIGHT: f32 = 48.;
const NAV_TOP_INSET: f32 = 9.;
const POSTER_HEADROOM: f32 = 3.;

#[derive(Clone, Copy)]
struct NavSize(f32);

impl NavSize {
    fn for_width(width: Pixels) -> Self {
        // Logical width lets OS scaling already in use count towards readability.
        let wide = ((f32::from(width) - 1920.) / (2560. - 1920.)).clamp(0., 1.);
        Self(1. + wide * 0.20)
    }

    fn scale(self, length: f32) -> f32 {
        length * self.0
    }

    fn height(self) -> f32 {
        self.scale(NAV_HEIGHT)
    }

    fn top_inset(self) -> f32 {
        self.scale(NAV_TOP_INSET)
    }

    fn clearance(self) -> f32 {
        self.height() + 2. * self.top_inset()
    }
}

const SEARCH: &str = "\u{e721}";
const PLAY: &str = "\u{e768}";
const PAUSE: &str = "\u{e769}";
const BACK: &str = "\u{e72b}";
const NEXT: &str = "\u{e76c}";
const PREV: &str = "\u{e76b}";
const ACCOUNT: &str = "\u{e77b}";
const REFRESH: &str = "\u{e72c}";
const FILTER: &str = "\u{e71c}";
const SORT: &str = "\u{e8cb}";
const VIDEO: &str = "\u{e714}";
const MORE: &str = "\u{e712}";
const DOWNLOAD_ICON: &str = "nav/downloads";

impl ViewState {
    pub(super) fn reveal_row(&self, index: usize, w: &Window) {
        let nav = NavSize::for_width(w.viewport_size().width);
        if matches!(&self.screen, Screen::Detail(item, _) if item.kind == "Series") {
            // These bounds already include the outer page's scroll offset.
            if let Some(row) = if index == 0 {
                Some(self.season_scroll.bounds())
            } else {
                self.series_rows.bounds_for_item(index)
            } {
                let viewport = self.scroll.bounds();
                let top = viewport.top() + px(nav.clearance());
                let delta = if row.top() < top {
                    top - row.top()
                } else {
                    (viewport.bottom() - row.bottom()).min(px(0.))
                };
                self.scroll
                    .set_offset(self.scroll.offset() + point(px(0.), delta));
            }
            return;
        }
        if matches!(self.screen, Screen::Detail(..) | Screen::Discover)
            && let Some(row) = self.scroll.bounds_for_item(index)
        {
            let top = self.scroll.bounds().top() + px(nav.height());
            let offset = self.scroll.offset();
            if row.top() + offset.y < top {
                self.scroll
                    .set_offset(point(offset.x, (top - row.top()).min(px(0.))));
                return;
            }
        }
        self.scroll.scroll_to_item(index);
    }
}

pub(super) fn icon(code: &'static str, size: f32) -> Div {
    if let Some(outline) = crate::navigation_icons::desktop_icon_outline(code) {
        return div().flex_none().size(px(size)).child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, cx| {
                    let _ = w.paint_svg(
                        bounds,
                        code.into(),
                        Some(outline.as_bytes()),
                        TransformationMatrix::unit(),
                        w.text_style().color,
                        cx,
                    );
                },
            )
            .size_full(),
        );
    }
    div()
        .flex_none()
        .size(px(size))
        .font_family(ICON_FONT)
        .font_weight(FontWeight::NORMAL)
        .not_italic()
        .letter_spacing(0.)
        .text_size(px(size))
        .line_height(px(size))
        .text_center()
        .child(code)
}

fn svg_icon(path: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

fn label(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(rems(size / 16.))
        .text_color(rgb(color))
        .child(text.into())
}
fn metadata_label(text: impl Into<SharedString>, size: f32, color: u32) -> Div {
    label(text, size, color).font_weight(FontWeight::MEDIUM)
}
fn title(text: impl Into<SharedString>, size: f32) -> Div {
    label(text, size, TEXT).font_weight(FontWeight::BOLD)
}
fn empty_scene(heading: &'static str, message: impl Into<SharedString>, actions: Div) -> Div {
    let message = message.into();
    div()
        .relative()
        .w_full()
        .max_w(px(930.))
        .mx_auto()
        .my_3()
        .rounded(px(16.))
        .child(connection::tide(false, 16.))
        .child(coat(90., 0x080d14f2, 0x080d1438, 0.09, 0.95).rounded(px(16.)))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .p_6()
                .child(crate::navigation_icons::wordmark(112., 28.))
                .child(accessibility::heading(
                    title(heading, 23.),
                    heading.into(),
                    2,
                ))
                .child(label(message.clone(), 14., BODY).max_w(px(510.)))
                .children(accessibility::status(&message))
                .child(actions.mt_2().flex().flex_wrap().items_center().gap_2()),
        )
}

fn switch_server_action(cx: &Context<Library>) -> impl IntoElement {
    pill("switch-offline-server", "Switch server", None, false)
        .on_click(cx.listener(|s, _, w, cx| s.open_settings(SettingsPage::Profiles, w, cx)))
}

fn discover_action(cx: &Context<Library>) -> impl IntoElement {
    pill("empty-discover", "Explore Discover", None, true)
        .on_click(cx.listener(|s, _, w, cx| s.navigate(Screen::Discover, w, cx)))
}

fn notice_mark(id: &'static str, glyph: &'static str, tint: Rgba, cx: &App) -> AnyElement {
    let mark = div()
        .flex_none()
        .size(px(27.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(Rgba { a: 0.14, ..tint })
        .text_color(tint)
        .child(icon(glyph, 14.));
    if !scrolling::animations_enabled(cx) {
        return mark.into_any_element();
    }
    mark.with_animation(
        id,
        Animation::new(Duration::from_millis(210)).with_easing(ease_out_quint()),
        |mark, t| {
            mark.opacity(t)
                .layer_translate(point(px(0.), px(4. * (1. - t))))
        },
    )
    .into_any_element()
}

fn page_heading(text: impl Into<SharedString>, size: f32) -> Div {
    let text = text.into();
    accessibility::heading(title(text.clone(), size), text, 1)
}
fn ruled_heading(text: &'static str, size: f32) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(section_heading(text, size))
        .child(div().flex_1().h(px(1.)).bg(rgba(0xffffff27)))
}
fn section_heading(text: impl Into<SharedString>, size: f32) -> Div {
    let text = text.into();
    accessibility::heading(title(text.clone(), size), text, 2)
}

fn reveal_panel(
    view: Div,
    id: impl Into<ElementId>,
    offset: Point<Pixels>,
    cx: &App,
) -> AnyElement {
    if !scrolling::animations_enabled(cx) {
        return view.into_any_element();
    }
    view.relative()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
            move |menu, progress| {
                menu.left(offset.x * (1. - progress))
                    .top(offset.y * (1. - progress))
                    .opacity(progress)
            },
        )
        .into_any_element()
}
fn named_button(button: Stateful<Div>, name: impl Into<SharedString>) -> Stateful<Div> {
    accessibility::button(button, name, None, false)
        .focusable()
        .tab_stop(true)
        .focus_visible(|d| d.border_1().border_color(rgb(0xcdcdcd)))
}

fn tip(button: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    named_button(button, text.clone()).tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
}
fn glyph_button(id: &'static str, code: &'static str) -> Stateful<Div> {
    icon_button(id, icon(code, 17.))
}
fn confirm_destructive(
    title: String,
    detail: String,
    confirm: &'static str,
    window: &mut Window,
    cx: &mut Context<Library>,
    action: impl Fn(&mut Library, &mut Window, &mut Context<Library>) + Clone + 'static,
) {
    let owner = cx.weak_entity();
    // Let an initiating popup dismiss and restore its launcher focus first.
    window.defer(cx, move |window, cx| {
        if window.has_active_dialog(cx) {
            return;
        }
        window.open_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let action = action.clone();
            dialog
                .centered()
                .overlay_closable(false)
                .close_button(false)
                .bg(rgb(SURFACE))
                .title(title.clone())
                .child(label(detail.clone(), 14., BODY))
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            pill("cancel-destructive", "Cancel", None, false)
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        )
                        .child(
                            pill("confirm-destructive", confirm, None, PillStyle::Primary)
                                .on_click(move |_, w, cx| {
                                    w.close_dialog(cx);
                                    let _ = owner.update(cx, |s, cx| action(s, w, cx));
                                }),
                        ),
                )
        });
    });
}

fn artwork_control(button: Stateful<Div>) -> Stateful<Div> {
    button
        .bg(rgba(ART_CONTROL_BG))
        .text_color(rgb(TEXT))
        .border_1()
        .border_color(rgba(HOVER_EDGE))
}

fn icon_button(id: &'static str, glyph: Div) -> Stateful<Div> {
    tip(icon_button_surface(id, glyph), id)
}

fn icon_button_surface(id: impl Into<ElementId>, glyph: Div) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(ACTIVE)))
        .child(glyph)
}
enum PillStyle {
    Neutral,
    Glass,
    Selected,
    ArtworkSelected(Rgba),
    Primary,
}

impl From<bool> for PillStyle {
    fn from(selected: bool) -> Self {
        if selected {
            Self::Selected
        } else {
            Self::Neutral
        }
    }
}

fn pill(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    code: Option<&'static str>,
    style: impl Into<PillStyle>,
) -> Stateful<Div> {
    let text = text.into();
    named_pill(id, text.clone(), code, style, text)
}

fn named_pill(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    code: Option<&'static str>,
    style: impl Into<PillStyle>,
    accessible_name: impl Into<SharedString>,
) -> Stateful<Div> {
    pill_with_icon(
        id,
        text,
        code.map(|code| icon(code, 13.).into_any_element()),
        style,
        accessible_name,
    )
}

fn pill_with_icon(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    leading_icon: Option<AnyElement>,
    style: impl Into<PillStyle>,
    accessible_name: impl Into<SharedString>,
) -> Stateful<Div> {
    let style = style.into();
    let mut control = div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(|d| {
            d.border_2()
                .border_color(rgb(FOCUS))
                .shadow(vec![illumination(rgb(FOCUS), 1.)])
        })
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(34.))
        .px_4()
        .rounded_full()
        .cursor_pointer()
        .border_1()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .relative();
    if matches!(
        style,
        PillStyle::Selected | PillStyle::ArtworkSelected(_) | PillStyle::Neutral
    ) {
        let on = !matches!(style, PillStyle::Neutral);
        let fill = match style {
            PillStyle::ArtworkSelected(accent) => Rgba { a: 0.16, ..accent },
            _ => rgb(SELECTED),
        };
        control = control.child(div().absolute().inset_0().child(MotionFace {
            active: on,
            pointer: false,
            focus: None,
            duration: (0.16, 0.16),
            draw: Box::new(move |t, _| {
                div().size_full().relative().child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(0.12 * (1. - t)))
                        .right_0()
                        .rounded_full()
                        .bg(fill)
                        .opacity(t),
                )
            }),
        }));
    }
    let control = control.children(leading_icon).child(text.into());
    let control = match style {
        PillStyle::Primary => primary_action(control),
        PillStyle::Glass => control
            .bg(rgba(GLASS_FILL))
            .text_color(rgb(TEXT))
            .border_color(rgba(GLASS_EDGE))
            .hover(|s| s.bg(rgba(0xffffff32))),
        PillStyle::Selected => control
            .bg(rgb(SURFACE))
            .text_color(rgb(TEXT))
            .border_color(rgba(HOVER_EDGE))
            .hover(|d| d.border_color(rgb(META))),
        PillStyle::ArtworkSelected(accent) => control
            .bg(rgb(SURFACE))
            .text_color(accent)
            .border_color(Rgba { a: 0.5, ..accent })
            .hover(move |d| d.border_color(accent)),
        PillStyle::Neutral => control
            .bg(rgb(SURFACE))
            .text_color(rgb(BODY))
            .border_color(rgba(REST_EDGE))
            .hover(|d| d.bg(rgba(HOVER_FILL)).border_color(rgba(REST_EDGE))),
    };
    accessibility::button(control, accessible_name, None, false)
}
fn resume_at(item: &Item) -> String {
    format!("Resume at {}", clock(item.position() as f64 / 10_000_000.))
}

fn episode_heading(item: &Item, name: String) -> String {
    match (item.parent_index_number, item.index_number) {
        (Some(s), Some(e)) => format!("S{s} E{e} · {name}"),
        (_, Some(e)) => format!("Episode {e} · {name}"),
        _ => name,
    }
}

fn episode_play_label(item: &Item) -> String {
    let action = if item.position() > 0 {
        "Resume"
    } else if item.user_data.as_ref().and_then(|d| d.played) == Some(true) {
        "Replay"
    } else {
        "Play"
    };
    match (item.parent_index_number, item.index_number) {
        (Some(s), Some(e)) => format!("{action} S{s} E{e}"),
        _ => format!("{action} {}", item.name),
    }
}
fn episode_button_text(item: &Item) -> String {
    if item.parent_index_number.is_some() && item.index_number.is_some() {
        let label = episode_play_label(item);
        if item.position() > 0 {
            return format!("{label} · {}", clock(item.position() as f64 / 10_000_000.));
        }
        label
    } else if item.position() > 0 {
        resume_at(item)
    } else {
        "Play episode".to_owned()
    }
}

fn episode_action(item: &Item) -> String {
    let label = episode_play_label(item);
    if item.position() > 0
        && let Some(duration) = item.run_time_ticks.filter(|t| *t > item.position())
    {
        return format!(
            "{label} · {} min left",
            (duration - item.position()).div_ceil(600_000_000)
        );
    }
    label
}

fn clock(t: f64) -> String {
    let s = t.max(0.) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
fn coat(angle: f32, from: u32, to: u32, start: f32, end: f32) -> Div {
    div().absolute().inset_0().bg(linear_gradient(
        angle,
        linear_color_stop(rgba(from), start),
        linear_color_stop(rgba(to), end),
    ))
}
const CATALOG_GAP: f32 = 13.;

#[derive(Clone, Copy)]
pub(super) struct CatalogGrid {
    pub(super) columns: usize,
    card_width: f32,
    pub(super) poster: ArtKind,
}

impl CatalogGrid {
    fn new(viewport_width: f32, scale: f32) -> Self {
        Self::fit(viewport_width - 2. * CONTENT_GUTTER, scale, 192., 15)
    }

    fn fit(available: f32, scale: f32, target_width: f32, max_columns: usize) -> Self {
        let available = available.max(1.);
        let columns = ((available + CATALOG_GAP) / (target_width + CATALOG_GAP))
            .round()
            .clamp(1., max_columns as f32) as usize;
        let card_width =
            ((available - CATALOG_GAP * (columns - 1) as f32) / columns as f32).floor();
        Self {
            columns,
            card_width,
            poster: if card_width * scale > 320. {
                ArtKind::LargePoster
            } else {
                ArtKind::Poster
            },
        }
    }

    pub(super) fn for_window(w: &Window) -> Self {
        Self::new(w.viewport_size().width.into(), w.scale_factor())
    }
}

#[derive(Clone, Copy)]
enum CardLayout {
    Shelf(ShelfKind),
    Recommendation { poster: ArtKind },
}

fn poster_years(item: &Item) -> String {
    use crate::jellyfin::title_summary::{ReleaseYears, TitleSummary};
    match TitleSummary::from(item).years {
        Some(ReleaseYears::Year(year)) => year.to_string(),
        Some(ReleaseYears::Continuing { start }) => format!("{start} – Present"),
        Some(ReleaseYears::Ended { start, end }) => format!("{start} – {end}"),
        None => String::new(),
    }
}

fn score_badge(name: &'static str) -> Stateful<Div> {
    div()
        .id(name)
        .flex()
        .items_center()
        .flex_none()
        .gap_1()
        .h(px(20.))
        .px(px(5.))
        .rounded(px(4.))
        .bg(rgba(0x080a0de6))
        .font_weight(FontWeight::SEMIBOLD)
        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
}

use crate::jellyfin::title_summary::TitleRatings as PosterRatings;

fn score_badges(ratings: PosterRatings, imdb: Option<f64>) -> impl Iterator<Item = Stateful<Div>> {
    let PosterRatings { critic, community } = ratings;
    let critic = critic.map(|score| {
        score_badge("Critic rating")
            .child(
                svg()
                    .path("icons/tomato.svg")
                    .size(px(12.))
                    .flex_none()
                    .text_color(rgb(0xff6a57)),
            )
            .child(label(format!("{score:.0}%"), 11., TEXT))
    });
    let audience = if let Some(score) = imdb {
        Some(
            score_badge("IMDb rating")
                .child(label("IMDb", 11., 0xffd35a))
                .child(label(format!("{score:.1}"), 11., TEXT)),
        )
    } else {
        community.map(|score| {
            score_badge("Community rating").child(label(format!("★ {score:.1}"), 11., 0xffd35a))
        })
    };
    [critic, audience].into_iter().flatten()
}

fn poster_scores(ratings: PosterRatings, height: Pixels) -> Option<Div> {
    let mut badges = score_badges(ratings, None).peekable();
    badges.peek()?;
    Some(
        div()
            .absolute()
            .top(height + px(CARD_TITLE_LINE + CARD_CAPTION_GAP))
            .right_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .children(badges.map(|badge| badge.px_0().bg(rgba(0)))),
    )
}

mod face_motion;
use face_motion::{MotionFace, art_slot};

fn quick_play_button(
    name: &str,
    resume: bool,
    activate: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let verb = if resume { "Resume" } else { "Play" };
    artwork_control(tip(
        icon_button_surface("poster-quick-play", icon(PLAY, 15.)),
        format!("{verb} {name}"),
    ))
    .size(px(30.))
    .focus(|d| d.border_2().border_color(rgb(FOCUS)))
    .on_click(activate)
}

fn card_frame(face: Div, width: f32, id: ElementId) -> Stateful<Div> {
    div()
        .id(id)
        .group("media-card")
        .w(px(width))
        .min_w_0()
        .flex_none()
        .cursor_pointer()
        .pt(px(POSTER_HEADROOM))
        .child(face)
}

impl Library {
    fn card_availability_badge(&self, item: &Item) -> Option<Div> {
        self.downloaded_badge(item).or_else(|| {
            (!self.can_play_title(item) && (item.playable() || item.kind == "Series")).then(|| {
                label("Unavailable offline", 11., TEXT)
                    .rounded_md()
                    .bg(rgba(0x101319f0))
                    .px_2()
                    .py_1()
                    .truncate()
            })
        })
    }

    pub(super) fn downloaded_badge(&self, item: &Item) -> Option<Div> {
        let count = self.downloads_for(item);
        if count == 0 {
            return None;
        }
        let text = match item.kind.as_str() {
            "Series" | "Season" => format!(
                "{count} episode{} downloaded",
                if count == 1 { "" } else { "s" }
            ),
            "MusicAlbum" => format!(
                "{count} track{} downloaded",
                if count == 1 { "" } else { "s" }
            ),
            _ => "Downloaded".to_owned(),
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .rounded_md()
                .bg(rgba(0x101319e8))
                .px_2()
                .py_1()
                .text_color(rgb(TEXT))
                .child(svg_icon(DOWNLOAD_ICON, 12., TEXT).flex_none())
                .child(label(text, 11., TEXT).min_w_0().truncate()),
        )
    }

    fn imdb_score(&self) -> Option<f64> {
        self.state
            .ratings
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find_map(crate::services::Rating::imdb_score)
    }

    fn card(
        &self,
        item: &Item,
        width: f32,
        layout: CardLayout,
        selected: bool,
        id: ElementId,
        origin: Option<CoverOrigin>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let face = self.shelf_face(item, width, layout, selected, &id, cx);
        let card = card_frame(face, width, id.clone()).when(
            matches!(layout, CardLayout::Shelf(ShelfKind::Continue)),
            |card| {
                let target = item.clone();
                card.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        s.show_popup(id.clone(), discover::continue_menu(target.clone()), w, cx);
                    }),
                )
            },
        );
        let target = item.clone();
        let card = card.when(
            !matches!(
                layout,
                CardLayout::Shelf(ShelfKind::Continue | ShelfKind::LiveNow)
            ),
            |card| {
                let item = target.clone();
                card.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        s.open_organizer(item.clone(), w, cx);
                    }),
                )
            },
        );
        let card = card.when_some(
            item.recommendation_reason
                .as_ref()
                .filter(|_| self.formats.expanded.is_none()),
            |card, reason| {
                let caption = reason.caption();
                card.tooltip(move |w, cx| Tooltip::new(caption.clone()).build(w, cx))
            },
        );
        card.on_click(cx.listener(move |s, _, w, cx| {
            if let Some(CoverOrigin::Discover(row, index)) = origin {
                s.state.shelf = Some(row);
                s.state.selection = index;
            }
            match layout {
                CardLayout::Shelf(kind) => s.activate_home_item(kind, target.clone(), w, cx),
                CardLayout::Recommendation { .. } => s.open_item(target.clone(), w, cx),
            }
        }))
    }

    fn cinema_accent(&self) -> Rgba {
        if self.prefs.appearance.artwork_accent_colours {
            self.artwork
                .glass
                .featured_accent()
                .or_else(|| self.artwork.glass.surface_colours().map(|p| p.accent))
                .unwrap_or_else(|| rgb(0xffac74))
        } else {
            rgb(0xffac74)
        }
    }

    fn eyebrow(&self, text: impl Into<SharedString>) -> Div {
        let accent = self.cinema_accent();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(29.)).h(px(2.)).bg(accent))
            .child(
                label(text, 12., TEXT)
                    .min_w_0()
                    .truncate()
                    .text_color(accent)
                    .font_weight(FontWeight::BOLD),
            )
    }

    fn shelf_face(
        &self,
        item: &Item,
        width: f32,
        layout: CardLayout,
        selected: bool,
        id: &ElementId,
        cx: &mut Context<Self>,
    ) -> Div {
        let continued = matches!(layout, CardLayout::Shelf(ShelfKind::Continue));
        let live = matches!(layout, CardLayout::Shelf(ShelfKind::LiveNow));
        let key = match layout {
            CardLayout::Shelf(kind) => kind.art(item),
            CardLayout::Recommendation { poster } => item.art(poster),
        };
        let wide = continued && width >= home::ShelfLayout::WIDE_CONTINUE;
        let art_width = if continued {
            home::ShelfLayout::continue_art_width(width)
        } else {
            width
        };
        let height = (art_width
            * if continued || live {
                9. / 16.
            } else if matches!(item.kind.as_str(), "MusicAlbum" | "MusicArtist" | "Audio") {
                1.
            } else {
                1.5
            })
        .round();
        let mut picture = div()
            .w_full()
            .h(px(height))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(8.))
            .bg(rgb(SURFACE));
        let preview = self.artwork.preview(key.as_ref());
        let absent = key.as_ref().is_none_or(|k| self.artwork.failed(k));
        let art = self.artwork.get(key);
        let ready = art.is_some();
        if let Some(art) = art {
            picture = picture.child(
                img(art)
                    .rounded(px(8.))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        } else if absent && preview.is_none() {
            picture = picture.child(if item.kind == "Episode" || live {
                icon(VIDEO, 23.).text_color(rgb(MUTED))
            } else {
                catalog_poster::title_cover(item, art_width, height)
            });
        }
        if let Some(preview) = preview {
            picture = picture.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| preview.paint(bounds, ready, w, cx),
                )
                .absolute()
                .inset_0(),
            );
        }
        let progress = item
            .run_time_ticks
            .filter(|ticks| *ticks > 0 && item.position() > 0)
            .map(|ticks| (item.position() as f32 / ticks as f32).clamp(0., 1.));
        let format_width = if continued {
            art_width - 36.
        } else {
            art_width
        };
        picture = picture
            .child(poster_edge(div().absolute().inset_0(), selected, px(8.)))
            .children(self.card_format_strip(item, id, format_width, cx))
            .children(self.card_availability_badge(item).map(|badge| {
                badge
                    .absolute()
                    .left(px(CARD_INSET))
                    .max_w(px(art_width - 2. * CARD_INSET))
                    .bottom(px(CARD_INSET + CARD_PROGRESS_HEIGHT))
            }));
        if continued {
            let button = icon_button_surface("continue-actions", icon(MORE, 16.))
                .size(px(28.))
                .bg(rgba((SURFACE << 8) | 0xed))
                .focusable()
                .tab_stop(true)
                .focus(|d| d.opacity(1.).border_1().border_color(rgb(FOCUS)));
            picture = picture.child(
                self.popup_trigger(
                    id.clone(),
                    accessibility::button(
                        button,
                        format!("More actions for {}", item.name),
                        None,
                        false,
                    ),
                    Some("More actions"),
                    discover::continue_menu(item.clone()),
                    cx,
                )
                .absolute()
                .right(px(CARD_INSET))
                .top(px(CARD_INSET)),
            );
        }
        let primary = if continued {
            item.series_name.as_ref().unwrap_or(&item.name)
        } else if live {
            item.current_program
                .as_ref()
                .map_or(&item.name, |p| &p.name)
        } else {
            &item.name
        };
        let secondary = if continued {
            let mut parts = Vec::new();
            if let (Some(season), Some(episode)) = (item.parent_index_number, item.index_number) {
                parts.push(format!("S{season} E{episode}"));
            } else if let Some(year) = item.production_year {
                parts.push(year.to_string());
            }
            if item.position() > 0 {
                if let Some(total) = item.run_time_ticks.filter(|t| *t > item.position()) {
                    parts.push(format!(
                        "{} min left",
                        (total - item.position()).div_ceil(600_000_000)
                    ));
                } else {
                    parts.push("In progress".into());
                }
            } else if item.kind == "Episode" {
                parts.push("Next episode".into());
            }
            parts.join(" · ")
        } else if live {
            item.live_minutes_left(chrono::Utc::now()).map_or_else(
                || item.name.clone(),
                |m| format!("{} · {m}m left", item.name),
            )
        } else if matches!(layout, CardLayout::Shelf(ShelfKind::ContinueCollection)) {
            item.shelf_context.clone().unwrap_or_default()
        } else if matches!(layout, CardLayout::Shelf(ShelfKind::BecauseYouWatched))
            && item.shelf_context.is_some()
        {
            item.shelf_context
                .as_deref()
                .map(|s| format!("More like {s}"))
                .unwrap_or_default()
        } else if matches!(layout, CardLayout::Shelf(ShelfKind::Under90)) {
            item.caption()
        } else if matches!(layout, CardLayout::Shelf(ShelfKind::HdrShowcase)) {
            "UHD Blu-ray".to_owned()
        } else {
            let years = poster_years(item);
            if matches!(
                layout,
                CardLayout::Recommendation { .. } | CardLayout::Shelf(ShelfKind::TopUnwatched)
            ) && let Some(score) = item
                .community_rating
                .filter(|r| r.is_finite() && (0.0..=10.0).contains(r) && *r > 0.)
            {
                [years, format!("{score:.1} ★")]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                years
            }
        };

        let quick = (item.playable() && !live && self.can_play_title(item)).then(|| {
            let target = item.clone();
            quick_play_button(
                &item.name,
                item.position() > 0,
                cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    s.play_item(target.clone(), w, cx);
                }),
            )
            .into_any_element()
        });
        let art = face_motion::art_card(
            picture,
            art_width,
            height,
            selected,
            quick,
            progress.map(|value| (value, self.cinema_accent())),
            preview.map_or_else(|| self.cinema_accent(), |p| p.tint),
        );
        let card = div()
            .relative()
            .when(!self.can_play_title(item), |d| d.opacity(0.55));
        if wide {
            let episode = item.kind == "Episode" && item.series_name.is_some();
            let action = if item.position() > 0 {
                resume_at(item)
            } else {
                "Play".to_owned()
            };
            return card.flex().items_center().gap_3().child(art).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(title(primary.clone(), 17.).line_clamp(2).text_ellipsis())
                    .when(episode, |d| {
                        d.child(label(self.episode_display_name(item), 14., BODY).truncate())
                    })
                    .when(!secondary.is_empty(), |d| {
                        d.child(metadata_label(secondary, CARD_META_SIZE, META).truncate())
                    })
                    .when(self.can_play_title(item), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_color(self.cinema_accent())
                                .child(icon(PLAY, 12.))
                                .child(
                                    label(action, 13., TEXT)
                                        .text_color(self.cinema_accent())
                                        .font_weight(FontWeight::SEMIBOLD),
                                ),
                        )
                    }),
            );
        }
        card.child(art)
            .child(
                title(primary.clone(), CARD_TITLE_SIZE)
                    .truncate()
                    .line_height(px(CARD_TITLE_LINE))
                    .mt(px(CARD_CAPTION_GAP)),
            )
            .child(
                metadata_label(secondary, CARD_META_SIZE, META)
                    .line_height(px(CARD_META_LINE))
                    .truncate(),
            )
    }

    fn backdrop(&self, item: &Item) -> Div {
        let mut layer = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(rgb(SURFACE));
        if let Some(image) = self.artwork.get(background(item)) {
            layer = layer.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        }
        layer
            .child(coat(90., 0x08090c80, 0x08090c00, 0., 0.9))
            .child(coat(180., BG << 8, (BG << 8) | 255, 0.43, 1.))
    }

    fn title_logo(&self, item: &Item, width: f32, height: f32) -> Option<Div> {
        if !self.prefs.appearance.show_title_logos {
            return None;
        }
        let logo = self.artwork.get(item.art(ArtKind::Logo))?;
        let fitted = ObjectFit::Contain.get_bounds(
            Bounds::new(Point::default(), size(px(width), px(height))),
            logo.size(0),
        );
        Some(
            div().child(
                img(logo)
                    .w(fitted.size.width)
                    .h(fitted.size.height)
                    .object_fit(ObjectFit::Contain),
            ),
        )
    }

    fn wordmark(&self, item: &Item, width: f32, height: f32) -> Div {
        let name = item.series_name.as_ref().unwrap_or(&item.name);
        let wordmark = self.title_logo(item, width, height).unwrap_or_else(|| {
            title(name.clone(), (width / 7.).clamp(30., 48.))
                .line_height(px(49.))
                .line_clamp(2)
                .text_ellipsis()
                .max_w(px(width * 1.65))
        });
        accessibility::heading(wordmark, name.clone().into(), 1)
    }

    fn play_button(&self, item: &Item, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.can_play_title(item) {
            return pill("play-title-offline", "Unavailable offline", None, false)
                .h(px(42.))
                .px_5()
                .opacity(0.60)
                .tab_stop(false);
        }
        let text = if self.busy {
            "Opening…".into()
        } else if item.position() > 0 {
            resume_at(item)
        } else {
            "Play".into()
        };
        let target = item.clone();
        pill("play-title", text, Some(PLAY), PillStyle::Primary)
            .h(px(42.))
            .px_5()
            .on_click(cx.listener(move |s, _, w, cx| s.play_item(target.clone(), w, cx)))
    }

    fn empty(&self, message: &'static str) -> Div {
        label(
            if self.busy {
                "Loading…"
            } else if self.message.is_empty() {
                message
            } else {
                ""
            },
            15.,
            MUTED,
        )
        .py_5()
    }

    fn paging(&self, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().items_center().justify_center().gap_4().py_3();
        if let Some(page) = &self.state.page
            && page.total_record_count > self.state.screen.page_size()
        {
            if self.state.offset > 0 {
                row = row.child(
                    glyph_button("Previous page", PREV)
                        .on_click(cx.listener(|s, _, w, cx| s.turn_page(false, w, cx))),
                );
            }
            row = row.child(label(
                format!(
                    "{}–{} of {}",
                    self.state.offset + 1,
                    self.state.offset + page.items.len(),
                    page.total_record_count
                ),
                13.,
                MUTED,
            ));
            if self.state.offset + page.items.len() < page.total_record_count {
                row = row.child(
                    glyph_button("Next page", NEXT)
                        .on_click(cx.listener(|s, _, w, cx| s.turn_page(true, w, cx))),
                );
            }
        }
        row
    }

    fn change_filter(
        &mut self,
        edit: impl FnOnce(&mut CatalogQuery),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Screen::Library(_, q) = &mut self.state.screen {
            edit(q);
        }
        self.state.selection = 0;
        self.state.wall = Default::default();
        self.state.wheel_motion = None;
        self.state.offset = 0;
        self.state.page = None;
        self.state.scroll = ScrollHandle::new();
        self.load(w, cx);
    }

    fn basic_detail_header(&self, item: &Item, w: &Window, cx: &mut Context<Self>) -> Div {
        let has_cover_only = self.state.catalog_cover.is_some()
            && item.art(ArtKind::Backdrop).is_none()
            && item.kind != "Episode";
        let nav_clearance = NavSize::for_width(w.viewport_size().width).clearance();
        let height = nav_clearance
            + if has_cover_only {
                (f32::from(w.viewport_size().height) * 0.32).clamp(230., 355.)
            } else {
                (f32::from(w.viewport_size().height) * 0.62).clamp(265., 560.)
            };
        let mut details = div()
            .absolute()
            .left(px(20.))
            .right(px(20.))
            .bottom(px(16.))
            .flex()
            .flex_col()
            .items_start()
            .gap_3()
            .child(self.wordmark(item, 360., 94.));
        if item.series_name.is_some() {
            details = details.child(
                title(episode_heading(item, self.episode_display_name(item)), 18.).line_clamp(2),
            );
        }
        let mut tags = div().flex().flex_wrap().items_center().gap_2();
        for value in [
            item.production_year.map(|y| y.to_string()),
            item.official_rating.clone(),
            item.run_time_ticks
                .filter(|t| *t >= 600_000_000)
                .map(|t| format!("{} min", t / 600_000_000)),
        ]
        .into_iter()
        .flatten()
        {
            tags = tags.child(
                label(value, 13., TEXT)
                    .bg(rgba(0x101115ac))
                    .rounded_full()
                    .px_3()
                    .py_1(),
            );
        }
        tags = tags.children(score_badges(item.into(), self.imdb_score()));
        for badge in item.badges() {
            tags = tags.child(label(badge, 13., TEXT).px_2().bg(rgb(SURFACE)).rounded_md());
        }
        details = details.child(tags);
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if item.playable() {
            actions = actions.child(self.play_button(item, cx));
        } else if let Some(episode) = self.state.page.as_ref().and_then(|p| {
            p.items
                .iter()
                .filter(|i| i.playable() && self.can_play_title(i))
                .find(|i| i.user_data.as_ref().and_then(|d| d.played) != Some(true))
                .or_else(|| {
                    p.items
                        .iter()
                        .find(|i| i.playable() && self.can_play_title(i))
                })
        }) {
            let episode = episode.clone();
            let text = episode_action(&episode);
            actions = actions.child(
                pill("play-child", text, Some(PLAY), true)
                    .h(px(40.))
                    .on_click(cx.listener(move |s, _, w, cx| s.play_item(episode.clone(), w, cx))),
            );
        }
        details = details
            .child(actions.children(self.secondary_actions(item, cx)))
            .children(self.downloaded_badge(item));
        let poster = self.detail_catalog_poster(item, (height * 0.29).clamp(80., 160.));
        if let Some(poster) = poster {
            details = div()
                .absolute()
                .left(px(20.))
                .right(px(20.))
                .bottom(px(16.))
                .flex()
                .items_end()
                .gap_4()
                .child(poster)
                .child(details.relative().left_0().right_0().bottom_0().min_w_0());
        }
        let details = self.settle_cover_copy(details, w);
        div().child(
            div()
                .relative()
                .w_full()
                .h(px(height))
                .overflow_hidden()
                .bg(rgb(BG))
                .when(!has_cover_only, |d| {
                    d.child(self.settle_cover_artwork(self.backdrop(item), w))
                })
                .child(details)
                .child(
                    div().absolute().left(px(16.)).top(px(nav_clearance)).child(
                        artwork_control(glyph_button("Back", BACK))
                            .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                    ),
                ),
        )
    }

    fn secondary_actions(&self, item: &Item, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        if self.is_offline(Some(item)) {
            return Vec::new();
        }
        let mut actions = Vec::new();
        if item.playable() || item.kind == "Series" {
            actions.push(self.organize_button(item, cx));
        }
        let resume_item = if item.kind == "Series" {
            self.state.series_target.as_ref()
        } else {
            Some(item)
        };
        let restart = resume_item.filter(|i| i.playable() && i.position() > 0);
        if let Some(target) = restart {
            let target = target.clone();
            actions.push(
                pill("restart-title", "Play from beginning", Some(REFRESH), false).on_click(
                    cx.listener(move |s, _, w, cx| {
                        s.play_item_at(target.clone(), Some(0.), w, cx);
                    }),
                ),
            );
        }
        if item.playable() {
            let watched = item.user_data.as_ref().and_then(|u| u.played) == Some(true);
            actions.push(
                detail_tool(
                    item,
                    if watched {
                        "Mark unwatched"
                    } else {
                        "Mark watched"
                    },
                    "\u{e73e}",
                )
                .bg(if watched {
                    rgb(TEXT)
                } else {
                    rgba((SURFACE << 8) | 0xcb)
                })
                .text_color(rgb(if watched { BG } else { TEXT }))
                .on_click(cx.listener(|s, _, w, cx| s.toggle_flag(false, w, cx))),
            );
        }
        if !matches!(item.kind.as_str(), "Movie" | "Series") {
            let favorite = item.user_data.as_ref().and_then(|u| u.is_favorite) == Some(true);
            actions.push(
                glyph_button(
                    if favorite {
                        "Remove from favourites"
                    } else {
                        "Add to favourites"
                    },
                    "\u{eb51}",
                )
                .bg(if favorite {
                    rgb(TEXT)
                } else {
                    rgba((SURFACE << 8) | 0xcb)
                })
                .text_color(rgb(if favorite { BG } else { TEXT }))
                .on_click(cx.listener(|s, _, w, cx| s.toggle_flag(true, w, cx))),
            );
        }
        if item.playable() {
            actions.push(
                detail_tool(item, "Tracks and file info", "\u{e946}")
                    .bg(rgb(SURFACE))
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.state.info_open = !s.state.info_open;
                        s.state.detail_panel = None;
                        s.focus.focus(w, cx);
                        cx.notify();
                    })),
            );
        } else if matches!(
            item.kind.as_str(),
            "Series" | "Folder" | "CollectionFolder" | "Playlist" | "MusicArtist" | "MusicAlbum"
        ) || (item.kind == "BoxSet"
            && self
                .state
                .page
                .as_ref()
                .is_some_and(|p| !p.items.is_empty()))
        {
            for (shuffle, name) in [(false, "Play all"), (true, "Shuffle")] {
                let parent = item.clone();
                actions.push(pill(name, name, None, false).on_click(cx.listener(
                    move |s, _, w, cx| {
                        s.play_queue(None, Some(parent.clone()), shuffle, false, w, cx)
                    },
                )));
            }
        }
        if matches!(item.kind.as_str(), "MusicAlbum" | "MusicArtist" | "Audio") {
            let parent = item.clone();
            actions.push(
                pill("instant-mix", "Instant Mix", None, false).on_click(cx.listener(
                    move |s, _, w, cx| s.play_queue(None, Some(parent.clone()), false, true, w, cx),
                )),
            );
        }
        if item.playable() && item.can_download != Some(false) {
            let target = item.clone();
            actions.push(detail_tool(item, "Download", "\u{e896}").on_click(
                cx.listener(move |s, _, w, cx| s.open_download_quality(target.clone(), w, cx)),
            ));
        }
        if self.player.as_ref().is_some_and(|p| p.audio_only) && item.playable() {
            for (next, name) in [(true, "Play next"), (false, "Add to queue")] {
                let target = item.clone();
                actions.push(pill(name, name, None, false).on_click(cx.listener(
                    move |s, _, _, cx| {
                        let q = s.controls.queue.get_or_insert_with(Default::default);
                        if next {
                            q.push_front(target.clone());
                        } else {
                            q.push_back(target.clone());
                        }
                        cx.notify();
                    },
                )));
            }
        }
        if matches!(item.kind.as_str(), "Series" | "MusicAlbum" | "Playlist") {
            let target = item.clone();
            actions.push(
                pill("download-all", "Download all", None, false).on_click(cx.listener(
                    move |s, _, w, cx| {
                        if target.kind == "Series" {
                            s.open_series_download_quality(target.clone(), w, cx);
                        } else {
                            s.queue_download_group(target.clone(), w, cx);
                        }
                    },
                )),
            );
        }
        if matches!(
            item.kind.as_str(),
            "Movie" | "Episode" | "Series" | "MusicAlbum" | "Audio"
        ) {
            let edit = item.clone();
            actions.push(
                detail_tool(item, "Edit metadata and artwork", "\u{e70f}").on_click(cx.listener(
                    move |s, _, w, cx| {
                        s.state.detail_panel = None;
                        s.open_editor(edit.clone(), w, cx);
                    },
                )),
            );
        }
        actions
    }

    fn detail(&self, item: &Item, season: Option<&str>, w: &Window, cx: &mut Context<Self>) -> Div {
        if item.kind == "BoxSet" {
            return self.collection_page(item, w, cx);
        }
        let cinematic = self.state.screen.cinematic_detail();
        let mut head = if cinematic {
            self.cinematic_header(item, w, cx)
        } else {
            self.basic_detail_header(item, w, cx)
        };
        if self.state.editor.is_some() {
            head = head.child(self.edit_form(cx));
        }
        if self.state.info_open {
            head = head.child(self.file_info(item, cx));
        }
        if !cinematic && let Some(text) = item.overview.as_ref().filter(|t| !t.is_empty()) {
            head = head.child(
                div()
                    .px_5()
                    .pt_2()
                    .pb_4()
                    .child(section_heading("Overview", 21.))
                    .child(label(text.clone(), 15., TEXT).mt_2().line_height(px(23.))),
            );
        }
        if !cinematic && let Some(genres) = item.genres.as_ref().filter(|g| !g.is_empty()) {
            head = head.child(label(genres.join("  ·  "), 13., MUTED).px_5().pb_4());
        }
        let mut supplements = div();
        if item.kind == "Series" && self.owns_download_scope(item) {
            let rule = self.downloads.rules.iter().find(|r| r.series == item.id);
            let mut row = div()
                .px_5()
                .py_2()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(label("Automatic downloads", 14., TEXT));
            for (limit, name) in [(0, "Off"), (3, "Next 3 unwatched"), (5, "Next 5 unwatched")] {
                let series = item.clone();
                let specials = rule.is_some_and(|r| r.specials);
                let cleanup = rule.is_some_and(|r| r.cleanup_finished);
                row = row.child(
                    pill(name, name, None, rule.map_or(0, |r| r.limit) == limit).on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.rule(&series, limit, specials, cleanup, cx)
                        }),
                    ),
                );
            }
            if let Some(rule) = rule {
                let series = item.clone();
                let (limit, specials, cleanup) = (rule.limit, rule.specials, rule.cleanup_finished);
                let target = series.clone();
                row = row.child(
                    pill("sync-specials", "Include specials", None, specials).on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.rule(&series, limit, !specials, cleanup, cx)
                        }),
                    ),
                );
                row = row.child(
                    pill(
                        "sync-cleanup",
                        "Remove finished after replacement",
                        None,
                        cleanup,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.rule(&target, limit, specials, !cleanup, cx)
                    })),
                );
            }
            supplements = supplements.child(row);
        }
        if let Some(result) = &self.state.ratings {
            match result {
                Ok(scores) => {
                    let mut additional = scores
                        .iter()
                        .filter(|score| score.imdb_score().is_none())
                        .peekable();
                    if additional.peek().is_some() {
                        let group = div()
                            .px_5()
                            .py_2()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_3()
                            .child(section_heading("Ratings", 17.))
                            .children(additional.map(|score| {
                                let value = score
                                    .score
                                    .map(|n| format!("{n:.0}%"))
                                    .or_else(|| score.value.map(|n| n.to_string()))
                                    .unwrap_or_default();
                                label(format!("{}  {value}", score.source), 14., TEXT)
                            }));
                        if item.kind == "Series" {
                            supplements = supplements.child(group);
                        } else {
                            head = head.child(group);
                        }
                    }
                }
                Err(e) => {
                    let message = label(format!("MDBList · {e}"), 13., MUTED).px_5();
                    if item.kind == "Series" {
                        supplements = supplements.child(message);
                    } else {
                        head = head.child(message);
                    }
                }
            }
        }
        if item.kind == "Series" {
            return self.series_detail(item, season, head, supplements, w, cx);
        }
        head = head
            .children(self.chapter_programme(item, w, cx))
            .child(self.credits_extras(item, w, cx));
        if !item.playable() {
            let section = div()
                .px(px(CONTENT_GUTTER))
                .py_2()
                .child(section_heading("Titles", 21.));
            head = head.child(section);
        }
        let mut body = div()
            .id("title-details")
            .track_scroll(&self.state.scroll)
            .size_full()
            .overflow_y_scroll()
            .child(head);
        if let Some(page) = &self.state.page
            && !page.items.is_empty()
        {
            for (i, child) in page.items.iter().enumerate() {
                let target = child.clone();
                let mut thumbnail = div()
                    .relative()
                    .w(px(128.))
                    .h(px(72.))
                    .flex_none()
                    .overflow_hidden()
                    .rounded_md()
                    .bg(rgb(ACTIVE));
                if let Some(img_data) = self.artwork.get(child.landscape()) {
                    thumbnail = thumbnail.child(
                        img(img_data)
                            .size_full()
                            .rounded_md()
                            .object_fit(ObjectFit::Cover),
                    );
                }
                if let Some(strip) = self.card_format_strip(child, &("episode", i).into(), 128., cx)
                {
                    thumbnail = thumbnail.child(strip);
                }
                let row = accessibility::title_button(
                    div()
                        .id(("episode", i))
                        .relative()
                        .focusable()
                        .tab_stop(true),
                    child,
                    None,
                    false,
                );
                body = body.child(
                    accessibility::keyboard_focus(row, cx)
                        .focus(|d| d.bg(rgb(ACTIVE)))
                        .mx(px(CONTENT_GUTTER - 8.))
                        .px_2()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_4()
                        .when(self.keyboard && i == self.state.selection, |d| {
                            d.bg(rgb(ACTIVE))
                        })
                        .hover(|d| d.bg(rgb(SURFACE)))
                        .child(thumbnail)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(label(child.caption(), 12., MUTED).truncate())
                                .child(title(child.name.clone(), 16.).truncate())
                                .when_some(child.overview.clone(), |d, t| {
                                    d.child(label(t, 13., MUTED).line_clamp(2))
                                }),
                        )
                        .when(child.kind == "Episode", |row| {
                            let resume_target = self
                                .state
                                .series_target
                                .as_ref()
                                .filter(|ep| ep.id == child.id);
                            let episode = resume_target.unwrap_or(child);
                            let played =
                                episode.user_data.as_ref().and_then(|u| u.played) == Some(true);
                            let play = episode.clone();
                            row.when(
                                resume_target.is_some() && !played && episode.position() == 0,
                                |r| r.child(label("Up next", 13., BODY)),
                            )
                            .when(played && episode.position() == 0, |r| {
                                r.child(label("Watched", 13., MUTED))
                            })
                            .child(
                                pill(
                                    ("play-episode", i),
                                    episode_action(episode),
                                    Some(PLAY),
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |s, _, w, cx| {
                                        cx.stop_propagation();
                                        s.play_item(play.clone(), w, cx);
                                    },
                                )),
                            )
                        })
                        .when(item.kind == "Playlist", |d| {
                            d.children(self.playlist_entry_actions(
                                item,
                                child,
                                i,
                                page.total_record_count,
                                cx,
                            ))
                        })
                        .child(icon(NEXT, 14.))
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.open_item(target.clone(), w, cx)),
                        ),
                );
            }
            body = body.child(self.paging(cx));
        } else if !item.playable() {
            body = body.child(
                div()
                    .px_5()
                    .child(self.empty("No titles in this selection.")),
            );
        }
        body = body.when_some(self.similar_section(w, cx), |d, row| d.child(row));
        let nav = NavSize::for_width(w.viewport_size().width);
        let scrolled = item.kind == "Movie"
            && self
                .state
                .detail_hero
                .bounds_for_item(0)
                .is_some_and(|hero| {
                    -self.state.scroll.offset().y >= hero.size.height - px(nav.height())
                });
        div()
            .relative()
            .size_full()
            .min_h_0()
            .child(body)
            .when(scrolled, |d| {
                d.child(
                    div()
                        .id("compact-movie-header")
                        .absolute()
                        .top(px(nav.height()))
                        .left_0()
                        .right_0()
                        .occlude()
                        .px(px(CONTENT_GUTTER))
                        .py_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .bg(rgba(0x0b0d10fa))
                        .border_b_1()
                        .border_color(rgba(GLASS_EDGE))
                        .child(title(item.name.clone(), 18.).min_w_0().truncate())
                        .child(self.play_button(item, cx)),
                )
            })
    }
}

impl Library {
    fn action_notice(&self, cx: &Context<Self>) -> Option<Div> {
        if self.message.is_empty() {
            return None;
        }
        let failed = self
            .failed_action
            .as_ref()
            .filter(|action| action.applies_to(&self.message));
        Some(
            glass_panel(div())
                .relative()
                .mx_auto()
                .my_2()
                .max_w(px(900.))
                .bg(rgba(0x211e23f2))
                .child(notice_mark("action-status", "\u{e946}", rgb(0xffc9b0), cx))
                .px_4()
                .py_2()
                .flex()
                .items_center()
                .gap_2()
                .child(label(self.message.clone(), 14., TEXT).flex_1().min_w_0())
                .children(accessibility::status(&self.message))
                .when(
                    crate::player::PLAYBACK_CAPS.display_controls
                        && failed.is_some_and(|action| action.offer_display_settings),
                    |d| {
                        d.child(
                            pill(
                                "hdr-settings-error",
                                "Windows display settings",
                                None,
                                false,
                            )
                            .on_click(|_, _, cx| cx.open_url("ms-settings:display")),
                        )
                    },
                )
                .when(failed.is_some() && !self.busy, |d| {
                    d.child(
                        pill("retry-action", "Retry", Some(REFRESH), false)
                            .on_click(cx.listener(|s, _, w, cx| s.retry_notice(w, cx))),
                    )
                })
                .child(
                    glyph_button("Dismiss", "\u{e711}").on_click(cx.listener(|s, _, _, cx| {
                        s.message.clear();
                        s.failed_action = None;
                        cx.notify();
                    })),
                ),
        )
    }
}

impl Render for Library {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        scrolling::apply_motion_preference(self.prefs.appearance.reduce_motion, cx);
        self.sync_gallery(w, cx);
        self.sync_chapter_tiles(w, cx);
        if self.gallery.session.is_some() {
            self.sync_theme_media(w, cx);
            self.load_artwork(w, cx);
            return self.gallery_screen(w, cx);
        }
        if self
            .cover_return
            .as_ref()
            .is_some_and(|cover| cover.finished() || !scrolling::animations_enabled(cx))
        {
            self.cover_return = None;
            self.restore_view(NavigationDirection::Back, w, cx);
        }
        self.sync_theme_media(w, cx);
        if self
            .settings_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.page == SettingsPage::VideoQuality)
            && self.custom_mpv.enabled
            && self.custom_mpv_editor.is_none()
        {
            self.custom_mpv_editor = Some(cx.new(|cx| {
                gpui_component::input::TextareaState::new(w, cx)
                    .default_value(self.custom_mpv.text.clone())
            }));
        }
        // Keep the window state through a queued episode or track change.
        if !self.busy
            && self.player.as_ref().is_none_or(|p| p.audio_only)
            && let Some(fullscreen) = self.fullscreen_before_video.take()
            && w.is_fullscreen() != fullscreen
        {
            w.toggle_fullscreen();
        }
        let return_opacity = self.return_opacity(w, cx);
        let root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .text_color(rgb(TEXT))
            .font_family(UI_FONT)
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|s, _, _, _| {
                s.state.wheel_motion = None;
                s.state.shelf_motion = None;
                s.gallery.input();
            }))
            .on_key_down(cx.listener(Self::key))
            .children(accessibility::frame())
            .child(Self::mouse_navigation(cx))
            .children(self.smooth_scrolling(w, cx))
            .when(self.gallery.listening(), |root| {
                root.capture_key_down(cx.listener(|s, _, _, _| s.gallery.input()))
                    .child(self.gallery_pointer_input(cx))
            });
        let direction = self
            .player
            .as_ref()
            .filter(|p| p.keyboard_controls() && !p.panel_open)
            .and_then(|_| {
                self.menu_focus
                    .episode_transport
                    .iter()
                    .position(|h| h.is_focused(w))
            })
            .map(|i| {
                if i == 0 {
                    super::playback::EpisodeDirection::Previous
                } else {
                    super::playback::EpisodeDirection::Next
                }
            });
        if direction != self.controls.episode_focus.map(|(dir, _)| dir) {
            self.controls.episode_focus = direction.map(|dir| (dir, Instant::now()));
        }
        let chrome_opacity = self
            .player
            .as_mut()
            .filter(|_| !self.controls.mini)
            .map(|p| {
                let exploring =
                    p.keyboard_controls() && !self.focus.is_focused(w) && w.focused(cx).is_some();
                let interacting = accessibility::playback_focused(w, cx, p.keyboard_controls())
                    || self.scrub.is_some()
                    || self.controls.hover.is_some()
                    || self.controls.volume_hovered
                    || self.controls.episode_hover.is_some()
                    || self.controls.episode_focus.is_some()
                    || exploring;
                let opacity = p.controls_opacity(interacting, self.controls.animate_chrome, w);
                let height = f32::from(w.viewport_size().height - titlebar::height(w));
                p.position_subtitles(
                    if opacity > 0. {
                        player_chrome::CONTROLS_HEIGHT + 12.
                    } else {
                        0.
                    },
                    height,
                );
                opacity
            });
        #[cfg(target_os = "linux")]
        {
            let hide_cursor = chrome_opacity == Some(0.)
                && w.is_fullscreen()
                && w.is_window_active()
                && w.is_window_hovered()
                && self.credits_prompt().is_none();
            if hide_cursor && cx.is_cursor_visible() {
                cx.hide_cursor();
                self.playback_cursor_hidden = !cx.is_cursor_visible();
            } else if !hide_cursor && std::mem::take(&mut self.playback_cursor_hidden) {
                cx.show_cursor();
            }
        }
        if self.player.is_some() {
            self.load_trickplay(chrome_opacity.is_some_and(|a| a > 0.), w, cx);
            self.load_artwork(w, cx);
        } else if self.artwork.trickplay.active() {
            self.artwork.trickplay.clear(w, cx);
        }
        #[cfg(target_os = "linux")]
        let frame = {
            let previous = match self.player.as_mut() {
                Some(player) => player
                    .video_frame(w)
                    .and_then(|frame| self.video_image.replace(frame)),
                None => self.video_image.take(),
            };
            if let Some(old) = previous {
                cx.drop_image(old, Some(w));
            }
            self.video_image.clone()
        };
        if let Some(p) = &self.player
            && let Some(opacity) = chrome_opacity
        {
            self.state.search.restore_after_playback =
                matches!(self.state.screen, Screen::Search(_));
            if opacity == 0.
                && !self.focus.is_focused(w)
                && self.credits_prompt().is_none()
                && w.is_window_active()
            {
                self.focus.focus(w, cx);
            }
            let root = root
                .key_context(PLAYER_KEYS)
                .on_action(
                    cx.listener(|s, _: &NextPlayerControl, w, cx| s.step_player_focus(true, w, cx)),
                )
                .on_action(cx.listener(|s, _: &PreviousPlayerControl, w, cx| {
                    s.step_player_focus(false, w, cx)
                }))
                .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                    if s.player
                        .as_mut()
                        .is_some_and(|p| p.pointer_moved(e.position, w))
                    {
                        cx.notify();
                    }
                }));
            let video = div().size_full().relative().flex().flex_col();
            #[cfg(target_os = "linux")]
            let video = video
                .when(!p.direct_picture(), |video| video.bg(gpui::black()))
                .children(p.direct_layout())
                .children(frame.map(|image| {
                    gpui::img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill)
                }));
            return root
                .when(titlebar::visible(w), |d| d.child(titlebar::strip(w, cx)))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(self.playback_screen(video, p, w, opacity, cx)),
                );
        }
        let oled_surfaces = self.prefs.appearance.oled_surfaces;
        let root = root.bg(rgb(if oled_surfaces { 0 } else { AMBIENT_BASE }));
        if std::mem::take(&mut self.state.search.restore_after_playback) {
            self.state.search.restore_focus(w, cx);
        }
        if self.state.reload_series_target && !self.busy && self.message.is_empty() {
            self.load_series_target(false, w, cx);
        }
        if self.home_dirty
            && !self.busy
            && self.message.is_empty()
            && matches!(self.state.screen, Screen::Discover)
        {
            self.load(w, cx);
        }
        let motion = scrolling::animations_enabled(cx);
        if matches!(self.state.screen, Screen::Discover) && self.adding_connection.is_none() {
            self.advance_shelf(motion, w);
        }
        let side = self.gallery_width(w);
        if self.state.wall.gallery_width != side {
            self.state.wall.gallery_width = side;
            self.state.wall.needs_prefetch = true;
        }
        self.update_version_display(w, cx);
        self.sync_library_picks();
        if !self.state.screen.poster_library()
            || self.player.is_some()
            || self
                .state
                .wall
                .prefetch_due(self.state.wheel_motion.is_some())
        {
            self.load_artwork(w, cx);
            self.load_card_formats(w, cx);
        }
        if self.startup_timeout.is_some() {
            if self.waiting_for_discover(w) {
                return div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .font_family(UI_FONT)
                    .bg(rgb(0x090c10))
                    .children(accessibility::frame())
                    .when(titlebar::visible(w), |d| {
                        d.child(titlebar::sign_in_strip(w, cx))
                    })
                    .child(discover::startup_screen(motion));
            }
            self.startup_timeout = None;
            if let Some(item) = self.featured.get(self.hero)
                && matches!(self.state.screen, Screen::Discover)
            {
                // Reveal the decoded first backdrop at full opacity.
                self.artwork.update_marquee(item, w, false);
            }
        }
        self.load_search_target(w, cx);
        self.load_wall(w, cx);
        self.fetch_ratings(w, cx);
        self.load_similar(w, cx);
        self.load_extras(w, cx);
        let discover = matches!(self.state.screen, Screen::Discover);
        let mode = self.prefs.home.featured.background;
        let intensity = self.prefs.home.featured.colour_intensity;
        let surface = if discover {
            ArtworkSurface::Discover(mode, intensity)
        } else if self.state.screen.cinematic_detail()
            || matches!(&self.state.screen, Screen::Detail(item, _) if item.kind == "BoxSet")
        {
            ArtworkSurface::Details(mode, intensity)
        } else {
            ArtworkSurface::Ambient
        };
        let artwork = match &self.state.screen {
            Screen::Discover => self
                .featured
                .get(self.hero)
                .and_then(|item| self.artwork.update_marquee(item, w, motion)),
            Screen::Detail(item, _) => {
                if item.kind == "BoxSet" {
                    let key = self.collection_hero_key(item, w);
                    self.artwork.update_layers(
                        [key, None],
                        artwork::MarqueeSurface::Collection,
                        motion,
                        w,
                    )
                } else if matches!(surface, ArtworkSurface::Details(..)) {
                    self.artwork.reset_marquee();
                    self.artwork
                        .detail_has_backdrop(item, w)
                        .then(|| self.marquee_image(item, w))
                        .flatten()
                        .or_else(|| self.artwork.get(item.art(ArtKind::Poster)))
                } else {
                    self.artwork.reset_marquee();
                    self.marquee_image(item, w)
                }
            }
            screen if screen.catalog_preview() => {
                let poster = CatalogGrid::for_wall(
                    w,
                    screen,
                    self.prefs.poster_size,
                    self.state.wall.gallery_width,
                )
                .poster;
                self.state
                    .wall
                    .preview_item(screen, self.state.selection)
                    .and_then(|item| self.artwork.update_preview(item, screen, poster, w, motion))
            }
            _ => {
                self.artwork.reset_marquee();
                self.featured
                    .get(self.hero)
                    .and_then(|item| self.marquee_image(item, w))
            }
        };
        let sample_featured = self.prefs.appearance.artwork_accent_colours
            || self.prefs.appearance.artwork_glass_navigation;
        let featured_artwork = if sample_featured {
            if discover {
                artwork.clone()
            } else {
                self.featured
                    .get(self.hero)
                    .and_then(|item| self.marquee_image(item, w))
            }
        } else {
            None
        };
        self.artwork.glass.sample_featured_accent(
            featured_artwork.as_deref(),
            discover && motion && sample_featured,
        );
        let transition_start = if discover {
            self.artwork.marquee_transition_start()
        } else {
            None
        };
        self.artwork
            .glass
            .sample(artwork.as_deref(), surface, motion, transition_start, w, cx);
        self.update_lighting(artwork.as_deref(), w, cx);
        let connecting = self.server.is_none() || self.adding_connection.is_some();
        self.state.cover_anchors.clear();
        self.load_next_episode_page(w, cx);
        let content = if connecting {
            self.connection(w, cx)
        } else if let Some(panel) = &self.state.organizer {
            self.organizer_page(panel, cx)
        } else {
            match &self.state.screen {
                Screen::Detail(item, season) => self.detail(item, season.as_deref(), w, cx),
                Screen::Discover => self.discover(motion, w, cx),
                Screen::Library(tab, q) => self.browse(*tab, q, w, cx),
                Screen::Search(term) => self.search_view(term, w, cx),
                Screen::Live(_) | Screen::Guide(_) | Screen::Timers(_) => self.live_view(cx),
                Screen::Explore | Screen::ExploreTitle(_) => self.explore_view(cx),
                Screen::Anime | Screen::AnimeTitle(_) => self.anime_view(cx),
                Screen::Copies { item, action } => self.copy_picker(item, *action, cx),
                Screen::Downloads => self.download_view(w, cx),
                Screen::DownloadedTitle(item) => self.downloaded_title(item, cx),
            }
        };
        let hero = self.state.organizer.is_none()
            && (matches!(self.state.screen, Screen::Detail(..))
                || (self.state.screen.spotlight() && self.catalog_preview_visible())
                || matches!(self.state.screen, Screen::Discover)
                    && self.featured.get(self.hero).is_some());
        let cover = (!connecting).then(|| self.cover_frame(w)).flatten();
        let root = root.when(connecting, |d| d.child(connection::backdrop(motion)));
        let light_top = if discover && hero {
            (discover::marquee_size(w).height + self.state.scroll.offset().y).max(px(0.))
        } else {
            px(0.)
        };
        root.when(
            !connecting && !oled_surfaces && (!discover || self.featured.get(self.hero).is_none()),
            |d| d.child(self.artwork.glass.ambient()),
        )
        .when(!connecting, |d| {
            d.children(
                self.artwork
                    .glass
                    .background_light(self.prefs.appearance, light_top, None),
            )
        })
        .when(connecting && titlebar::visible(w), |d| {
            d.child(titlebar::sign_in_strip(w, cx))
        })
        .when(cover.is_some(), |d| d.overflow_hidden())
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(!connecting, |d| d.tab_index(1).tab_group().tab_stop(false))
                .when(!connecting && !hero, |d| {
                    d.pt(px(NavSize::for_width(w.viewport_size().width).clearance()))
                })
                .opacity(
                    return_opacity * cover.map_or(1., catalog_preview::CoverFrame::page_opacity),
                )
                .child(content),
        )
        .children(cover.and_then(|frame| self.cover_handoff(frame)))
        .when(!connecting, |d| d.child(self.top_navigation(w, cx)))
        // Discover and an empty downloaded library already provide recovery inline.
        .when(
            !connecting
                && self.is_offline(None)
                && !discover
                && !(matches!(self.state.screen, Screen::Downloads)
                    && self.state.wall.pages.total == Some(0)),
            |d| {
                let text = if self.offline.sign_in_required {
                    "Jellyfin rejected the saved sign-in · Showing saved content"
                } else {
                    "Offline · Showing saved content"
                };
                d.child(
                    div()
                        .flex_none()
                        .px_4()
                        .py_2()
                        .bg(rgb(SURFACE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(label(text, 13., BODY))
                        .children(accessibility::status(text))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(!matches!(self.state.screen, Screen::Downloads), |d| {
                                    d.child(
                                        pill_with_icon(
                                            "offline-downloads",
                                            "Downloads",
                                            Some(
                                                svg_icon(DOWNLOAD_ICON, 13., BODY)
                                                    .into_any_element(),
                                            ),
                                            false,
                                            "Downloads",
                                        )
                                        .on_click(
                                            cx.listener(|s, _, w, cx| {
                                                s.navigate(Screen::Downloads, w, cx)
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    pill(
                                        "offline-reconnect",
                                        if self.offline.sign_in_required {
                                            "Sign in again"
                                        } else {
                                            "Reconnect"
                                        },
                                        Some(REFRESH),
                                        false,
                                    )
                                    .on_click(
                                        cx.listener(|s, _, w, cx| {
                                            s.retry_offline_connection(w, cx)
                                        }),
                                    ),
                                ),
                        ),
                )
            },
        )
        .when_some(
            self.player.as_ref().filter(|p| p.audio_only && !connecting),
            |r, p| r.child(self.mini_player(p, cx)),
        )
        .children({
            #[cfg(any(windows, target_os = "linux"))]
            let notice = self.controller_notice(cx);
            #[cfg(not(any(windows, target_os = "linux")))]
            let notice: Option<Div> = None;
            notice
        })
        .when(
            !connecting && self.state.detail_panel == Some(DetailPanel::Editions),
            |d| d.child(self.version_overlay(w, cx)),
        )
        .children(if connecting || self.settings_overlay.is_some() {
            None
        } else {
            self.action_notice(cx)
        })
        .children(
            self.settings_overlay
                .as_ref()
                .filter(|_| !connecting)
                .map(|overlay| self.settings_panel(overlay, w, cx)),
        )
    }
}

#[cfg(test)]
mod poster_tests {
    use super::{ArtKind, CATALOG_GAP, CONTENT_GUTTER, CatalogGrid, Item, ShelfKind, poster_years};
    use crate::preferences::PosterSize;

    #[test]
    fn series_buttons_distinguish_the_resume_point_from_the_selected_opener() {
        let episode = |season, ticks| -> Item {
            serde_json::from_value(serde_json::json!({
                "Id":"ep","Name":"Pilot","Type":"Episode","ParentIndexNumber":season,
                "IndexNumber":1,"UserData":{"PlaybackPositionTicks":ticks}
            }))
            .unwrap()
        };
        assert_eq!(
            super::episode_button_text(&episode(1, 80000000)),
            "Resume S1 E1 · 0:08"
        );
        assert_eq!(super::episode_button_text(&episode(2, 0)), "Play S2 E1");
    }

    #[test]
    fn recent_series_use_primary_posters_and_respect_series_status() {
        let mut series: Item = serde_json::from_value(serde_json::json!({
            "Id": "show", "Name": "Show", "Type": "Series",
            "ImageTags": {"Primary": "poster"}, "BackdropImageTags": ["backdrop"],
            "ProductionYear": 2021, "EndDate": "2025-09-01T00:00:00Z", "Status": "Continuing"
        }))
        .unwrap();
        assert_eq!(
            ShelfKind::RecentTv.art(&series),
            series.art(ArtKind::Poster)
        );
        let mut still = series.art(ArtKind::SmallBackdrop).unwrap();
        still.max_width = 720;
        assert_eq!(ShelfKind::Continue.art(&series), Some(still));
        assert_eq!(poster_years(&series), "2021 – Present");
        series.status = Some("Ended".into());
        assert_eq!(poster_years(&series), "2021 – 2025");
        series.production_year = Some(2025);
        assert_eq!(poster_years(&series), "2025");
    }

    #[test]
    fn posters_fill_each_row_at_windowed_and_4k_sizes() {
        for (width, scale, columns, art) in [
            (650., 1., 3, ArtKind::Poster),
            (1080., 1., 5, ArtKind::Poster),
            (3840. / 1.25, 1.25, 15, ArtKind::Poster),
            (3840., 1., 15, ArtKind::Poster),
            (1920., 2., 9, ArtKind::LargePoster),
        ] {
            let grid = CatalogGrid::new(width, scale);
            assert_eq!(grid.columns, columns);
            assert_eq!(grid.poster, art);
            let used = grid.card_width * columns as f32 + CATALOG_GAP * (columns - 1) as f32;
            let remaining = width - 2. * CONTENT_GUTTER - used;
            assert!((0. ..columns as f32).contains(&remaining));
        }
    }

    #[test]
    fn library_poster_sizes_reflow_at_windowed_and_maximized_4k_widths() {
        for (client, counts) in [(1348., [7, 5, 4]), (3840., [20, 15, 11])] {
            let scale = 1.25;
            let available = client / scale - 2. * CONTENT_GUTTER - 24.;
            for (size, count) in [PosterSize::Small, PosterSize::Medium, PosterSize::Large]
                .into_iter()
                .zip(counts)
            {
                let grid = CatalogGrid::wall_fit(available, scale, size);
                assert_eq!(grid.columns, count);
                let used = grid.card_width * count as f32 + CATALOG_GAP * (count - 1) as f32;
                assert!((0. ..count as f32).contains(&(available - used)));
                assert_eq!(
                    grid.poster == ArtKind::LargePoster,
                    grid.card_width * scale > 320.
                );
            }
        }
    }
}
