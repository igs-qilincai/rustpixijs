//! What scene, views and renderers rely on.
//!
//! The tests only use the public interface and the methods of [`Scene`], so they also hold for a faster scene.
//! The views in `paper` are sketches of the real ones. They show that the interface is sufficient for them.

mod callbacks;
mod changes;
mod children;
mod misuse;
mod order;
mod paper;
mod random;
mod removal;
mod renderers;
mod shared;
mod sprites;
mod styles;
mod views;

use std::cell::RefCell;
use std::rc::Rc;

use super::testing::{DrawnElement, Recording, RecordingRenderer};
use super::{FrameInput, FrameReport, NodeId, NodeKind, RenderOptions, Renderer, View};
use crate::math::Matrix;
use crate::scene::Scene;

/// What happened, in order.
#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn add(&self, entry: impl Into<String>) {
        self.0.borrow_mut().push(entry.into());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

/// A scene with a root and a renderer.
struct Stage {
    scene: Scene,
    root: NodeId,
    renderer: RecordingRenderer,
    resolution: f32,
}

impl Stage {
    fn new() -> Self {
        let mut scene = Scene::new();
        let root = scene.create(NodeKind::Container);
        Self {
            scene,
            root,
            renderer: RecordingRenderer::new(),
            resolution: 1.0,
        }
    }

    fn add(&mut self, view: impl View) -> NodeId {
        self.add_to(self.root, view)
    }

    fn add_to(&mut self, parent: NodeId, view: impl View) -> NodeId {
        let node = self.scene.create_view(view);
        self.scene.add_child(parent, node).unwrap();
        node
    }

    fn container(&mut self) -> NodeId {
        let node = self.scene.create(NodeKind::Container);
        self.scene.add_child(self.root, node).unwrap();
        node
    }

    fn move_to(&mut self, node: NodeId, x: f32, y: f32) {
        let transform = Matrix::new(1.0, 0.0, 0.0, 1.0, x, y);
        self.scene.set_transform(node, transform).unwrap();
    }

    /// Updates without drawing.
    fn update(&mut self) -> FrameReport {
        self.scene.update(&FrameInput {
            root: self.root,
            resolution: self.resolution,
            delta_ms: 16.0,
        })
    }

    fn draw(&mut self) -> &Recording {
        let mut frame = self.scene.render_frame().unwrap();
        self.renderer
            .render(&mut frame, &RenderOptions::default())
            .unwrap();
        self.renderer.recording()
    }

    /// A frame in which nothing may go wrong. Returns whether instructions were rebuilt.
    fn frame(&mut self) -> bool {
        let report = self.update();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        self.draw();
        !report.rebuilt_groups.is_empty()
    }

    fn element(&self, node: NodeId, key: u64) -> &DrawnElement {
        let mut elements = self.renderer.recording().elements();
        elements
            .find(|element| element.node == node && element.key.0 == key)
            .unwrap()
    }
}
