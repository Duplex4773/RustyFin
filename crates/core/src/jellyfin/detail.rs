use super::{ExtraKind, Item, Server};
use anyhow::Result;

pub type OptionalTitles = Option<Result<Vec<Item>, String>>;

/// Separately load and retry optional detail-page content.
#[derive(Default)]
pub struct DetailExtras {
    pub related: OptionalTitles,
    pub extras: [OptionalTitles; ExtraKind::ALL.len()],
}

impl DetailExtras {
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.extras
            .iter()
            .flatten()
            .filter_map(|feed| feed.as_ref().ok())
            .flatten()
    }

    pub fn related_items(&self) -> &[Item] {
        self.related
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn failed_extras(&self) -> impl Iterator<Item = ExtraKind> {
        ExtraKind::ALL
            .into_iter()
            .zip(&self.extras)
            .filter_map(|(kind, result)| {
                result.as_ref().is_some_and(Result::is_err).then_some(kind)
            })
    }

    pub fn retry_extras(&mut self) {
        for feed in &mut self.extras {
            if feed.as_ref().is_some_and(Result::is_err) {
                *feed = None;
            }
        }
    }
}

impl Item {
    pub fn related_id(&self) -> Option<&str> {
        match self.kind.as_str() {
            "Movie" | "Series" => Some(&self.id),
            "Episode" => self.series_id.as_deref(),
            _ => None,
        }
    }
}

impl Server {
    pub fn related_to(&self, item: &Item) -> Result<Vec<Item>> {
        self.ensure_origin(item)?;
        match item.related_id() {
            Some(id) => self.similar_titles(id),
            None => Ok(Vec::new()),
        }
    }
}
