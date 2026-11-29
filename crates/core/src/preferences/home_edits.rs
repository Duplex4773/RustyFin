use super::{DismissedTitle, FeaturedPreferences, HomePreferences, Item, RemovalScope};

/// An applied Discover preference change. Keep it in the UI to offer Undo.
#[derive(Clone, PartialEq, Eq)]
pub enum HomeEdit {
    Continue(DismissedTitle),
    Hidden(DismissedTitle),
    MoreLike(DismissedTitle),
}

#[derive(Clone, Copy)]
pub enum FeaturedFeedback {
    Hide,
    MoreLike,
}

impl HomePreferences {
    /// Hide a title in Continue Watching without touching Jellyfin playback progress.
    pub fn dismiss_continue(&mut self, item: &Item, scope: RemovalScope) -> Option<HomeEdit> {
        let title = DismissedTitle::from_item(item, scope);
        if title.copies.is_empty() || self.dismissed.contains(&title) {
            return None;
        }
        self.dismissed.push(title.clone());
        Some(HomeEdit::Continue(title))
    }

    pub fn restore_continue(&mut self, title: &DismissedTitle) {
        self.dismissed.retain(|dismissed| dismissed != title);
    }
}

impl FeaturedPreferences {
    /// Record feedback for this title and its copies from loaded feeds.
    pub fn record_feedback<'a>(
        &mut self,
        item: &Item,
        related: impl Iterator<Item = &'a Item>,
        feedback: FeaturedFeedback,
    ) -> Option<HomeEdit> {
        let title = DismissedTitle::for_feature(item, related);
        let (list, edit) = match feedback {
            FeaturedFeedback::Hide => (&mut self.hidden, HomeEdit::Hidden(title)),
            FeaturedFeedback::MoreLike => (&mut self.more_like, HomeEdit::MoreLike(title)),
        };
        if edit.title().copies.is_empty() || list.iter().any(|t| t.matches_feature(item)) {
            return None;
        }
        list.push(edit.title().clone());
        Some(edit)
    }
}

impl HomeEdit {
    pub fn title(&self) -> &DismissedTitle {
        match self {
            Self::Continue(t) | Self::Hidden(t) | Self::MoreLike(t) => t,
        }
    }

    /// Reverse this preference edit. The host updates its visible shelves.
    pub fn undo(&self, prefs: &mut HomePreferences) {
        match self {
            Self::Continue(title) => prefs.restore_continue(title),
            Self::Hidden(title) => prefs.featured.hidden.retain(|t| t != title),
            Self::MoreLike(title) => prefs.featured.more_like.retain(|t| t != title),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn undo_only_reverses_the_selected_discover_edit() {
        let mut item: Item = from_value(json!({
            "Id": "one", "Name": "One", "Type": "Episode", "SeriesId": "series",
            "UserData": {"PlaybackPositionTicks": 400}
        }))
        .unwrap();
        assert!(
            HomePreferences::default()
                .dismiss_continue(&item, RemovalScope::Item)
                .is_none()
        );
        item.origin = Some("west".into());
        let mut prefs = HomePreferences::default();
        let dismissed = prefs.dismiss_continue(&item, RemovalScope::Series).unwrap();
        assert!(
            prefs
                .dismiss_continue(&item, RemovalScope::Series)
                .is_none()
        );
        let hidden = prefs
            .featured
            .record_feedback(&item, std::iter::empty(), FeaturedFeedback::Hide)
            .unwrap();
        assert!(
            prefs
                .featured
                .record_feedback(&item, std::iter::empty(), FeaturedFeedback::Hide)
                .is_none()
        );
        let liked = prefs
            .featured
            .record_feedback(&item, std::iter::empty(), FeaturedFeedback::MoreLike)
            .unwrap();
        let mut other = item.clone();
        other.origin = Some("east".into());
        assert!(!dismissed.title().contains(&other));
        dismissed.undo(&mut prefs);
        assert!(prefs.dismissed.is_empty());
        assert_eq!(item.position(), 400);
        assert_eq!(prefs.featured.hidden.len(), 1);
        assert_eq!(prefs.featured.more_like.len(), 1);
        hidden.undo(&mut prefs);
        liked.undo(&mut prefs);
        assert!(prefs.featured.hidden.is_empty());
        assert!(prefs.featured.more_like.is_empty());
    }
}
