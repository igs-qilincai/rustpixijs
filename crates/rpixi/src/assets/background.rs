// Ported from PixiJS v8.24.0 src/assets/BackgroundLoader.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::state::Shared;
use super::{LoadOptions, ResolvedAsset};

/// Files to load one after the other while nothing else is being loaded.
pub(super) struct Background {
    waiting: RefCell<Vec<Rc<ResolvedAsset>>>,
    is_active: Cell<bool>,
    is_loading: Cell<bool>,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            waiting: RefCell::default(),
            is_active: Cell::new(true),
            is_loading: Cell::new(false),
        }
    }
}

impl Background {
    /// Forgets the files. Whatever task was running has to be dropped as well.
    pub fn reset(&self) {
        self.waiting.take();
        self.is_active.set(true);
        self.is_loading.set(false);
    }
}

impl Shared {
    pub(super) fn load_later(self: &Rc<Self>, assets: impl IntoIterator<Item = Rc<ResolvedAsset>>) {
        self.background.waiting.borrow_mut().extend(assets);
        self.continue_background();
    }

    pub(super) fn set_background_active(self: &Rc<Self>, is_active: bool) {
        if self.background.is_active.replace(is_active) != is_active {
            self.continue_background();
        }
    }

    fn next_in_background(&self) -> Option<Rc<ResolvedAsset>> {
        if !self.background.is_active.get() {
            return None;
        }
        // The last one first, as in PixiJS.
        self.background.waiting.borrow_mut().pop()
    }

    fn continue_background(self: &Rc<Self>) {
        if self.background.is_loading.get() {
            return;
        }
        let Some(first) = self.next_in_background() else {
            return;
        };
        self.background.is_loading.set(true);
        let shared = self.clone();
        self.tasks.spawn(async move {
            let mut next = Some(first);
            while let Some(asset) = next {
                let loading = shared.load_files(None, vec![asset], LoadOptions::default());
                if let Err(error) = loading.await {
                    log::warn!("[BackgroundLoader] {error}");
                }
                next = shared.next_in_background();
            }
            shared.background.is_loading.set(false);
            Ok(())
        });
    }
}
