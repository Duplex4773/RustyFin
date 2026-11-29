use super::*;
use crate::jellyfin::episodes::{EpisodeGroup, EpisodeSeason, downloaded_episode_group};

pub(super) const EPISODE_ROW_HEIGHT: f32 = 112.;

#[derive(Default)]
pub(super) struct EpisodeDrawer {
    pub seasons: Vec<EpisodeSeason>,
    pub selected: usize,
    pub result: Option<Result<Vec<Item>, String>>,
    job: Option<Task<()>>,
}

impl EpisodeDrawer {
    pub fn items(&self) -> &[Item] {
        match &self.result {
            Some(Ok(items)) => items,
            _ => &[],
        }
    }
}

impl Library {
    pub(super) fn has_episode_drawer(&self) -> bool {
        self.playing
            .as_ref()
            .is_some_and(|i| i.kind == "Episode" && i.series_id.is_some())
    }

    pub(super) fn load_episode_drawer(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(playing) = self.playing.clone() else {
            return;
        };
        let Some(server) = self.source_server(playing.origin.as_deref()) else {
            return;
        };
        if playing.series_id.is_none() {
            return;
        }
        let drawer = &mut self.controls.episodes;
        let seasons = drawer.seasons.clone();
        let selected = drawer.selected;
        let offline = self
            .downloads
            .playing
            .as_ref()
            .and(self.downloads.profile.clone());
        let records = offline.as_ref().map(|_| {
            self.downloads
                .records
                .iter()
                .filter(|d| {
                    d.item.kind == "Episode"
                        && d.item.series_id.as_ref() == playing.series_id.as_ref()
                })
                .cloned()
                .collect::<Vec<_>>()
        });
        drawer.result = None;
        self.menu_focus.scroll.set_offset(Point::default());
        let work = cx.background_executor().spawn(async move {
            match offline.zip(records) {
                Some((profile, records)) => Ok(downloaded_episode_group(
                    &profile,
                    &records,
                    &playing,
                    seasons.get(selected),
                )),
                None => server.episode_group(&playing, seasons, selected),
            }
        });
        drawer.job = Some(cx.spawn_in(w, async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |s, cx| {
                let drawer = &mut s.controls.episodes;
                drawer.result = Some(match result {
                    Ok(EpisodeGroup {
                        seasons,
                        selected,
                        episodes,
                    }) => {
                        drawer.seasons = seasons;
                        drawer.selected = selected;
                        Ok(episodes)
                    }
                    Err(e) => Err(format!("Could not load episodes. {e:#}")),
                });
                if s.controls.menu == PlayerMenu::Episodes {
                    s.menu_focus.entering.set(true);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn select_episode_season(
        &mut self,
        index: usize,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let drawer = &mut self.controls.episodes;
        if index >= drawer.seasons.len() {
            return;
        }
        let changed = drawer.selected != index;
        drawer.selected = index;
        self.enter_player_menu(PlayerMenu::Episodes, cx);
        if changed {
            self.load_episode_drawer(w, cx);
        }
    }
}
