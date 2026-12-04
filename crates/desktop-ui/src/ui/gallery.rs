use super::*;
use crate::{
    jellyfin::{Art, ArtKind},
    preferences::GalleryMode,
};
use std::collections::HashSet;

const IDLE_DELAY: Duration = Duration::from_secs(120);
const SLIDE_TIME: Duration = Duration::from_secs(12);
const BLACK_DELAY: Duration = Duration::from_secs(300);
pub(super) const DISSOLVE: Duration = Duration::from_millis(1450);

#[derive(Default)]
pub(super) struct Gallery {
    pub(super) session: Option<Session>,
    clock: Option<Task<()>>,
    idle_since: Option<Instant>,
}

pub(super) struct Slide {
    pub(super) name: String,
    pub(super) kind: &'static str,
    pub(super) year: Option<u32>,
    pub(super) minutes: Option<u64>,
    pub(super) art: Option<Art>,
    pub(super) poster: Option<Art>,
    pub(super) logo: Option<Art>,
}

impl Slide {
    fn new(item: &Item, width: u16, logos: bool) -> Option<Self> {
        let kind = match item.kind.as_str() {
            "Movie" => "Movie",
            "Series" => "TV show",
            _ => return None,
        };
        let art = item.art(ArtKind::Backdrop).map(|mut art| {
            art.max_width = width;
            art
        });
        let poster = item.art(ArtKind::LargePoster);
        (art.is_some() || poster.is_some()).then(|| Self {
            name: item.name.clone(),
            kind,
            year: item.production_year,
            minutes: item
                .run_time_ticks
                .filter(|ticks| item.kind == "Movie" && *ticks >= 600_000_000)
                .map(|ticks| ticks / 600_000_000),
            art,
            poster,
            logo: if logos { item.art(ArtKind::Logo) } else { None },
        })
    }

    fn image_key(&self, artwork: &Artwork) -> Option<Art> {
        self.art
            .iter()
            .chain(&self.poster)
            .find(|art| !artwork.failed(art))
            .cloned()
    }

    pub(super) fn picture(&self, artwork: &Artwork) -> Option<(std::sync::Arc<RenderImage>, bool)> {
        let key = self.image_key(artwork)?;
        let poster = key.kind == ArtKind::LargePoster;
        Some((artwork.get(Some(key))?, poster))
    }
}

pub(super) struct Session {
    slides: Vec<Slide>,
    index: usize,
    previous: Option<usize>,
    pub(super) opened: Instant,
    pub(super) changed: Instant,
    pub(super) black_since: Option<Instant>,
    fade_to_black: bool,
    entered_fullscreen: bool,
    previous_focus: Option<FocusHandle>,
    pointer: Point<Pixels>,
}

impl Session {
    pub(super) fn slide(&self) -> &Slide {
        &self.slides[self.index]
    }

    pub(super) fn previous(&self) -> Option<&Slide> {
        self.previous.map(|index| &self.slides[index])
    }

    fn next(&self, artwork: &Artwork) -> Option<usize> {
        (1..self.slides.len())
            .map(|step| (self.index + step) % self.slides.len())
            .find(|&index| self.slides[index].image_key(artwork).is_some())
    }

    fn step(&mut self, now: Instant, artwork: &Artwork, animate: bool) -> bool {
        if self.black_since.is_some() {
            return false;
        }
        if self.fade_to_black && now.duration_since(self.opened) >= BLACK_DELAY {
            self.previous = None;
            self.black_since = Some(now);
            return true;
        }
        if now.duration_since(self.changed) < SLIDE_TIME
            && self.slide().image_key(artwork).is_some()
        {
            return false;
        }
        let Some(next) = self.next(artwork) else {
            return false;
        };
        if self.slides[next].picture(artwork).is_none() {
            return false;
        }
        self.previous = animate.then_some(self.index);
        self.index = next;
        self.changed = now;
        true
    }

    pub(super) fn artwork(&self, artwork: &Artwork) -> Vec<Art> {
        if self
            .black_since
            .is_some_and(|time| time.elapsed() >= DISSOLVE)
        {
            return Vec::new();
        }
        let next = self.next(artwork).map(|index| &self.slides[index]);
        let fading = self.changed.elapsed() < DISSOLVE;
        [Some(self.slide()), next, self.previous().filter(|_| fading)]
            .into_iter()
            .flatten()
            .flat_map(|slide| [slide.image_key(artwork), slide.logo.clone()])
            .flatten()
            .collect()
    }
}

impl Gallery {
    pub(super) fn listening(&self) -> bool {
        self.clock.is_some()
    }

    pub(super) fn input(&mut self) {
        self.idle_since = None;
    }

    pub(super) fn pointer_moved(&mut self, position: Point<Pixels>) -> bool {
        let Some(session) = &mut self.session else {
            return false;
        };
        if session.entered_fullscreen && session.opened.elapsed() < Duration::from_millis(275) {
            session.pointer = position;
            return false;
        }
        session.pointer != position
    }
}

impl Library {
    fn gallery_candidates(&self) -> impl Iterator<Item = &Item> {
        let detail = match &self.state.screen {
            Screen::Detail(item, _) => Some(item.as_ref()),
            _ => None,
        };
        detail
            .into_iter()
            .chain(self.state.wall.item(self.state.selection))
            .chain(self.featured.get(self.hero))
            .chain(&self.featured)
            .chain(self.shelves.iter().flat_map(|shelf| &shelf.items))
            .chain(self.state.wall.near_items())
            .chain(self.state.page.iter().flat_map(|page| &page.items))
    }

    fn gallery_available(&self, w: &mut Window, cx: &mut App) -> bool {
        self.server.is_some()
            && self.player.is_none()
            && !self.busy
            && self.adding_connection.is_none()
            && self.state.organizer.is_none()
            && self.state.editor.is_none()
            && self.state.subtitle_search.is_none()
            && self.popup_menu.is_none()
            && !w.has_active_dialog(cx)
    }

    pub(super) fn sync_gallery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let active = self.gallery.session.is_some();
        let auto = self.settings_overlay.is_none()
            && self.prefs.appearance.gallery_mode != GalleryMode::Off
            && matches!(
                self.state.screen,
                Screen::Discover | Screen::Library(..) | Screen::Detail(..)
            );
        if !active && (!auto || !self.gallery_available(w, cx)) {
            self.gallery.input();
            self.gallery.clock = None;
            return;
        }
        if self.gallery.clock.is_some() {
            return;
        }
        self.gallery.clock = Some(cx.spawn_in(w, async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if view
                    .update_in(cx, |s, w, cx| s.tick_gallery(w, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn tick_gallery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !w.is_window_active() {
            self.gallery.input();
            return;
        }
        let now = Instant::now();
        if let Some(session) = &mut self.gallery.session {
            if session.step(now, &self.artwork, scrolling::animations_enabled(cx)) {
                cx.notify();
            }
        } else if self.settings_overlay.is_none()
            && self.gallery_available(w, cx)
            && now.duration_since(*self.gallery.idle_since.get_or_insert(now)) >= IDLE_DELAY
        {
            self.gallery.input();
            self.start_gallery(false, w, cx);
        }
    }

    pub(super) fn start_gallery(&mut self, manual: bool, w: &mut Window, cx: &mut Context<Self>) {
        if manual && self.player.is_some() {
            self.message = "Stop playback to start Gallery Mode.".into();
            cx.notify();
            return;
        }
        if self.gallery.session.is_some() || !self.gallery_available(w, cx) {
            return;
        }
        let width = if f32::from(w.viewport_size().width) * w.scale_factor() > 1920. {
            3840
        } else {
            2560
        };
        let mut seen = HashSet::new();
        let mut movies = 0;
        let mut shows = 0;
        let slides: Vec<_> = self
            .gallery_candidates()
            .filter_map(|item| {
                let count = match item.kind.as_str() {
                    "Movie" => &mut movies,
                    "Series" => &mut shows,
                    _ => return None,
                };
                if *count == 12 {
                    return None;
                }
                let slide = Slide::new(item, width, self.prefs.appearance.show_title_logos)?;
                if !seen.insert((item.origin.as_deref(), item.id.as_str()))
                    || self.source_server(item.origin.as_deref()).is_none()
                {
                    return None;
                }
                *count += 1;
                Some(slide)
            })
            .take(24)
            .collect();
        if slides.is_empty() {
            if manual {
                self.message = "No movie or TV artwork is available for Gallery Mode yet.".into();
                cx.notify();
            }
            return;
        }
        let now = Instant::now();
        self.state.wheel_motion = None;
        self.state.shelf_motion = None;
        self.gallery.session = Some(Session {
            slides,
            index: 0,
            previous: None,
            opened: now,
            changed: now,
            black_since: None,
            fade_to_black: self.prefs.appearance.gallery_mode == GalleryMode::ArtworkThenBlack,
            entered_fullscreen: !w.is_fullscreen(),
            previous_focus: w.focused(cx),
            pointer: w.mouse_position(),
        });
        self.focus.focus(w, cx);
        if !w.is_fullscreen() {
            w.toggle_fullscreen();
        }
        if cx.is_cursor_visible() {
            cx.hide_cursor();
        }
        cx.notify();
    }

    pub(super) fn end_gallery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.gallery.session.take() else {
            return;
        };
        self.gallery.input();
        self.dwell.reset();
        cx.show_cursor();
        if session.entered_fullscreen && w.is_fullscreen() {
            w.toggle_fullscreen();
        }
        if let Some(focus) = session.previous_focus {
            focus.focus(w, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{ArtKind, Artwork, BLACK_DELAY, Item, SLIDE_TIME, Session, Slide};
    use gpui::Point;
    use std::time::Instant;

    #[test]
    fn gallery_uses_movie_and_series_art_and_optional_logos() {
        let item = |kind| {
            serde_json::from_value::<Item>(serde_json::json!({
                "Id": "one",
                "Type": kind,
                "Name": "Fixture",
                "ImageTags": {"Primary": "poster", "Logo": "logo"},
                "ProductionYear": 2024,
                "RunTimeTicks": 5_400_000_000_u64,
            }))
            .unwrap()
        };
        let movie = Slide::new(&item("Movie"), 2560, true).unwrap();
        assert_eq!(movie.year, Some(2024));
        assert_eq!(movie.minutes, Some(9));
        assert_eq!(movie.logo.unwrap().kind, ArtKind::Logo);
        assert_eq!(movie.poster.unwrap().kind, ArtKind::LargePoster);
        let show = Slide::new(&item("Series"), 2560, false).unwrap();
        assert_eq!(show.kind, "TV show");
        assert!(show.logo.is_none() && show.minutes.is_none());
        assert!(Slide::new(&item("Episode"), 2560, true).is_none());
    }

    #[test]
    fn gallery_waits_for_the_next_image_and_stops_advancing_on_black() {
        let slide = |id| {
            let item = serde_json::from_value(serde_json::json!({
                "Type": "Movie", "Id": id, "Name": id, "BackdropImageTags": ["backdrop"]
            }))
            .unwrap();
            Slide::new(&item, 2560, false).unwrap()
        };
        let art = Artwork::default();
        let now = Instant::now();
        let mut session = Session {
            slides: vec![slide("first"), slide("second")],
            index: 0,
            previous: None,
            opened: now,
            changed: now,
            black_since: None,
            fade_to_black: true,
            entered_fullscreen: false,
            previous_focus: None,
            pointer: Point::default(),
        };
        assert_eq!(session.artwork(&art).len(), 2);
        assert!(!session.step(now + SLIDE_TIME, &art, true));
        assert_eq!(session.slide().name, "first");
        assert!(session.step(now + BLACK_DELAY, &art, true));
        assert_eq!(session.black_since, Some(now + BLACK_DELAY));
        assert!(!session.step(now + BLACK_DELAY + SLIDE_TIME, &art, true));
    }
}
