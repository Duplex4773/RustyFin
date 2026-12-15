use super::*;
use crate::jellyfin::{Source, formats::bitrate_label, offline::Download};
use crate::player::PlaybackOutput;
use gpui_component::FocusTrapElement as _;

#[derive(Default)]
pub(in crate::ui) struct Versions {
    selected: Option<Version>,
    display: Option<VersionDisplay>,
    scroll: ScrollHandle,
}

struct VersionDisplay {
    id: Option<DisplayId>,
    label: String,
    output: PlaybackOutput,
    resolution: Option<crate::jellyfin::VideoResolution>,
}

#[derive(Clone, PartialEq, Eq)]
enum Version {
    Server(String),
    Local(String),
}

fn route_hint(source: &Source, output: PlaybackOutput) -> &'static str {
    if !source.supports_direct_play {
        return "Jellyfin will negotiate the playback format.";
    }
    let streams = source.media_streams.as_deref().unwrap_or_default();
    let facts = crate::jellyfin::hdr::VideoFacts::from_streams(streams);
    if facts.track_count == 0 || !facts.all_ranges_known {
        return "Video range unavailable. Checked again at playback.";
    }
    #[cfg(windows)]
    {
        use crate::jellyfin::{Route, windows_video_route};
        let Ok(route) = windows_video_route(streams) else {
            return "Incomplete video metadata. Compatibility cannot be confirmed.";
        };
        match output {
            PlaybackOutput::Hdr10
                if route
                    .for_hdr10_display(streams)
                    .is_some_and(|r| r.hdr10_base_layer()) =>
            {
                return "Dolby Vision → HDR10 · This version has a compatible HDR10 base layer.";
            }
            PlaybackOutput::Hdr10 if route == Route::Profile7 => {
                return "Dolby Vision Profile 7 · The enhancement layer is checked at playback.";
            }
            PlaybackOutput::Hdr10 if facts.dolby.is_some() => {
                return "Dolby Vision → HDR · Conversion via mpv, subject to decoder support.";
            }
            PlaybackOutput::Sdr(_) if source.has_hdr_video() || facts.dolby.is_some() => {
                return "HDR → SDR · Tone mapping for the current display.";
            }
            PlaybackOutput::Hdr10 if source.has_hdr_video() => {
                return "HDR source · HDR output available.";
            }
            _ => {}
        }
    }
    #[cfg(not(windows))]
    let _ = output;
    if facts.dolby.is_some() {
        "Dolby Vision source · Playback checks the display and decoder before choosing an HDR format."
    } else if source.has_hdr_video() {
        "HDR source · Output depends on the active display and renderer."
    } else {
        "SDR source · Original video if playback limits allow."
    }
}

impl Library {
    pub(super) fn version_target<'a>(&'a self, item: &'a Item) -> Option<&'a Item> {
        let target = if item.kind == "Series" {
            self.state.series_target.as_ref()?
        } else {
            item
        };
        (!self.is_offline(Some(target))
            && !target.editions().is_empty()
            && (target.editions().len() > 1 || self.ready_versions(target).next().is_some()))
        .then_some(target)
    }

    pub(super) fn prepare_versions(&mut self) {
        let Screen::Detail(title, _) = &self.state.screen else {
            return;
        };
        let selected = self
            .version_target(title)
            .and_then(|item| item.detail_source(self.state.choice.source.as_deref()))
            .map(|source| Version::Server(source.id.clone()));
        self.state.versions = Versions {
            selected,
            ..Default::default()
        };
    }

    // Display enumeration can be expensive. Only probe when opening the panel
    // or crossing monitors. Playback independently rechecks its actual output.
    pub(super) fn update_version_display(&mut self, w: &Window, cx: &App) {
        if self.state.detail_panel != Some(DetailPanel::Editions)
            && !matches!(self.state.screen, Screen::Copies { .. })
        {
            self.state.versions.display = None;
            return;
        }
        let id = w.display(cx).map(|d| d.id());
        if self
            .state
            .versions
            .display
            .as_ref()
            .is_some_and(|d| d.id == id)
        {
            return;
        }
        let output = crate::player::playback_output(w);
        let mode = match output {
            #[cfg(windows)]
            PlaybackOutput::Hdr10 => "HDR10 display",
            #[cfg(windows)]
            PlaybackOutput::Sdr(_) => "SDR display",
            PlaybackOutput::Default => match crate::player::hdr_settings(w) {
                Some(settings) if settings.enabled => "HDR enabled",
                Some(_) => "SDR display",
                None => "Current display",
            },
        };
        let size = crate::player::display_resolution(w, cx);
        let text = size.map_or_else(
            || mode.to_owned(),
            |r| format!("{mode}  ·  {} × {}", r.width, r.height),
        );
        self.state.versions.display = Some(VersionDisplay {
            id,
            label: text,
            output,
            resolution: size,
        });
    }

    pub(super) fn version_display_label(&self) -> Option<Div> {
        self.state
            .versions
            .display
            .as_ref()
            .map(|d| metadata_label(d.label.clone(), 13., BODY))
    }

    pub(super) fn version_route(&self, source: &Source) -> &'static str {
        let display = self.state.versions.display.as_ref();
        let output = display.map_or(PlaybackOutput::Default, |d| d.output);
        if self.prefs.video.transcoding.above_display
            && display
                .and_then(|d| d.resolution)
                .is_some_and(|limit| limit.exceeded_by(source))
        {
            return "Above the display resolution · Your settings request a smaller stream from Jellyfin.";
        }
        if super::super::playback::prefers_transcoding(source, &self.prefs) {
            return "Your codec preferences request server transcoding.";
        }
        route_hint(source, output)
    }

    fn ready_versions<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = (&'a Download, u64)> {
        let owns = self.owns_download_scope(item);
        self.downloads.records.iter().filter_map(move |d| {
            if owns
                && d.item.id == item.id
                && d.belongs_to(item)
                && let Some(super::super::downloads::DownloadFile::Complete(bytes)) =
                    self.downloads.file(&d.storage_key())
            {
                Some((d, bytes))
            } else {
                None
            }
        })
    }

    fn play_version(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.player.as_ref().is_some_and(|p| p.audio_only) {
            self.stop();
        }
        if self.player.is_some() {
            return;
        }
        let Screen::Detail(title, _) = &self.state.screen else {
            return;
        };
        let Some(target) = self.version_target(title).cloned() else {
            self.back(w, cx);
            return;
        };
        match self.state.versions.selected.clone() {
            Some(Version::Server(source)) if target.editions().iter().any(|s| s.id == source) => {
                let same = target.id == title.id && target.origin == title.origin;
                let mut choice = MediaChoice {
                    source: Some(source),
                    ..Default::default()
                };
                if same {
                    if self.state.choice.source == choice.source {
                        choice = self.state.choice.clone();
                    } else {
                        self.choose(choice.clone(), cx);
                        if self.state.choice.source != choice.source {
                            return;
                        }
                    }
                }
                self.back(w, cx);
                self.controls = Controls::default();
                self.begin_with_edition(target, None, Some(choice), w, cx);
            }
            Some(Version::Local(key)) => {
                let download = self
                    .ready_versions(&target)
                    .find(|(d, _)| d.storage_key() == key)
                    .map(|(d, _)| d.clone());
                if let Some(d) = download {
                    self.back(w, cx);
                    self.play_download(d, w, cx);
                }
            }
            _ => {}
        }
    }

    fn version_row(
        &self,
        key: Version,
        index: usize,
        name: String,
        caption: String,
        badges: Option<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let active = self.state.versions.selected.as_ref() == Some(&key);
        let accent = self.cinema_accent();
        let button = div()
            .id(("choose-version", index))
            .focusable()
            .tab_stop(true)
            .when(active, |d| d.track_focus(&self.detail_current_focus))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded_lg()
            .cursor_pointer()
            .border_1()
            .border_color(if active { accent } else { rgba(0xffffff1f) })
            .bg(if active {
                Rgba { a: 0.10, ..accent }
            } else {
                rgba(0xffffff07)
            })
            .hover(|d| d.bg(rgba(0xffffff16)))
            .focus_visible(|d| d.border_color(rgb(FOCUS)))
            .child(
                div()
                    .size(px(15.))
                    .flex_none()
                    .rounded_full()
                    .border_1()
                    .border_color(if active { accent } else { rgb(MUTED) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(active, |d| {
                        d.child(div().size(px(9.)).rounded_full().bg(accent))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(title(name.clone(), 15.).truncate())
                    .child(metadata_label(caption.clone(), 13., BODY).truncate()),
            )
            .children(badges);
        named_button(
            button,
            format!(
                "{}{} · {caption}",
                if active { "Selected · " } else { "" },
                name
            ),
        )
        .on_click(cx.listener(move |s, _, w, cx| {
            s.state.versions.selected = Some(key.clone());
            // The selected row takes over this handle on the next frame. Keep
            // keyboard and controller focus attached across that handover.
            s.detail_current_focus.focus(w, cx);
            cx.notify();
        }))
    }

    pub(super) fn version_overlay(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let Screen::Detail(item, _) = &self.state.screen else {
            return div();
        };
        let Some(target) = self.version_target(item) else {
            return div();
        };
        let state = &self.state.versions;
        let mut rows = div()
            .id("version-options")
            .track_scroll(&state.scroll)
            .overflow_y_scroll()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2();
        let mut hint = "Select a version to see playback information.";
        let mut valid = false;
        for (i, source) in target.editions().iter().enumerate() {
            let key = Version::Server(source.id.clone());
            if state.selected.as_ref() == Some(&key) {
                valid = true;
                hint = self.version_route(source);
            }
            let caption = source.estimated_bitrate().map_or_else(
                || "Server".to_owned(),
                |b| format!("Server · {}", bitrate_label(b)),
            );
            let badges = self
                .prefs
                .appearance
                .show_technical_badges
                .then(|| format_strip::strip(&target.file_formats(Some(&source.id)), true))
                .flatten();
            rows = rows.child(self.version_row(key, i, source.name(), caption, badges, cx));
        }
        for (i, (download, bytes)) in self.ready_versions(target).enumerate() {
            let key = Version::Local(download.storage_key());
            if state.selected.as_ref() == Some(&key) {
                valid = true;
                hint = "Play the saved copy on this device using its local watch progress.";
            }
            rows = rows.child(self.version_row(
                key,
                target.editions().len() + i,
                "Downloaded".to_owned(),
                format!(
                    "{} · {:.2} GB",
                    library_media::download_quality(download),
                    bytes as f64 / 1e9
                ),
                self.saved_format(download),
                cx,
            ));
        }
        let label_text = if matches!(state.selected, Some(Version::Local(_))) {
            "Play download".to_owned()
        } else if target.position() > 0 {
            resume_at(target)
        } else {
            "Play".to_owned()
        };
        let mut panel = div()
            .w_full()
            .max_w(px(610.))
            .min_w_0()
            .max_h(px((f32::from(w.viewport_size().height) - 54.).max(280.)))
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .rounded_xl()
            .border_1()
            .border_color(rgba(0xffffff26))
            .bg(rgba(0x10171efa))
            .focus_trap("version-focus", &self.detail_panel_focus)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        self.eyebrow(episode_heading(target, target.name.clone()))
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        glyph_button("Close versions", "\u{e711}")
                            .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                    ),
            )
            .child(section_heading("Choose a version", 25.))
            .children(self.version_display_label())
            .child(rows)
            .child(label(hint, 14., TEXT).line_height(px(20.)));
        if valid {
            let remaining = target
                .run_time_ticks
                .filter(|&total| {
                    target.position() > 0
                        && total > target.position()
                        && matches!(state.selected, Some(Version::Server(_)))
                })
                .map(|total| (total - target.position()).div_ceil(600_000_000));
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        pill("play-version", label_text, Some(PLAY), PillStyle::Primary)
                            .on_click(cx.listener(|s, _, w, cx| s.play_version(w, cx))),
                    )
                    .children(
                        remaining.map(|left| metadata_label(format!("{left} min left"), 13., BODY)),
                    ),
            );
        }
        let poster = self
            .artwork
            .get(item.art(ArtKind::LargePoster))
            .or_else(|| self.artwork.get(item.art(ArtKind::Poster)));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(38.))
            .p_5()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("close-version-shade")
                    .bg(rgba(0x020407b8))
                    .backdrop_blur(px(8.))
                    .occlude()
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            )
            .when(w.viewport_size().width >= px(995.), |d| {
                d.children(poster.map(|p| {
                    img(p)
                        .w(px(240.))
                        .h(px(360.))
                        .rounded_lg()
                        .object_fit(ObjectFit::Contain)
                }))
            })
            .child(reveal_panel(
                div()
                    .w_full()
                    .min_w_0()
                    .max_w(px(610.))
                    .child(panel.occlude()),
                "version-panel-reveal",
                point(px(0.), px(6.)),
                cx,
            ))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{PlaybackOutput, Source, route_hint};
    fn source(profile: u8, base: Option<u8>) -> Source {
        serde_json::from_value(serde_json::json!({
            "SupportsDirectPlay": true,
            "MediaStreams":[{"Type":"Video","Codec":"hevc","VideoRangeType":"DOVI",
                "DvProfile":profile, "DvBlSignalCompatibilityId":base}]
        }))
        .unwrap()
    }

    #[test]
    fn hdr10_preview_requires_a_confirmed_compatible_base() {
        let hint = |profile, base| route_hint(&source(profile, base), PlaybackOutput::Hdr10);
        assert!(hint(8, Some(1)).contains("HDR10 base"));
        for (profile, base) in [
            (5, None),
            (8, None),
            (8, Some(2)),
            (8, Some(4)),
            (7, Some(1)),
        ] {
            assert!(!hint(profile, base).contains("HDR10 base"));
        }
        assert!(!route_hint(&source(8, Some(1)), PlaybackOutput::Default).contains("HDR10 base"));
    }
}
