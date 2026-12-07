use super::{CatalogQuery, Item, LIBRARY_PAGE_SIZE, Page, catalog_initial};
use std::{collections::BTreeMap, ops::Range};

/// The cached portion of a Browse result and its independent alphabetical index.
#[derive(Default)]
pub struct CatalogPages {
    items: BTreeMap<usize, Item>,
    pub total: Option<usize>,
    pub letters: BTreeMap<char, usize>,
    pub whole_result: bool,
    pub scanned: usize,
}

impl CatalogPages {
    pub fn total_changed(&self, total: usize) -> bool {
        self.total.is_some_and(|old| old != total)
    }

    pub fn invalidate(&mut self) {
        self.items.clear();
        self.letters.clear();
        self.scanned = 0;
        if self.whole_result || self.total == Some(0) {
            self.total = None;
        }
    }

    pub fn loaded_items(&self) -> impl Iterator<Item = &Item> {
        self.items.values()
    }

    pub fn item(&self, index: usize) -> Option<&Item> {
        self.items.get(&index)
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.items
            .iter()
            .find_map(|(&i, item)| (item.id == id).then_some(i))
    }

    pub fn near_items(
        &self,
        visible: &Range<usize>,
        columns: usize,
    ) -> impl Iterator<Item = &Item> {
        self.items
            .range(self.near_range(visible, columns))
            .map(|(_, item)| item)
    }

    fn near_range(&self, visible: &Range<usize>, columns: usize) -> Range<usize> {
        let total = self.total.unwrap_or(0);
        visible
            .start
            .saturating_sub(columns.saturating_mul(2))
            .min(total)
            ..visible
                .end
                .saturating_add(columns.saturating_mul(2))
                .min(total)
    }

    pub fn needed_offset(&self, visible: &Range<usize>, columns: usize) -> Option<usize> {
        let Some(total) = self.total else {
            return Some(0);
        };
        if self.items.len() == total {
            return None;
        }
        // Prioritize what is on screen after a jump, then prefetch adjacent rows.
        let first_missing = visible
            .clone()
            .chain(self.near_range(visible, columns))
            .find(|i| *i < total && !self.items.contains_key(i))?;
        let start = first_missing / LIBRARY_PAGE_SIZE * LIBRARY_PAGE_SIZE;
        (start..=first_missing).find(|i| !self.items.contains_key(i))
    }

    pub fn index_letters(&mut self, letters: impl IntoIterator<Item = char>) {
        for letter in letters {
            self.letters.entry(letter).or_insert(self.scanned);
            self.scanned += 1;
        }
    }

    /// Merge a returned page. The caller resets its outstanding requests when this changes the total.
    pub fn receive(
        &mut self,
        offset: usize,
        page: Page,
        alphabetical: bool,
        selection: usize,
        visible: &Range<usize>,
        columns: usize,
    ) -> bool {
        let total = page.total_record_count;
        if self.total_changed(total) {
            self.invalidate();
        }
        self.total = Some(total);
        if page.items.is_empty() && offset < total {
            return false;
        }
        if alphabetical && offset == self.scanned {
            self.index_letters(
                page.items
                    .iter()
                    .map(|item| catalog_initial(item.sort_name.as_deref(), &item.name)),
            );
        }
        self.items.extend((offset..total).zip(page.items));
        if !self.whole_result && self.items.len() > LIBRARY_PAGE_SIZE * 6 {
            let near = self.near_range(visible, columns);
            let keep = near.start.saturating_sub(2 * LIBRARY_PAGE_SIZE)
                ..near.end.saturating_add(2 * LIBRARY_PAGE_SIZE);
            self.items
                .retain(|index, _| *index == selection || keep.contains(index));
        }
        true
    }

    /// Update cached metadata and indicate whether membership changed.
    pub fn update_items(&mut self, q: &CatalogQuery, update: &impl Fn(&mut Item)) -> bool {
        let mut changed_membership = false;
        for item in self.items.values_mut() {
            let included = |i: &Item| {
                let data = i.user_data.as_ref();
                (!q.favorites || data.and_then(|d| d.is_favorite) == Some(true))
                    && (!q.unwatched || data.and_then(|d| d.played) != Some(true))
            };
            let before = included(item);
            update(item);
            changed_membership |= before != included(item);
        }
        if changed_membership {
            self.invalidate();
        }
        changed_membership
    }
}
