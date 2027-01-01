use std::cell::RefCell;
use std::ops::Range;
use std::rc::{Rc, Weak};

use super::revision::ChangeLog;
use super::{ChangeNotifier, Observers, Pending, Revision};

/// Identifies shared content, so that a renderer can find what it made from it. Never used twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentId(Revision);

impl ContentId {
    pub(super) fn next() -> Self {
        Self(Revision::next())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BufferUsage {
    Vertex,
    Index,
    Uniform,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BufferError {
    #[error("bytes {start} to {end} are outside of the buffer with {length} bytes")]
    Range {
        start: usize,
        end: usize,
        length: usize,
    },
    #[error("the buffer is being read")]
    InUse,
}

#[derive(Debug)]
struct Content {
    data: Vec<u8>,
    log: ChangeLog<Range<usize>>,
}

#[derive(Debug)]
struct Inner {
    id: ContentId,
    usage: BufferUsage,
    content: RefCell<Content>,
    observers: Observers,
}

/// Bytes for the GPU. Clones share them.
///
/// Like textures, buffers are uploaded when they are first drawn, and only the changed part later.
#[derive(Clone, Debug)]
pub struct Buffer(Rc<Inner>);

/// Tells whether a [`Buffer`] still exists, without keeping it.
#[derive(Clone, Debug)]
pub struct WeakBuffer(Weak<Inner>);

impl WeakBuffer {
    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }
}

impl Buffer {
    pub fn new(usage: BufferUsage, data: Vec<u8>) -> Self {
        Self(Rc::new(Inner {
            id: ContentId::next(),
            usage,
            content: RefCell::new(Content {
                data,
                log: ChangeLog::new(),
            }),
            observers: Observers::default(),
        }))
    }

    pub fn id(&self) -> ContentId {
        self.0.id
    }

    pub fn usage(&self) -> BufferUsage {
        self.0.usage
    }

    pub fn downgrade(&self) -> WeakBuffer {
        WeakBuffer(Rc::downgrade(&self.0))
    }

    /// Lends the bytes. The buffer cannot be changed in the meantime.
    pub fn read<R>(&self, read: impl FnOnce(&[u8]) -> R) -> R {
        read(&self.0.content.borrow().data)
    }

    /// Check every buffer of a multi-buffer edit before changing any of them.
    /// Valid until control returns to user code.
    pub(crate) fn is_in_use(&self) -> bool {
        self.0.content.try_borrow_mut().is_err()
    }

    /// Overwrites a part of the bytes.
    pub fn write(&self, offset: usize, bytes: &[u8]) -> Result<(), BufferError> {
        let range = offset..offset.saturating_add(bytes.len());
        self.change(|content| {
            let length = content.data.len();
            let Some(target) = content.data.get_mut(range.clone()) else {
                return Err(BufferError::Range {
                    start: range.start,
                    end: range.end,
                    length,
                });
            };
            target.copy_from_slice(bytes);
            content.log.part_changed(range);
            Ok(())
        })
    }

    /// Replaces all bytes. Their number may change.
    pub fn replace(&self, data: Vec<u8>) -> Result<(), BufferError> {
        self.change(|content| {
            content.data = data;
            content.log.everything_changed();
            Ok(())
        })
    }

    fn change(
        &self,
        change: impl FnOnce(&mut Content) -> Result<(), BufferError>,
    ) -> Result<(), BufferError> {
        let content = self.0.content.try_borrow_mut();
        change(&mut *content.map_err(|_| BufferError::InUse)?)?;
        self.0.observers.notify();
        Ok(())
    }

    pub fn revision(&self) -> Revision {
        self.0.content.borrow().log.revision()
    }

    /// Lends all bytes, together with what a renderer that has uploaded `seen` still has to upload.
    pub fn pending<R>(
        &self,
        seen: Option<Revision>,
        read: impl FnOnce(&[u8], Pending<'_, Range<usize>>) -> R,
    ) -> R {
        let content = self.0.content.borrow();
        read(&content.data, content.log.since(seen))
    }

    pub fn observe(&self, notifier: &ChangeNotifier) {
        self.0.observers.subscribe(notifier);
    }

    pub fn stop_observing(&self, notifier: &ChangeNotifier) {
        self.0.observers.unsubscribe(notifier);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn renderers_upload_only_what_changed() {
        let buffer = Buffer::new(BufferUsage::Vertex, vec![0; 8]);
        let shared = buffer.clone();
        let seen = buffer.revision();
        shared.write(2, &[1, 2]).unwrap();
        buffer.pending(Some(seen), |bytes, pending| {
            assert_eq!(bytes, [0, 0, 1, 2, 0, 0, 0, 0]);
            assert!(matches!(pending, Pending::Parts([(_, range)]) if *range == (2..4)));
        });
        shared.replace(vec![9]).unwrap();
        let everything = |_: &[u8], pending: Pending<'_, _>| pending == Pending::Everything;
        assert!(buffer.pending(Some(seen), everything));
    }

    #[test]
    fn impossible_changes_are_errors() {
        let buffer = Buffer::new(BufferUsage::Index, vec![0; 4]);
        for offset in [3, usize::MAX] {
            assert!(matches!(
                buffer.write(offset, &[1, 2]),
                Err(BufferError::Range { length: 4, .. })
            ));
        }
        buffer.read(|_| {
            assert_eq!(buffer.write(0, &[1]), Err(BufferError::InUse));
            assert_eq!(buffer.replace(Vec::new()), Err(BufferError::InUse));
        });
        assert!(buffer.read(|bytes| bytes == [0; 4]));

        let weak = buffer.downgrade();
        assert!(weak.is_alive());
        drop(buffer);
        assert!(!weak.is_alive());
    }
}
