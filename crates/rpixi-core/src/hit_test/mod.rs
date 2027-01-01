//! Hit testing of scene nodes.
//!
//! Ported from PixiJS v8.24.0 src/events/EventBoundary.ts (MIT, see THIRD_PARTY_NOTICES.md).

use crate::interface::{EventMode, NodeId, SceneError};
use crate::math::{Matrix, Point};
use crate::scene::Scene;

#[cfg(test)]
mod tests;

/// What a pointer hits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    /// The interactive node that gets the event. If something else is hit, it is the closest interactive node above.
    pub target: Option<NodeId>,
    /// All interactive nodes that can be reached, hit or not, for events that everyone gets. Children come before
    /// their parents, and those on top before those below them. Only from [`Scene::hit_test_all`].
    pub interactive: Vec<NodeId>,
    /// Whether one of the nodes that were looked at is [`EventMode::Dynamic`], so that the test has to be repeated
    /// while the pointer rests.
    pub has_dynamic: bool,
}

/// What was found below a node or at the node itself.
#[derive(Clone, Copy)]
enum Found {
    /// Something that is not interactive. The closest interactive node above gets the event.
    Waiting,
    Target(NodeId),
}

/// A node whose children are being tested.
struct Level {
    node: NodeId,
    mode: EventMode,
    transform: Matrix,
    /// Children before this index are still to be tested.
    children: usize,
    /// Nothing at or below the node can be hit any more, but there may be interactive nodes.
    is_ignored: bool,
    /// The point is outside of the hit area or the mask.
    is_pruned: bool,
    /// Something below it waits for an interactive node.
    has_waiting: bool,
}

impl Scene {
    /// Finds the interactive node at a point, which is in the coordinates around `root`.
    ///
    /// Everything counts at its present place, whether there was a frame since it changed or not. As in PixiJS,
    /// render layers make no difference, and of a mask only the node itself counts, but not its children.
    pub fn hit_test(&mut self, root: NodeId, point: Point) -> Result<Hit, SceneError> {
        let mut tester = HitTester::default();
        Search::run(self, root, point, Extent::First, &mut tester)?;
        Ok(tester.hit)
    }

    /// Like [`Scene::hit_test`], and collects all interactive nodes. This is what PixiJS does when a pointer moves.
    ///
    /// It goes on behind nodes that are not interactive themselves as long as no interactive one was found.
    pub fn hit_test_all(&mut self, root: NodeId, point: Point) -> Result<Hit, SceneError> {
        let mut tester = HitTester::default();
        tester.test_all(self, root, point)?;
        Ok(tester.hit)
    }
}

/// Keeps its memory from one hit test to the next, for those that follow every movement of a pointer.
#[derive(Default)]
pub struct HitTester {
    hit: Hit,
    levels: Vec<Level>,
    is_complete: bool,
}

impl HitTester {
    /// Like [`Scene::hit_test_all`].
    pub fn test_all(
        &mut self,
        scene: &mut Scene,
        root: NodeId,
        point: Point,
    ) -> Result<&mut Hit, SceneError> {
        self.test(scene, root, point, Extent::All)
    }

    /// Finds the same target as [`HitTester::test_all`], and ends there. Leaves [`Hit::interactive`] empty.
    pub fn test_target(
        &mut self,
        scene: &mut Scene,
        root: NodeId,
        point: Point,
    ) -> Result<&mut Hit, SceneError> {
        self.test(scene, root, point, Extent::Target)
    }

    fn test(
        &mut self,
        scene: &mut Scene,
        root: NodeId,
        point: Point,
        extent: Extent,
    ) -> Result<&mut Hit, SceneError> {
        let mut interactive = std::mem::take(&mut self.hit.interactive);
        interactive.clear();
        self.hit = Hit {
            interactive,
            ..Hit::default()
        };
        Search::run(scene, root, point, extent, self)?;
        Ok(&mut self.hit)
    }

    /// Whether the last test has looked at all nodes, so that [`Hit::has_dynamic`] holds for them all.
    pub const fn is_complete(&self) -> bool {
        self.is_complete
    }

    /// Gives back the memory of a list that was taken out of the result.
    pub fn reuse(&mut self, interactive: Vec<NodeId>) {
        if interactive.capacity() > self.hit.interactive.capacity() {
            self.hit.interactive = interactive;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Extent {
    /// Ends when something was found.
    First,
    /// Ends when something interactive was found.
    Target,
    All,
}

struct Search<'a> {
    scene: &'a mut Scene,
    root: NodeId,
    point: Point,
    extent: Extent,
    is_complete: bool,
    hit: &'a mut Hit,
    /// The nodes around the present one, from the outside to the inside.
    levels: &'a mut Vec<Level>,
}

impl<'a> Search<'a> {
    fn run(
        scene: &'a mut Scene,
        root: NodeId,
        point: Point,
        extent: Extent,
        tester: &'a mut HitTester,
    ) -> Result<(), SceneError> {
        if !scene.contains(root) {
            return Err(SceneError::UnknownNode(root));
        }
        scene.start_query();
        // The view around the root has no say.
        let transform = scene.transform(root);
        let mode = scene.event_mode(root);
        let mut search = Self {
            scene,
            root,
            point,
            extent,
            is_complete: true,
            hit: &mut tester.hit,
            levels: &mut tester.levels,
        };
        search.levels.clear();
        let mut found = search.begin(root, mode, transform, false);
        while !search.levels.is_empty() {
            found = search.step(found);
        }
        if let Some(Found::Target(target)) = found {
            search.hit.target.get_or_insert(target);
        }
        tester.is_complete = search.is_complete;
        Ok(())
    }

    /// Goes on in the last level. `found` is the result of its last child.
    fn step(&mut self, found: Option<Found>) -> Option<Found> {
        let level = self.levels.last_mut()?;
        if let Some(mut found) = found {
            if matches!(found, Found::Waiting) && self.scene.is_interactive(level.node) {
                found = Found::Target(level.node);
            }
            if self.extent == Extent::First {
                // Nothing that is further below matters.
                self.is_complete = false;
                self.levels.pop();
                return Some(found);
            }
            match found {
                Found::Target(target) => self.hit.target = self.hit.target.or(Some(target)),
                Found::Waiting => level.has_waiting = true,
            }
            if self.extent == Extent::Target && self.hit.target.is_some() {
                self.is_complete = false;
                self.levels.clear();
                return None;
            }
        }
        while level.children > 0 {
            level.children -= 1;
            let Some(&child) = self.scene.children(level.node).get(level.children) else {
                continue;
            };
            let Some(candidate) = self.scene.candidate(child) else {
                continue;
            };
            let mode = if level.mode.is_interactive() {
                level.mode
            } else {
                candidate.event_mode()
            };
            // Most nodes of a scene are neither interactive nor have children.
            if !candidate.can_be_hit(mode) {
                continue;
            }
            let is_ignored = level.is_ignored || level.is_pruned;
            let has_children =
                candidate.interactive_children() && !self.scene.children(child).is_empty();
            if !has_children && is_ignored | self.hit.target.is_some() {
                self.hit.has_dynamic |= is_dynamic([mode, candidate.event_mode()]);
                if self.extent == Extent::All && candidate.event_mode().is_interactive() {
                    self.hit.interactive.push(child);
                }
                continue;
            }
            let mut transform = level.transform;
            transform.append(&candidate.transform());
            if has_children || candidate.needs_prepare() || self.scene.mask(child).is_some() {
                return self.begin(child, mode, transform, is_ignored);
            }

            // The same for most of the others, in one go.
            let is_interactive = candidate.event_mode().is_interactive();
            if self.extent == Extent::All && is_interactive {
                self.hit.interactive.push(child);
            }
            if !mode.is_interactive() {
                continue;
            }
            let point = transform.apply_inverse(self.point);
            let is_hit = match candidate.hit_area() {
                Some(area) => area.contains(point),
                None => candidate
                    .view()
                    .is_some_and(|view| view.contains_point(point)),
            };
            let is_pruned =
                self.extent == Extent::First && !is_hit && candidate.hit_area().is_some();
            self.hit.has_dynamic |= !is_pruned && is_dynamic([mode, candidate.event_mode()]);
            if is_hit {
                return Some(if is_interactive {
                    Found::Target(child)
                } else {
                    Found::Waiting
                });
            }
        }
        let level = self.levels.pop()?;
        self.end(&level)
    }

    /// Tests a node, or opens a level if it has children.
    fn begin(
        &mut self,
        node: NodeId,
        mode: EventMode,
        transform: Matrix,
        is_ignored: bool,
    ) -> Option<Found> {
        let candidate = self.scene.candidate(node)?;
        if !candidate.can_be_hit(mode) {
            return None;
        }
        let is_dynamic = is_dynamic([mode, candidate.event_mode()]);
        // Only while a pointer moves, PixiJS also looks at nodes whose hit area or mask excludes it.
        self.hit.has_dynamic |= is_dynamic && self.extent != Extent::First;
        if candidate.needs_prepare() {
            self.scene.prepare_in_query(node, Some(self.root));
        }
        let is_ignored = is_ignored || self.hit.target.is_some();
        let is_pruned = !is_ignored && self.is_pruned(node, &transform);
        if is_pruned && self.extent == Extent::First {
            return None;
        }
        self.hit.has_dynamic |= is_dynamic;
        let has_children = self.scene.interactive_children(node);
        let level = Level {
            node,
            mode,
            transform,
            children: if has_children {
                self.scene.children(node).len()
            } else {
                0
            },
            is_ignored,
            is_pruned,
            has_waiting: false,
        };
        if level.children == 0 {
            return self.end(&level);
        }
        self.levels.push(level);
        None
    }

    /// Tests the node itself, after its children.
    fn end(&mut self, level: &Level) -> Option<Found> {
        let is_interactive = self.scene.is_interactive(level.node);
        if self.extent != Extent::First {
            if is_interactive && self.extent == Extent::All {
                self.hit.interactive.push(level.node);
            }
            if level.is_ignored || self.hit.target.is_some() {
                return None;
            }
            if level.has_waiting {
                return Some(Found::Waiting);
            }
        }
        if !level.mode.is_interactive()
            || level.is_pruned
            || !self.is_hit(level.node, &level.transform)
        {
            return None;
        }
        Some(if is_interactive {
            Found::Target(level.node)
        } else {
            Found::Waiting
        })
    }

    /// Whether the hit area or the mask of a node excludes the point.
    fn is_pruned(&mut self, node: NodeId, transform: &Matrix) -> bool {
        if let Some(area) = self.scene.hit_area(node)
            && !area.contains(transform.apply_inverse(self.point))
        {
            return true;
        }
        let mask = self.scene.mask(node).map(|mask| mask.node);
        let Some(mask) = mask.filter(|mask| self.scene.contains(*mask)) else {
            return false;
        };
        self.scene.prepare_in_query(mask, Some(self.root));
        let transform = self.scene.mask_transform(node, mask, self.root);
        !self.is_hit(mask, &transform)
    }

    /// Whether the node itself is hit. Only for nodes that were not pruned, so a hit area was tested before. As in
    /// PixiJS, that of a mask is not tested at all.
    fn is_hit(&self, node: NodeId, transform: &Matrix) -> bool {
        let Some(candidate) = self.scene.candidate(node) else {
            return false;
        };
        candidate.hit_area().is_some()
            || candidate
                .view()
                .is_some_and(|view| view.contains_point(transform.apply_inverse(self.point)))
    }
}

/// Whether a node may move by itself, with its own mode and the one that it inherits.
fn is_dynamic(modes: [EventMode; 2]) -> bool {
    modes.contains(&EventMode::Dynamic)
}
