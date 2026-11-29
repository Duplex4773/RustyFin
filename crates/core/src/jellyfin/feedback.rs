use super::{Item, Server, UserData, identity::ItemRef};
use anyhow::{Result, ensure};

#[derive(Clone, Copy)]
pub enum TitleFeedback {
    Favourite(bool),
    Watched(bool),
    Thumb(Option<bool>),
}

impl TitleFeedback {
    pub fn toggle_flag(item: &Item, favourite: bool) -> Self {
        let old = item
            .user_data
            .as_ref()
            .and_then(|data| {
                if favourite {
                    data.is_favorite
                } else {
                    data.played
                }
            })
            .unwrap_or(false);
        if favourite {
            Self::Favourite(!old)
        } else {
            Self::Watched(!old)
        }
    }

    pub fn toggle_thumb(item: &Item, up: bool) -> Option<Self> {
        if !matches!(item.kind.as_str(), "Movie" | "Series") {
            return None;
        }
        let current = item.user_data.as_ref().and_then(UserData::thumb);
        Some(Self::Thumb((current != Some(up)).then_some(up)))
    }

    /// Rating responses may omit watch progress and favourite status.
    pub fn merge(self, item: &mut Item, data: &UserData) {
        if matches!(self, Self::Thumb(_)) {
            let current = item.user_data.get_or_insert_with(Default::default);
            current.likes = data.likes;
            current.rating = data.rating;
        } else {
            item.user_data = Some(data.clone());
        }
    }
}

impl Server {
    pub fn apply_title_feedback(
        &self,
        target: ItemRef<'_>,
        change: TitleFeedback,
    ) -> Result<UserData> {
        ensure!(
            Some(target.account) == self.identity().map(|account| account.key()).as_deref(),
            "This title belongs to another Jellyfin account."
        );
        match change {
            TitleFeedback::Favourite(value) => self.set_user_flag(target.id, true, value),
            TitleFeedback::Watched(value) => self.set_user_flag(target.id, false, value),
            TitleFeedback::Thumb(value) => self.set_personal_rating(target.id, value),
        }
    }
}
