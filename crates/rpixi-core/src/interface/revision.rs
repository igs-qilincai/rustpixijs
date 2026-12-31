use std::sync::atomic::{AtomicU64, Ordering};

/// A moment in the history of some data. Later changes have greater revisions, across all data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(u64);

impl Revision {
    /// A revision greater than all before. They are unique in the whole process, so data that was
    /// replaced can never be mistaken for the data a reader has already seen.
    pub fn next() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

/// What a reader has to do to catch up with data it has seen before.
#[derive(Debug, PartialEq, Eq)]
pub enum Pending<'a, T> {
    Nothing,
    /// Only these parts changed, in this order.
    Parts(&'a [(Revision, T)]),
    Everything,
}

/// Remembers recent partial changes for any number of readers, each of which only keeps the last
/// [`Revision`] it has seen.
#[derive(Clone, Debug)]
pub(crate) struct ChangeLog<T> {
    /// The revision before the first part.
    base: Revision,
    parts: Vec<(Revision, T)>,
}

/// A reader that is further behind than this many parts reads everything.
const KEPT_PARTS: usize = 64;

impl<T> ChangeLog<T> {
    pub fn new() -> Self {
        Self {
            base: Revision::next(),
            parts: Vec::new(),
        }
    }

    pub fn everything_changed(&mut self) {
        self.parts.clear();
        self.base = Revision::next();
    }

    pub fn part_changed(&mut self, part: T) {
        if self.parts.len() >= 2 * KEPT_PARTS {
            for (revision, _) in self.parts.drain(..KEPT_PARTS) {
                self.base = revision;
            }
        }
        self.parts.push((Revision::next(), part));
    }

    pub fn revision(&self) -> Revision {
        self.parts
            .last()
            .map_or(self.base, |(revision, _)| *revision)
    }

    pub fn since(&self, seen: Option<Revision>) -> Pending<'_, T> {
        // A revision that this log never had belongs to other data under the same id.
        let first = match seen {
            Some(seen) if seen == self.base => 0,
            Some(seen) => match self.parts.binary_search_by_key(&seen, |(part, _)| *part) {
                Ok(index) => index + 1,
                Err(_) => return Pending::Everything,
            },
            None => return Pending::Everything,
        };
        match &self.parts[first..] {
            [] => Pending::Nothing,
            parts => Pending::Parts(parts),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn every_reader_catches_up_on_its_own() {
        let mut log = ChangeLog::new();
        assert_eq!(log.since(None), Pending::Everything);
        let first = log.revision();
        assert_eq!(log.since(Some(first)), Pending::Nothing);

        log.part_changed('a');
        let second = log.revision();
        log.part_changed('b');
        let parts = |seen| match log.since(Some(seen)) {
            Pending::Parts(parts) => parts.iter().map(|(_, part)| *part).collect(),
            _ => String::new(),
        };
        assert_eq!(parts(first), "ab");
        assert_eq!(parts(second), "b");
        assert_eq!(log.since(Some(log.revision())), Pending::Nothing);

        log.everything_changed();
        assert_eq!(log.since(Some(second)), Pending::Everything);
    }

    #[test]
    fn revisions_of_other_data_are_recognized() {
        let mut log = ChangeLog::new();
        log.part_changed('a');
        let other = ChangeLog::<char>::new().revision();
        assert_eq!(log.since(Some(other)), Pending::Everything);
        log.part_changed('b');
        assert_eq!(log.since(Some(other)), Pending::Everything);
    }

    #[test]
    fn a_reader_that_is_far_behind_reads_everything() {
        let mut log = ChangeLog::new();
        let start = log.revision();
        for part in 0..2 * KEPT_PARTS {
            log.part_changed(part);
        }
        assert!(matches!(log.since(Some(start)), Pending::Parts(_)));
        let recent = log.revision();
        log.part_changed(0);
        assert_eq!(log.since(Some(start)), Pending::Everything);
        assert!(matches!(log.since(Some(recent)), Pending::Parts([(_, 0)])));
    }
}
