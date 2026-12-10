use super::*;
use rustyfin_core::playback_info::{Delivery, OutputColor, PlaybackSummary, VideoRange};

fn delivery_presentation(delivery: Delivery) -> (&'static str, u32) {
    match delivery {
        Delivery::Direct => ("playback/direct", 0xccdfd8),
        Delivery::Local => ("playback/local", 0xd3d5dc),
        Delivery::Transcode => ("playback/transcode", 0xffce92),
    }
}

fn badge(text: &str) -> Div {
    label(text.to_owned(), 11., TEXT)
        .font_weight(FontWeight::BOLD)
        .line_height(px(14.))
        .px(px(4.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgba(0xffffff52))
}

fn formats(p: &Player) -> PlaybackSummary {
    let request = &p.opening_request;
    let delivery = if request.server_tone_mapped() {
        Delivery::Transcode
    } else if p.local_file {
        Delivery::Local
    } else {
        Delivery::Direct
    };
    let color = match &request.route {
        _ if p.status.rtx_hdr_active => OutputColor::Confirmed(VideoRange::Hdr),
        Route::Dolby(_) | Route::Mel81 => OutputColor::Confirmed(VideoRange::DolbyVision),
        _ if p.compositor_manages_video_colour() => OutputColor::Unreported,
        Route::Sdr { .. } => OutputColor::Confirmed(VideoRange::Sdr),
        Route::DolbyHdr10Base | Route::FelHdr10 | Route::MelHdr10 => {
            OutputColor::RendererWithFallback(VideoRange::Hdr10)
        }
        Route::MpvDolby | Route::MpvProfile7 { .. } => {
            OutputColor::RendererWithFallback(VideoRange::Hdr)
        }
        Route::Mpv => OutputColor::Renderer,
        _ => OutputColor::Unreported,
    };
    PlaybackSummary::new(
        &request.source,
        p.status.video_format,
        delivery,
        color,
        request.transcode_reason,
    )
}

pub(in crate::ui::screens) fn detail_rows(p: &Player) -> Vec<(&'static str, String)> {
    let summary = formats(p);
    let mut rows = vec![
        ("Source", summary.source.label()),
        ("Playback", summary.playback.label()),
        ("Delivery", summary.delivery.description().into()),
    ];
    if p.status.rtx_hdr_active {
        rows.push(("Enhancement", "NVIDIA RTX Video HDR".into()));
    }
    if let Some(reason) = summary.transcode_reason {
        rows.push(("Reason", reason.label().into()));
    }
    rows
}

pub(super) fn strip(
    p: &Player,
    focus: &FocusHandle,
    active: bool,
    cx: &mut Context<Library>,
) -> impl IntoElement {
    let request = &p.opening_request;
    let summary = formats(p);
    let delivery = summary.delivery;
    let size = summary.playback.resolution.as_deref();
    let range = summary.playback.range.as_deref();
    let (glyph, tint) = delivery_presentation(delivery);
    let mut details = vec![delivery.label().to_owned()];
    details.extend(size.map(str::to_owned));
    if let Some(range) = range {
        details.push(if range == "DV" { "Dolby Vision" } else { range }.to_owned());
    }
    if let Some(original) = summary
        .source
        .range
        .as_deref()
        .filter(|original| Some(*original) != range)
    {
        details.push(format!("Source: {original}"));
    }
    if request.route.hdr10_base_layer() {
        details.push("Compatible HDR10 base layer".into());
    }
    if matches!(request.route, Route::Sdr { .. }) {
        details.push("Tone-mapped to SDR".into());
    }
    let description = details.join(" · ");
    let route = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(svg_icon(glyph, 16., tint))
        .when(delivery == Delivery::Transcode, |d| {
            d.child(label("Transcode", 12., tint).font_weight(FontWeight::SEMIBOLD))
        });
    let row = div()
        .flex()
        .items_center()
        .gap(px(5.))
        .mt(px(2.))
        .child(route)
        .when(size.is_some() || range.is_some(), |d| {
            d.child(div().flex_none().w(px(1.)).h(px(12.)).bg(rgba(0xffffff38)))
        })
        .children(size.map(badge))
        .children(range.map(badge));
    let row = row
        .id("playback-badges")
        .cursor_pointer()
        .rounded(px(4.))
        .px(px(2.))
        .hover(|d| d.bg(rgba(0xffffff22)))
        .focus_visible(|d| d.bg(rgba(0xffffff40)));
    accessibility::focus(
        accessibility::button(
            row,
            format!("Playback details, {description}"),
            Some(focus.clone()),
            active,
        ),
        focus,
    )
    .on_click(cx.listener(|s, _, w, cx| s.toggle_player_menu(PlayerMenu::PlaybackDetails, w, cx)))
    .tooltip(move |w, cx| player_tooltip(Tooltip::new(description.clone())).build(w, cx))
}
