//! Callbacks that an application keeps for its own events.

use super::{Context, Services};

pub(super) struct Listeners<F: ?Sized> {
    /// In the order of their ids, which start at 1. The callback is missing while it runs.
    list: Vec<(u64, Option<Box<F>>)>,
    last_id: u64,
}

impl<F: ?Sized> Default for Listeners<F> {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            last_id: 0,
        }
    }
}

impl<F: ?Sized> Listeners<F> {
    pub fn add(&mut self, callback: Box<F>) -> u64 {
        self.last_id += 1;
        self.list.push((self.last_id, Some(callback)));
        self.last_id
    }

    /// Returns whether there was such a listener.
    pub fn remove(&mut self, id: u64) -> bool {
        let count = self.list.len();
        self.list.retain(|(other, _)| *other != id);
        self.list.len() < count
    }

    /// The first one after `last` that is not running.
    fn take_next(&mut self, last: u64, until: u64) -> Option<(u64, Box<F>)> {
        self.list.iter_mut().find_map(|(id, callback)| {
            let is_next = *id > last && *id <= until;
            Some((*id, callback.take_if(|_| is_next)?))
        })
    }

    fn put_back(&mut self, id: u64, callback: Box<F>) {
        if let Some((_, place)) = self.list.iter_mut().find(|(other, _)| *other == id) {
            *place = Some(callback);
        }
    }
}

impl Context<'_> {
    /// Calls all callbacks that are there now. They can add and remove others and cause the same event again.
    pub(super) fn call_listeners<F: ?Sized>(
        &mut self,
        listeners: impl Fn(&mut Services) -> &mut Listeners<F>,
        call: impl Fn(&mut F, &mut Self),
    ) {
        let until = listeners(self.app).last_id;
        let mut last = 0;
        while !self.app.has_ended
            && let Some((id, mut callback)) = listeners(self.app).take_next(last, until)
        {
            last = id;
            call(&mut callback, self);
            listeners(self.app).put_back(id, callback);
        }
    }
}
