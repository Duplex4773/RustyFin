//! Account-scoped references for catalog and offline records.
use super::{Item, offline::Download};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemRef<'a> {
    pub account: &'a str,
    pub id: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EditionRef<'a> {
    pub item: ItemRef<'a>,
    pub source_id: &'a str,
}

impl Item {
    /// Serialized items can lack an origin. Supply a fallback only when the
    /// caller knows which account's catalog or download profile owns the item.
    pub fn reference<'a>(&'a self, fallback_account: Option<&'a str>) -> Option<ItemRef<'a>> {
        let account = self
            .origin
            .as_deref()
            .or(fallback_account)
            .filter(|key| !key.is_empty())?;
        Some(ItemRef {
            account,
            id: &self.id,
        })
    }
}

impl ItemRef<'_> {
    pub fn edition<'a>(&'a self, source_id: &'a str) -> EditionRef<'a> {
        EditionRef {
            item: *self,
            source_id,
        }
    }
}

impl Download {
    /// Offline storage supplies the owning account separately from the serialized item.
    pub fn reference<'a>(&'a self, profile_account: &'a str) -> Option<EditionRef<'a>> {
        Some(EditionRef {
            item: self.item.reference(Some(profile_account))?,
            source_id: &self.source.id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn collisions_and_legacy_downloads_keep_their_account_and_edition() {
        let mut west: Item = from_value(json!({"Id":"same","Name":"Same"})).unwrap();
        west.origin = Some("west".into());
        let mut east = west.clone();
        east.origin = Some("east".into());
        let west_ref = west.reference(None).unwrap();
        assert_ne!(east.reference(Some("west")), Some(west_ref));
        assert_ne!(west_ref.edition("first"), west_ref.edition("second"));

        let offline: Download = from_value(json!({
            "item":{"Id":"same","Name":"Same"},"source":{"Id":"first"},"format":"mkv","queued":0
        }))
        .unwrap();
        assert!(offline.item.reference(None).is_none());
        assert_eq!(offline.reference("west"), Some(west_ref.edition("first")));
        assert_ne!(offline.reference("east"), offline.reference("west"));
    }
}
