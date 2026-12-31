//! A view that does everything a view can do, as told by a plan.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::bounds::Bounds;
use crate::interface::contract::views::{Ruler, UVS};
use crate::interface::{
    BlendMode, ElementColor, ElementDesc, ElementKey, EmitContext, GeometryRef, NodeId, Payload,
    PipeId, Placement, PrepareContext, RemoveContext, Structure, Texture, TextureId, UpdateContext,
    ValidateContext, View,
};
use crate::math::Point;
use crate::shapes::Rectangle;

/// What has another identity in every scene. The model and the plans only know the positions.
#[derive(Default)]
pub struct Ids {
    pub nodes: Vec<NodeId>,
    pub textures: Vec<TextureId>,
    pub images: Vec<Texture>,
}

pub type SharedIds = Rc<RefCell<Ids>>;

#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub key: u64,
    pub x: f32,
    pub texture: Option<usize>,
    /// Whether it is wider by the width of its texture.
    pub measured: bool,
    pub color: [f32; 4],
    pub blend: BlendMode,
    /// The extra data of a triangle, or `None` for a square.
    pub triangle: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Reads {
    pub ruler: bool,
    pub world_transform: bool,
    pub resolution: bool,
    pub alpha: bool,
    pub blend: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub pieces: Vec<Piece>,
    /// Inserted after the pieces, unless they are composited on their own.
    pub child: Option<usize>,
    /// Of that child.
    pub placement: Placement,
    /// Around everything.
    pub mask: Vec<Point>,
    pub custom: Option<u32>,
    pub reads: Reads,
}

/// What the scene has called.
#[derive(Debug, Default)]
pub struct Calls {
    pub prepare: Cell<u32>,
    pub validate: Cell<u32>,
    /// Whether `removed` is still to come.
    pub in_use: Cell<bool>,
}

/// Keys, blend modes and kinds of the pieces, the child, and whether there are a mask, a custom instruction and
/// an isolated section.
type Shape = (Vec<(u64, BlendMode, bool)>, Option<usize>, [bool; 3]);

pub struct Collage {
    pub plan: Plan,
    ids: SharedIds,
    calls: Rc<Calls>,
    widths: Vec<f32>,
    isolated: bool,
    /// Multiplied with red and green.
    shade: [f32; 2],
    shape: Option<Shape>,
}

const MASK: ElementKey = ElementKey(1000);
const CUSTOM: ElementKey = ElementKey(1001);

impl Collage {
    pub fn new(plan: Plan, ids: &SharedIds, calls: &Rc<Calls>) -> Self {
        Self {
            plan,
            ids: Rc::clone(ids),
            calls: Rc::clone(calls),
            widths: Vec::new(),
            isolated: false,
            shade: [1.0; 2],
            shape: None,
        }
    }

    fn child(&self) -> Option<NodeId> {
        let child = self.plan.child?;
        Some(self.ids.borrow().nodes[child])
    }

    fn draw(&self, mut draw: impl FnMut(&ElementDesc<'_>)) {
        for (piece, width) in self.plan.pieces.iter().zip(&self.widths) {
            let mut color = piece.color;
            color[0] *= self.shade[0];
            color[1] *= self.shade[1];
            let (left, right) = (piece.x, piece.x + width);
            let positions = [[left, 0.0], [right, 0.0], [right, 5.0]];
            let colors = [color, [0.5; 4], color];
            let number = piece.triangle.unwrap_or_default();
            let extras = [number; 12];
            let uvs = [[f32::from(number), 0.0], [1.0, 0.0], [1.0, 1.0]];
            let mut desc = ElementDesc {
                texture: piece.texture.map(|index| self.ids.borrow().textures[index]),
                color: ElementColor::Uniform(color),
                blend: piece.blend,
                ..ElementDesc::new(
                    ElementKey(piece.key),
                    GeometryRef::Quad {
                        rect: Rectangle::new(left, 0.0, *width, 7.0),
                        uvs: UVS,
                    },
                )
            };
            if piece.triangle.is_some() {
                desc.geometry = GeometryRef::Mesh {
                    positions: &positions,
                    uvs: &uvs,
                    indices: &[0, 1, 2],
                };
                desc.color = ElementColor::PerVertex(&colors);
                desc.extras = &extras;
            }
            draw(&desc);
        }
    }
}

impl View for Collage {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.calls.prepare.update(|count| count + 1);
        self.calls.in_use.set(true);
        let reads = self.plan.reads;
        let mut width = 10.0;
        if reads.ruler {
            width *= ctx.resources().get::<Ruler>().unwrap().width;
        }
        if reads.world_transform {
            width += ctx.world_transform().tx;
        }
        self.widths.clear();
        for piece in &self.plan.pieces {
            let texture = piece.texture.filter(|_| piece.measured);
            let texture = texture.map(|index| self.ids.borrow().textures[index]);
            let size = texture.and_then(|id| ctx.textures().size(id));
            self.widths.push(width + size.map_or(0.0, |size| size.x));
        }
        let child = self.child();
        for &other in ctx.children() {
            let placement = if Some(other) == child {
                self.plan.placement
            } else {
                Placement::default()
            };
            ctx.place_child(other, placement).unwrap();
        }
    }

    fn bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        self.draw(|desc| {
            for index in 0..desc.geometry.vertex_count() {
                let ([x, y], _) = desc.geometry.vertex(index).unwrap();
                bounds.add_frame(x, y, x, y, None);
            }
        });
        bounds
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        self.calls.validate.update(|count| count + 1);
        let reads = self.plan.reads;
        self.isolated = reads.alpha && ctx.alpha() < 1.0;
        self.shade = [1.0; 2];
        if reads.blend && ctx.blend() == BlendMode::Add {
            self.shade[0] = 0.5;
        }
        if reads.resolution {
            self.shade[1] = ctx.resolution();
        }
        let pieces = self.plan.pieces.iter();
        let shape = Some((
            pieces
                .map(|piece| (piece.key, piece.blend, piece.triangle.is_some()))
                .collect(),
            self.plan.child,
            [
                self.plan.mask.is_empty(),
                self.plan.custom.is_some(),
                self.isolated,
            ],
        ));
        if self.shape == shape {
            return Structure::Unchanged;
        }
        self.shape = shape;
        Structure::Changed
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        if self.isolated {
            ctx.begin_isolated(BlendMode::Inherit);
        }
        if !self.plan.mask.is_empty() {
            ctx.begin_polygon_mask(MASK, &self.plan.mask);
        }
        self.draw(|desc| ctx.element(desc));
        if let Some(data) = self.plan.custom {
            let payload = Payload::new(data);
            ctx.custom(CUSTOM, PipeId("pipe"), BlendMode::Inherit, payload);
        }
        if let Some(child) = self.child().filter(|_| !self.isolated) {
            ctx.child(child);
        }
        if !self.plan.mask.is_empty() {
            ctx.end_section();
        }
        if self.isolated {
            ctx.end_section();
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        self.draw(|desc| ctx.element(desc));
        if !self.plan.mask.is_empty() {
            ctx.polygon_mask(MASK, &self.plan.mask);
        }
        if let Some(data) = self.plan.custom {
            ctx.custom(CUSTOM, Payload::new(data));
        }
    }

    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
        assert!(self.calls.in_use.replace(false));
        self.shape = None;
    }

    fn accepts_children(&self) -> bool {
        true
    }
}
