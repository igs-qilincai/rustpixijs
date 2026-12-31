use std::cell::{Cell, OnceCell};

use slotmap::Key;

use crate::interface::NodeId;

/// How far from the end a child may be for being removed at once.
const MOVED_ENTRIES: usize = 64;

/// The children of a node, lowest first.
///
/// Removing one from the middle of a large list leaves a gap, so that removing many does not move the rest again
/// and again. The gaps are closed once per frame.
#[derive(Default)]
pub(super) struct Children {
    /// The null key marks a gap.
    entries: Vec<NodeId>,
    gaps: u32,
    /// How many of the gaps come before the first child.
    leading: u32,
    /// The entries without gaps, for those who ask between frames.
    dense: OnceCell<Vec<NodeId>>,
}

impl Children {
    pub fn len(&self) -> usize {
        self.entries.len() - self.gaps as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn as_slice(&self) -> &[NodeId] {
        if self.gaps == self.leading {
            return &self.entries[self.leading as usize..];
        }
        self.dense.get_or_init(|| {
            let entries = self.entries.iter().copied();
            entries.filter(|child| !child.is_null()).collect()
        })
    }

    /// The entries including gaps. The position of a child in here is what hints refer to.
    pub fn entries(&self) -> &[NodeId] {
        &self.entries
    }

    /// The position of a child among the entries. `hint` is where it was before.
    pub fn find(&self, child: NodeId, hint: &Cell<u32>) -> Option<usize> {
        let start = (hint.get() as usize).min(self.entries.len());
        let (before, after) = self.entries.split_at(start);
        let mut before = before.iter().rev();
        let mut after = after.iter();
        let mut distance = 0;
        loop {
            let (next, previous) = (after.next(), before.next());
            if next == Some(&child) {
                hint.set((start + distance) as u32);
                return Some(start + distance);
            }
            if previous == Some(&child) {
                hint.set((start - distance - 1) as u32);
                return Some(start - distance - 1);
            }
            if next.is_none() && previous.is_none() {
                return None;
            }
            distance += 1;
        }
    }

    /// The index of a child without counting gaps.
    pub fn dense_position(&self, position: usize) -> usize {
        if self.gaps == 0 {
            return position;
        }
        let before = self.entries[..position].iter();
        before.filter(|child| !child.is_null()).count()
    }

    /// Returns the position of the new child.
    pub fn push(&mut self, child: NodeId) -> u32 {
        self.dense.take();
        self.entries.push(child);
        self.entries.len() as u32 - 1
    }

    /// Without gaps, for everything that depends on positions.
    pub fn list(&mut self) -> &mut Vec<NodeId> {
        self.close_gaps();
        self.dense.take();
        &mut self.entries
    }

    /// Removes the entry at a position from [`Children::find`].
    pub fn remove(&mut self, position: usize) {
        self.dense.take();
        if self.entries.len() - position <= MOVED_ENTRIES {
            self.entries.remove(position);
        } else {
            self.entries[position] = NodeId::null();
            self.gaps += 1;
            if position == self.leading as usize {
                let entries = self.entries[position..].iter();
                self.leading += entries.take_while(|child| child.is_null()).count() as u32;
            }
        }
    }

    pub fn close_gaps(&mut self) {
        if self.gaps > 0 {
            self.entries.retain(|child| !child.is_null());
            (self.gaps, self.leading) = (0, 0);
            self.dense.take();
        }
    }

    pub const fn has_gaps(&self) -> bool {
        self.gaps > 0
    }
}
