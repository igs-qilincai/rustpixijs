//! What the renderer keeps for the scenes it draws. Two of them can use the same ids for different things.

use std::ops::{Deref, DerefMut};
use std::rc::Weak;

use rpixi_core::interface::ContentId;

struct Owner {
    id: ContentId,
    /// Ends with the owner.
    alive: Weak<ContentId>,
}

/// Data about each of several owners, such as texture libraries. Dereferences to that of the selected one, so nobody has
/// to look for the owner every time.
pub(crate) struct PerOwner<T> {
    selected: T,
    /// `None` until something is selected.
    owner: Option<Owner>,
    others: Vec<(Owner, T)>,
}

impl<T: Default> Default for PerOwner<T> {
    fn default() -> Self {
        Self {
            selected: T::default(),
            owner: None,
            others: Vec::new(),
        }
    }
}

impl<T> Deref for PerOwner<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.selected
    }
}

impl<T> DerefMut for PerOwner<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.selected
    }
}

impl<T: Default> PerOwner<T> {
    /// Turns to the data of an owner, which is empty at first. Returns whether that was another one before.
    pub fn select(&mut self, id: ContentId, watch: impl FnOnce() -> Weak<ContentId>) -> bool {
        if self.owner.as_ref().is_some_and(|owner| owner.id == id) {
            return false;
        }
        let known = self.others.iter().position(|(owner, _)| owner.id == id);
        let (owner, data) = match known {
            Some(position) => self.others.swap_remove(position),
            None => (Owner { id, alive: watch() }, T::default()),
        };
        let data = std::mem::replace(&mut self.selected, data);
        if let Some(owner) = self.owner.replace(owner) {
            self.others.push((owner, data));
        }
        true
    }

    /// Removes the data of owners that are gone. That of the selected one stays until another is selected.
    pub fn orphans(&mut self) -> impl Iterator<Item = T> {
        self.others
            .extract_if(.., |(owner, _)| owner.alive.strong_count() == 0)
            .map(|(_, data)| data)
    }

    /// Between frames even the last scene or texture library can be gone.
    pub fn abandoned(&mut self) -> impl Iterator<Item = T> {
        let selected = self
            .owner
            .as_ref()
            .is_some_and(|owner| owner.alive.strong_count() == 0)
            .then(|| {
                self.owner = None;
                std::mem::take(&mut self.selected)
            });
        selected.into_iter().chain(self.orphans())
    }

    /// The data of all owners.
    pub fn all(&mut self) -> impl Iterator<Item = &mut T> {
        let others = self.others.iter_mut().map(|(_, data)| data);
        std::iter::once(&mut self.selected).chain(others)
    }
}

#[cfg(test)]
mod tests {
    use rpixi_core::interface::RenderGroups;

    use super::*;

    #[test]
    fn owners_keep_their_data_until_they_are_gone() {
        let mut data = PerOwner::<Vec<u8>>::default();
        let (first, second) = (RenderGroups::default(), RenderGroups::default());
        let select = |data: &mut PerOwner<Vec<u8>>, owner: &RenderGroups| {
            data.select(owner.id(), || owner.watch())
        };
        assert!(select(&mut data, &first));
        data.push(1);
        select(&mut data, &second);
        assert!(data.is_empty());
        data.push(2);
        assert!(select(&mut data, &first));
        assert!(!select(&mut data, &first));
        assert_eq!(*data, [1]);
        assert_eq!(data.all().map(|data| data[0]).sum::<u8>(), 3);

        assert_eq!(data.orphans().count(), 0);
        drop(first);
        assert_eq!(data.orphans().count(), 0);
        select(&mut data, &second);
        assert!(data.orphans().eq([vec![1]]));
        assert_eq!((data.all().count(), &**data), (1, &[2][..]));
        drop(second);
        assert!(data.abandoned().eq([vec![2]]));
        assert!(data.abandoned().next().is_none());
    }
}
