use super::*;

/// Ambient media prepared for a Details view. These streams have no playback reporter.
#[derive(Default)]
pub struct DetailThemeMedia {
    pub song: Option<OriginalPlayback>,
    pub backdrop: Option<OriginalPlayback>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct ThemeLists {
    theme_songs_result: Option<ThemeItems>,
    theme_videos_result: Option<ThemeItems>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ThemeItems {
    items: Vec<Item>,
}

impl Server {
    /// Fetch only theme media assigned to this title, on its owning account.
    pub fn detail_theme_media(
        &self,
        title: &Item,
        songs: bool,
        backdrops: bool,
    ) -> Result<DetailThemeMedia> {
        self.ensure_origin(title)?;
        if !songs && !backdrops {
            return Ok(DetailThemeMedia::default());
        }
        let lists: ThemeLists = read(
            self.get(&["Items", &title.id, "ThemeMedia"])
                .query(&[("userId", self.user_id()?), ("inheritFromParent", "false")]),
        )?;
        let select = |items: Option<ThemeItems>, audio_only| {
            let mut item = items?.items.into_iter().next()?;
            item.origin = self.identity().map(|account| account.key());
            let mut request = self
                .playback(
                    &item,
                    &MediaChoice {
                        subtitle: Some(-1),
                        ..Default::default()
                    },
                )
                .ok()?;
            request.audio_only = audio_only;
            request.resume = 0.;
            request.reporter = None;
            Some(request)
        };
        Ok(DetailThemeMedia {
            song: songs
                .then(|| select(lists.theme_songs_result, true))
                .flatten(),
            backdrop: backdrops
                .then(|| select(lists.theme_videos_result, false))
                .flatten(),
        })
    }
}
