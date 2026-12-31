use super::{FrameError, NodeId, RenderFrame, RenderGroupId, RenderGroups, TextureLibrary};
use crate::scene::Scene;

/// What the application says about a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInput {
    /// The node to draw with everything below it.
    pub root: NodeId,
    /// Pixels per logical unit of the target.
    pub resolution: f32,
    /// Time since the last frame, for `onRender`.
    pub delta_ms: f32,
}

/// Expensive work that views did. Everyone who does such work counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Shapes that were divided into triangles.
    pub triangulations: u32,
    /// Glyph images that were made.
    pub glyph_rasterizations: u32,
}

/// What happened during a frame before anything was drawn.
#[derive(Debug, Default)]
pub struct FrameReport {
    pub errors: Vec<FrameError>,
    pub counters: Counters,
    /// Render groups whose instructions were written from scratch.
    pub rebuilt_groups: Vec<RenderGroupId>,
    /// Views that changed their part of the instructions in place.
    pub updated_views: Vec<NodeId>,
    /// Something changed too late for this frame, so another one should follow even if nothing else happens.
    pub needs_frame: bool,
}

impl FrameReport {
    /// Adds the errors, the counters and `needs_frame` of an earlier update that nobody has looked at. The groups and
    /// views stay those of this one.
    pub fn include_earlier(&mut self, mut earlier: Self) {
        earlier.errors.append(&mut self.errors);
        self.errors = earlier.errors;
        let (counters, more) = (&mut self.counters, earlier.counters);
        counters.triangulations = counters.triangulations.saturating_add(more.triangulations);
        counters.glyph_rasterizations = counters
            .glyph_rasterizations
            .saturating_add(more.glyph_rasterizations);
        self.needs_frame |= earlier.needs_frame;
    }
}

/// Instructions of nodes that are not shown yet, for [`Renderer::upload`](super::Renderer::upload).
pub struct Preload {
    /// Counters and errors of the views.
    pub report: FrameReport,
    pub(crate) groups: RenderGroups,
    pub(crate) root: RenderGroupId,
    pub(crate) resolution: f32,
}

impl Preload {
    /// What to upload. `textures` is the library of the scene.
    pub const fn frame<'a>(&'a self, textures: &'a mut TextureLibrary) -> RenderFrame<'a> {
        RenderFrame {
            root: self.root,
            groups: &self.groups,
            textures,
            resolution: self.resolution,
            counters: self.report.counters,
        }
    }
}

/// What an `onRender` callback is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnRenderContext {
    pub node: NodeId,
    /// Time since the last frame. The place to advance animations.
    pub delta_ms: f32,
    pub resolution: f32,
}

/// Runs once per frame before anything else, for every node in the scene that has one, visible or not. It may
/// change the scene in any way, including its own node.
///
/// A node that gets its first callback during this phase runs it from the next frame on.
pub type OnRender = Box<dyn FnMut(&mut Scene, &OnRenderContext)>;

#[cfg(test)]
mod tests {
    use super::super::{FrameErrorKind, SceneError};
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn earlier_reports_come_first_and_counters_add_up() {
        let error = |index| FrameError {
            node: None,
            kind: FrameErrorKind::Scene(SceneError::Index { index, count: 0 }),
        };
        let report = |index, triangulations, glyph_rasterizations| FrameReport {
            errors: vec![error(index)],
            counters: Counters {
                triangulations,
                glyph_rasterizations,
            },
            rebuilt_groups: Vec::new(),
            updated_views: vec![NodeId::default(); index],
            needs_frame: false,
        };
        let earlier = FrameReport {
            needs_frame: true,
            ..report(1, 2, u32::MAX)
        };
        let mut both = report(3, 4, 5);
        both.include_earlier(earlier);
        let errors: Vec<_> = both.errors.iter().map(ToString::to_string).collect();
        assert_eq!(errors, [error(1).to_string(), error(3).to_string()]);
        assert_eq!(both.counters.triangulations, 6);
        assert_eq!(both.counters.glyph_rasterizations, u32::MAX);
        assert!(both.needs_frame && both.updated_views.len() == 3);
    }
}
