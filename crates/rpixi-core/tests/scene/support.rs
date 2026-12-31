use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::testing::{Recording, RecordingRenderer};
use rpixi_core::interface::{
    ElementDesc, ElementKey, EmitContext, FrameInput, FrameReport, GeometryRef, Instruction,
    NodeId, NodeKind, NodeState, PrepareContext, RemoveContext, RenderGroupId, RenderOptions,
    Renderer, Structure, Texture, TextureDescriptor, UpdateContext, ValidateContext, View,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Scene;
use rpixi_core::shapes::Rectangle;

/// How often the methods of a [`Block`] ran.
#[derive(Debug, Default)]
pub struct Runs {
    pub prepare: Cell<u32>,
    pub bounds: Cell<u32>,
    pub validate: Cell<u32>,
    pub emit: Cell<u32>,
    pub update: Cell<u32>,
    pub removed: Cell<u32>,
}

fn count(runs: &Cell<u32>) {
    runs.set(runs.get() + 1);
}

/// Draws a rectangle. The counterpart of `DummyView` in the tests of PixiJS.
#[derive(Debug)]
pub struct Block {
    pub area: Rectangle,
    pub runs: Rc<Runs>,
}

impl Block {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            area: Rectangle::new(x, y, width, height),
            runs: Rc::default(),
        }
    }

    fn element(&self) -> ElementDesc<'static> {
        let geometry = GeometryRef::Quad {
            rect: self.area,
            uvs: [[0.0; 2]; 4],
        };
        ElementDesc::new(ElementKey(0), geometry)
    }
}

impl View for Block {
    fn prepare(&mut self, _ctx: &mut PrepareContext<'_>) {
        count(&self.runs.prepare);
    }

    fn bounds(&self) -> Bounds {
        count(&self.runs.bounds);
        let mut bounds = Bounds::default();
        if !self.area.is_empty() {
            bounds.add_rect(&self.area, None);
        }
        bounds
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        count(&self.runs.validate);
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        count(&self.runs.emit);
        ctx.element(&self.element());
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        count(&self.runs.update);
        ctx.element(&self.element());
    }

    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
        count(&self.runs.removed);
    }

    fn accepts_children(&self) -> bool {
        true
    }
}

/// A scene with shortcuts for building it and for looking into it.
#[derive(Default)]
pub struct World(Scene);

impl Deref for World {
    type Target = Scene;

    fn deref(&self) -> &Scene {
        &self.0
    }
}

impl DerefMut for World {
    fn deref_mut(&mut self) -> &mut Scene {
        &mut self.0
    }
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn container(&mut self) -> NodeId {
        self.create(NodeKind::Container)
    }

    pub fn containers<const N: usize>(&mut self) -> [NodeId; N] {
        [(); N].map(|()| self.container())
    }

    pub fn group(&mut self) -> NodeId {
        let node = self.container();
        self.set_render_group(node, true).unwrap();
        node
    }

    pub fn block(&mut self, x: f32, y: f32, width: f32, height: f32) -> NodeId {
        self.create_view(Block::new(x, y, width, height))
    }

    /// A block of the default size of `DummyView`.
    pub fn square(&mut self) -> NodeId {
        self.block(0.0, 0.0, 100.0, 100.0)
    }

    pub fn squares<const N: usize>(&mut self) -> [NodeId; N] {
        [(); N].map(|()| self.square())
    }

    pub fn runs(&self, node: NodeId) -> Rc<Runs> {
        self.view::<Block>(node).unwrap().runs.clone()
    }

    pub fn texture(&mut self, width: u32, height: u32) -> Texture {
        let descriptor = TextureDescriptor::new(width, height);
        self.textures.create_target(descriptor).unwrap().into()
    }

    pub fn add<const N: usize>(&mut self, parent: NodeId, children: [NodeId; N]) {
        for child in children {
            self.add_child(parent, child).unwrap();
        }
    }

    pub fn move_to(&mut self, node: NodeId, x: f32, y: f32) {
        self.set_position(node, (x, y)).unwrap();
    }

    /// The first child is the lowest one.
    pub fn index_of(&self, parent: NodeId, child: NodeId) -> usize {
        self.child_index(parent, child).unwrap()
    }

    pub fn frame(&mut self, root: NodeId) -> FrameReport {
        let report = self.frame_with_errors(root);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        report
    }

    pub fn frame_with_errors(&mut self, root: NodeId) -> FrameReport {
        self.update(&FrameInput {
            root,
            resolution: 1.0,
            delta_ms: 16.0,
        })
    }

    /// Whether the next frame writes any instructions from scratch.
    pub fn rebuilds(&mut self, root: NodeId) -> bool {
        !self.frame(root).rebuilt_groups.is_empty()
    }

    /// What the instructions say about a node with a view, and to which render group they belong.
    pub fn emitted(&self, node: NodeId) -> Option<(RenderGroupId, NodeState)> {
        self.render_groups().iter().find_map(|(id, group)| {
            let mut states = group.instructions.nodes().iter();
            let state = states.find(|state| state.node == node)?;
            Some((id, *state))
        })
    }

    pub fn state(&self, node: NodeId) -> NodeState {
        self.emitted(node).expect("the node is drawn").1
    }

    /// The render group in which a node is drawn.
    pub fn group_of(&self, node: NodeId) -> RenderGroupId {
        self.emitted(node).expect("the node is drawn").0
    }

    /// How many nodes with a view a render group draws itself.
    pub fn count_nodes(&self, owner: NodeId) -> usize {
        self.instructions(owner).nodes().len()
    }

    /// How many other render groups a render group draws.
    pub fn count_groups(&self, owner: NodeId) -> usize {
        let instructions = self.instructions(owner).instructions().iter();
        instructions
            .filter(|instruction| matches!(instruction, Instruction::Group(_)))
            .count()
    }

    /// Draws what the last frame left with a renderer that has not seen anything before.
    pub fn record(&mut self) -> Recording {
        let mut renderer = RecordingRenderer::new();
        self.draw(&mut renderer);
        renderer.recording().clone()
    }

    pub fn draw(&mut self, renderer: &mut RecordingRenderer) {
        if let Some(mut frame) = self.render_frame() {
            renderer
                .render(&mut frame, &RenderOptions::default())
                .unwrap();
        }
    }

    fn instructions(&self, owner: NodeId) -> &rpixi_core::interface::InstructionSet {
        let id = self.render_group(owner).unwrap();
        &self.render_groups().get(id).unwrap().instructions
    }

    /// Where the origin of a node was drawn in the last frame.
    pub fn drawn_at(&self, node: NodeId) -> [f32; 2] {
        let transform = self.drawn_transform(node).unwrap();
        [transform.tx, transform.ty]
    }
}

/// Numbers that are the same in every run.
pub struct Random(u64);

impl Random {
    pub const fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub const fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % limit as u64) as usize
    }

    pub const fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }

    pub const fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// Left, top, right and bottom. `None` is for nothing at all, where PixiJS returns bounds that are zero. Here they are
/// empty, and only their rectangle is zero.
#[track_caller]
pub fn assert_bounds(bounds: &Bounds, expected: impl Into<Option<[f32; 4]>>) {
    let Some(expected) = expected.into() else {
        assert!(bounds.is_empty(), "{bounds:?}");
        assert_eq!(bounds.rectangle(), Rectangle::EMPTY);
        return;
    };
    let actual = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
    assert_eq!(actual, expected);
}

#[track_caller]
pub fn assert_near(actual: impl Into<Point>, expected: impl Into<Point>) {
    let (actual, expected) = (actual.into(), expected.into());
    let distance = (actual.x - expected.x).hypot(actual.y - expected.y);
    assert!(distance < 1e-3, "{actual:?} is not {expected:?}");
}
