use super::*;
use crate::jellyfin::trickplay::Frame;

#[derive(PartialEq, Eq)]
struct Page {
    account: String,
    item: String,
    source: String,
    frames: Vec<(usize, Frame)>,
}

#[derive(Default)]
pub(in crate::ui) struct ChapterTiles {
    page: Option<Page>,
    images: Vec<(usize, Arc<RenderImage>)>,
    task: Option<Task<()>>,
}

impl ChapterTiles {
    pub(in crate::ui) fn get(&self, index: usize) -> Option<Arc<RenderImage>> {
        self.images
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, im)| im.clone())
    }

    pub(super) fn clear(&mut self, w: &mut Window, cx: &mut App) {
        self.task = None;
        self.page = None;
        for (_, image) in self.images.drain(..) {
            cx.drop_image(image, Some(w));
        }
    }
}

impl Library {
    fn chapter_tile_page(&self, w: &Window) -> Option<Page> {
        if self.gallery.session.is_some() {
            return None;
        }
        let (item, source, range) = if let Some(player) = &self.player {
            if self.downloads.playing.is_some() {
                return None;
            }
            (
                self.playing.as_ref()?,
                &player.opening_request.source,
                self.filmstrip_range(w)?,
            )
        } else {
            let Screen::Detail(item, _) = &self.state.screen else {
                return None;
            };
            if item.kind != "Movie" {
                return None;
            }
            (
                item.as_ref(),
                item.detail_source(self.state.choice.source.as_deref())?,
                self.chapter_window(item, w),
            )
        };
        item.trickplay.as_ref()?;
        let account = item
            .origin
            .as_deref()
            .or_else(|| Some(self.server.as_ref()?.identity()?.key.as_str()))?;
        if self.offline.owner_offline(Some(account)) {
            return None;
        }
        let mut frames = Vec::new();
        for i in range {
            if let Some(key) = item.art(ArtKind::Chapter(i)) {
                // Resolve advertised stills first, so a late 404 doesn't restart this page's sheets.
                if !self.artwork.settled(&key) {
                    return None;
                }
                if !self.artwork.failed(&key) {
                    continue;
                }
            }
            if let Some(frame) = item.chapter_tile(i, &source.id, 320) {
                frames.push((i, frame));
            }
        }
        if frames.is_empty() {
            return None;
        }
        Some(Page {
            account: account.to_owned(),
            item: item.id.clone(),
            source: source.id.clone(),
            frames,
        })
    }

    pub(in crate::ui) fn sync_chapter_tiles(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let page = self.chapter_tile_page(w);
        if self.artwork.chapter_tiles.page == page {
            return;
        }
        self.artwork.chapter_tiles.clear(w, cx);
        let Some(page) = page else { return };
        let Some(server) = self.source_server(Some(&page.account)) else {
            return;
        };
        let item = page.item.clone();
        let source = page.source.clone();
        let mut frames = page.frames.clone();
        frames.sort_by_key(|(_, frame)| (frame.sheet.width, frame.sheet.index));
        self.artwork.chapter_tiles.page = Some(page);
        self.artwork.chapter_tiles.task = Some(cx.spawn_in(w, async move |view, cx| {
            // Fetch a sheet once for all visible chapters in it, and release it before the next.
            for group in frames.chunk_by(|a, b| a.1.sheet == b.1.sheet) {
                let (server, item, source) = (server.clone(), item.clone(), source.clone());
                let group = group.to_vec();
                let images = cx
                    .background_executor()
                    .spawn(async move {
                        let sheet = server
                            .trickplay_sheet(&item, &source, group[0].1.sheet)
                            .ok()?;
                        Some(
                            group
                                .into_iter()
                                .filter_map(|(i, f)| {
                                    let image = RenderImage::new(vec![f.crop(&sheet).ok()?]);
                                    Some((i, Arc::new(image)))
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .await;
                if let Some(images) = images {
                    let _ = view.update(cx, |s, cx| {
                        s.artwork.chapter_tiles.images.extend(images);
                        cx.notify();
                    });
                }
            }
        }));
    }
}
