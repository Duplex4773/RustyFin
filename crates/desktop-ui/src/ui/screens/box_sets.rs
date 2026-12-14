//! Collection gallery. Fetch metadata for visible sets only. Retain the small
//! display summary, never the members' complete media sources or credits.
use super::collection::{CollectionStats, progress_track};
use super::*;
use crate::jellyfin::{
    Art,
    catalog_cache::{View, cached_page},
    formats::Formats,
};
use std::collections::HashMap;

pub(super) const CAPTION_AND_STACK: f32 = 102.;
const STACK: f32 = 12.;
const RADIUS: f32 = 8.;
const PARALLEL: usize = 2;

pub(super) fn cover_height(width: f32) -> f32 {
    ((width - STACK) * 9. / 16.).round()
}

struct Summary {
    stats: CollectionStats,
    covers: Vec<Art>,
    formats: Option<Formats>,
}

type OwnerAndSet = (Option<String>, String);
fn key(item: &Item) -> OwnerAndSet {
    (item.origin.clone(), item.id.clone())
}

#[derive(Default)]
pub(in crate::ui) struct BoxSets {
    ready: HashMap<OwnerAndSet, Option<Summary>>,
    jobs: HashMap<OwnerAndSet, Task<()>>,
}

impl BoxSets {
    fn get(&self, item: &Item) -> Option<&Summary> {
        self.ready.get(&key(item))?.as_ref()
    }

    pub(super) fn formats(&self, item: &Item) -> Option<Formats> {
        self.get(item)?.formats.clone()
    }
}

fn summary(
    server: &Server,
    item: &Item,
    offline: bool,
    copies: Vec<(Server, Item)>,
) -> Option<Summary> {
    let page = if offline {
        cached_page(
            &server.profile_path().ok()?,
            View::Children {
                item: &item.id,
                season: None,
            },
            item.origin.as_deref()?,
        )?
    } else {
        server.collection_lineup(item).ok()?
    };
    let members = &page.items;
    // Flat sets already include streams. Resolve editions locally using the
    // same source choice as the other cards. Nested sets need a recursive query.
    let formats = if !offline && (!copies.is_empty() || members.iter().any(Item::format_group)) {
        Formats::for_copies(std::iter::once((server.clone(), item.clone())).chain(copies)).ok()
    } else {
        let mut formats = Formats::default();
        for member in members.iter().filter(|i| i.playable()) {
            if let Ok(file) = server.card_formats(member) {
                formats.merge(file);
            }
        }
        Some(formats)
    };
    let covers = members.iter().filter_map(Item::landscape).take(3).collect();
    Some(Summary {
        stats: CollectionStats::new(members),
        covers,
        formats,
    })
}

impl Library {
    pub(in crate::ui) fn load_box_sets(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let wall = &mut self.state.wall;
        if wall.sets.jobs.len() >= PARALLEL {
            return;
        }
        let visible = wall.visible.clone();
        if wall.sets.ready.len() > 128 {
            let keep: std::collections::HashSet<_> = visible
                .clone()
                .filter_map(|i| wall.item(i))
                .map(key)
                .collect();
            wall.sets.ready.retain(|k, _| keep.contains(k));
        }
        for index in visible {
            let wall = &self.state.wall;
            let Some(item) = wall.item(index) else {
                continue;
            };
            let id = key(item);
            if wall.sets.ready.contains_key(&id) || wall.sets.jobs.contains_key(&id) {
                continue;
            }
            let Some(server) = self.source_server(item.origin.as_deref()) else {
                continue;
            };
            let offline = self.is_offline(Some(item));
            let copies = item
                .copies
                .iter()
                .filter(|copy| !self.is_offline(Some(copy)))
                .filter_map(|copy| {
                    Some((self.source_server(copy.origin.as_deref())?, copy.clone()))
                })
                .collect();
            let item = item.clone();
            let work = cx
                .background_executor()
                .spawn(async move { summary(&server, &item, offline, copies) });
            let job_id = id.clone();
            let job = cx.spawn_in(w, async move |view, cx| {
                let result = work.await;
                let _ = view.update(cx, |s, cx| {
                    let wall = &mut s.state.wall;
                    wall.sets.jobs.remove(&job_id);
                    wall.sets.ready.insert(job_id, result);
                    wall.needs_prefetch = true;
                    cx.notify();
                });
            });
            let jobs = &mut self.state.wall.sets.jobs;
            jobs.insert(id, job);
            if jobs.len() >= PARALLEL {
                break;
            }
        }
    }

    fn gallery_covers(&self, item: &Item) -> Vec<Art> {
        let mut keys = Vec::with_capacity(3);
        let members = self
            .state
            .wall
            .sets
            .get(item)
            .into_iter()
            .flat_map(|s| s.covers.iter().cloned());
        for mut art in item
            .art(ArtKind::SmallBackdrop)
            .into_iter()
            .chain(members)
            .chain(item.art(ArtKind::Thumb))
        {
            if art.kind == ArtKind::Thumb {
                art.kind = ArtKind::LargePoster;
            }
            art.max_width = if keys.is_empty() { 800 } else { 320 };
            if self.artwork.failed(&art)
                || keys
                    .iter()
                    .any(|k: &Art| k.owner == art.owner && k.kind == art.kind)
            {
                continue;
            }
            keys.push(art);
            if keys.len() == 3 {
                break;
            }
        }
        keys
    }

    pub(in crate::ui) fn box_set_artwork(&self) -> Vec<Art> {
        let wall = &self.state.wall;
        let mut covers = Vec::new();
        let mut edges = Vec::new();
        for item in wall.visible.clone().filter_map(|i| wall.item(i)) {
            let mut layers = self.gallery_covers(item).into_iter();
            covers.extend(layers.next());
            edges.extend(layers);
        }
        covers.extend(edges);
        covers
    }

    pub(super) fn box_set_card(
        &self,
        item: &Item,
        width: f32,
        selected: bool,
        id: ElementId,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let summary = self.state.wall.sets.get(item);
        let art = self.gallery_covers(item);
        let accent = rgb(0xffb47d);
        let glow = self.artwork.preview(art.first()).map_or(accent, |p| p.tint);
        let tint = if self.prefs.appearance.artwork_accent_colours {
            glow
        } else {
            accent
        };
        let height = cover_height(width);
        let front = width - STACK;
        let mut stack = div().relative().w_full().h(px(height + STACK)).flex_none();
        let ambient = self.prefs.appearance.ambient_shelf_lighting;
        for depth in (1..=2).rev() {
            let shift = depth as f32 * 5.;
            stack = stack.child(
                div()
                    .absolute()
                    .left(px(shift))
                    .top(px(STACK - shift))
                    .w(px(front))
                    .h(px(height - 4.))
                    .rounded(px(RADIUS))
                    .bg(rgb(SURFACE))
                    .when_some(self.artwork.get(art.get(depth).cloned()), |d, image| {
                        d.child(
                            img(image)
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .rounded(px(RADIUS)),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(RADIUS))
                            .bg(rgba(if depth == 2 { 0x02030592 } else { 0x0506094a }))
                            .border_1()
                            .border_color(rgba(0xffffff24)),
                    ),
            );
        }
        let mut face = div()
            .relative()
            .rounded(px(RADIUS))
            .bg(rgb(SURFACE))
            .overflow_hidden();
        if let Some(image) = self.artwork.get(art.first().cloned()) {
            let poster = art[0].kind == ArtKind::LargePoster;
            face = face.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(RADIUS))
                    .object_fit(if poster {
                        ObjectFit::Contain
                    } else {
                        ObjectFit::Cover
                    }),
            );
        } else {
            face = face.flex().items_center().justify_center().child(
                title(item.name.clone(), 18.)
                    .px_3()
                    .line_clamp(2)
                    .text_ellipsis(),
            );
        }
        face = face.children(self.card_format_strip(item, &id, front, cx));
        if let Some(summary) = summary {
            face = face.child(
                label(summary.stats.count(), 12., TEXT)
                    .absolute()
                    .bottom(px(9.))
                    .right(px(9.))
                    .rounded(px(6.))
                    .px_2()
                    .py_1()
                    .bg(rgba(0x06090ce6))
                    .font_weight(FontWeight::SEMIBOLD),
            );
        }
        stack = stack.child(
            div()
                .absolute()
                .top(px(STACK))
                .rounded(px(RADIUS))
                .when(ambient, |d| {
                    d.shadow(vec![BoxShadow {
                        blur_radius: px(24.),
                        offset: point(px(0.), px(7.)),
                        ..illumination(glow, 0.8)
                    }])
                })
                .child(face_motion::art_card(
                    face, front, height, selected, None, None, tint,
                )),
        );
        let caption = summary.map(|s| s.stats.caption()).unwrap_or_else(|| {
            item.production_year
                .map(|y| y.to_string())
                .unwrap_or_default()
        });
        let body = div()
            .flex()
            .flex_col()
            .w_full()
            .child(stack)
            .child(
                title(item.name.clone(), 17.)
                    .mt(px(9.))
                    .line_height(px(22.))
                    .truncate()
                    .when(selected, |d| d.text_color(tint)),
            )
            .child(label(caption, 13., BODY).line_height(px(20.)).truncate())
            .when_some(summary, |d, s| {
                d.child(
                    progress_track(&s.stats.progress, tint)
                        .mt(px(9.))
                        .w(px(front)),
                )
            });
        card_frame(body, width, id)
    }
}
