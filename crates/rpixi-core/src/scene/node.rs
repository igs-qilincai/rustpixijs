use std::cell::Cell;

use bitflags::bitflags;

use super::children::Children;
use super::layer::Layered;
use super::lifecycle::Listeners;
use super::masks::MaskUse;
use super::sprite_textures::SpriteTextureId;
use super::tree::Height;
use crate::bounds::Bounds;
use crate::interface::{
    BlendMode, Effects, EventMode, HitArea, NodeId, NodeKind, NodeSlot, OnRender, Placement,
    TextureId, ViewInputs,
};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct Flags: u32 {
        // What the application or the view of the parent says.
        const VISIBLE = 1;
        const RENDERABLE = 1 << 1;
        const CULLED = 1 << 2;
        const PLACED_HIDDEN = 1 << 3;
        const ROUND_PIXELS = 1 << 4;
        const SORTABLE = 1 << 5;
        const SORT_DIRTY = 1 << 6;

        // What a node is.
        const VIEW = 1 << 7;
        /// Has a space of its own.
        const OWNER = 1 << 8;
        const MASKED = 1 << 9;
        const IS_MASK = 1 << 10;
        const LAYERED = 1 << 11;
        const EFFECTS = 1 << 12;
        const PLACED = 1 << 13;
        const LISTENERS = 1 << 14;

        // How far the scene knows it.
        /// Its place in a space is known. The same goes for everything above it within the space.
        const ENTERED = 1 << 15;
        /// It was added below another node, so everything below it has to be looked at.
        const NEW = 1 << 16;
        /// Waits for its state to be computed again.
        const DIRTY = 1 << 17;
        /// It and everything above it within the space is shown.
        const SHOWN = 1 << 18;
        /// Its state is new, but not in the instructions yet.
        const MOVED = 1 << 19;
        const RESTRUCTURED = 1 << 20;
        /// Its instructions are also at other places than its own.
        const COPIED = 1 << 21;

        // What its view did.
        const PREPARED = 1 << 22;
        const VALIDATED = 1 << 23;
        const WRITTEN = 1 << 24;
        /// `removed` has something to release.
        const IN_USE = 1 << 25;
        const QUEUED = 1 << 26;
        /// Has read something that depends on the nodes around it.
        const READER = 1 << 27;

        /// Is part of bounds that someone remembers.
        const MEASURED = 1 << 28;
        /// Remembers its own local bounds.
        const HAS_BOUNDS = 1 << 29;
        /// Is in the list of nodes with callbacks.
        const CALLED = 1 << 30;
        /// The bounds of its sections or its render group have to be measured again.
        const REMEASURE = 1 << 31;

        /// Everything that is only known together with the nodes around it.
        const STATE = Self::ENTERED.bits()
            | Self::DIRTY.bits()
            | Self::SHOWN.bits()
            | Self::MOVED.bits()
            | Self::QUEUED.bits();
    }
}

/// How a node looks, apart from its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Paint {
    pub alpha: f32,
    pub tint: [u8; 3],
    /// `Inherit` only occurs in what a node has itself.
    pub blend: BlendMode,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            tint: [255; 3],
            blend: BlendMode::Inherit,
        }
    }
}

impl Paint {
    /// `self` is on the outside.
    pub fn with(&self, inner: &Self) -> Self {
        Self {
            alpha: self.alpha * inner.alpha,
            tint: multiply(self.tint, inner.tint),
            blend: inner.blend.or(self.blend),
        }
    }

    /// What a node has whose parent has `self`. As in PixiJS, alpha is limited at every step.
    pub fn inherited(&self, own: &Self) -> Self {
        let mut paint = self.with(own);
        paint.alpha = paint.alpha.clamp(0.0, 1.0);
        paint
    }
}

/// Multiplies like PixiJS, which drops the fraction.
pub(super) fn multiply(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    if a == [255; 3] {
        return b;
    }
    if b == [255; 3] {
        return a;
    }
    std::array::from_fn(|i| (u16::from(a[i]) * u16::from(b[i]) / 255) as u8)
}

/// Transform and paint of a node, relative to something around it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct State {
    pub transform: Matrix,
    pub paint: Paint,
}

impl State {
    /// What the content of a render group starts from, and a tree without a parent.
    pub const START: Self = Self {
        transform: Matrix::IDENTITY,
        paint: Paint {
            alpha: 1.0,
            tint: [255; 3],
            blend: BlendMode::Normal,
        },
    };

    /// `self` is on the outside.
    pub fn with(&self, inner: &Self) -> Self {
        Self {
            transform: product(&self.transform, &inner.transform),
            paint: self.paint.with(&inner.paint),
        }
    }

    /// What a node has whose parent has `self`.
    pub fn inherited(&self, own: &Self) -> Self {
        Self {
            transform: product(&self.transform, &own.transform),
            paint: self.paint.inherited(&own.paint),
        }
    }
}

pub(super) fn product(outer: &Matrix, inner: &Matrix) -> Matrix {
    let mut matrix = *outer;
    matrix.append(inner);
    matrix
}

/// What a transform is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Parts {
    pub position: Point,
    pub scale: Point,
    pub pivot: Point,
    pub skew: Point,
    pub origin: Point,
    pub rotation: f32,
}

/// Where the axes of a node point to, as sines and cosines. Only the rotation and the skew change them, and they take
/// longer than everything else about a transform.
#[derive(Clone, Copy)]
pub(super) struct Axes {
    pub sin_x: f64,
    pub cos_x: f64,
    pub sin_y: f64,
    pub cos_y: f64,
}

/// For nodes that do more than move.
pub(super) struct Pose {
    pub parts: Parts,
    /// Always those of `parts`.
    pub axes: Axes,
}

/// What the view of a node has read, for finding out when it has to run again.
#[derive(Default)]
pub(super) enum Inputs {
    #[default]
    None,
    /// `prepare` has only looked at one texture.
    Texture(TextureId),
    Sprite(SpriteInput),
    Many(Box<ManyInputs>),
}

/// What a sprite shows.
#[derive(Clone, Copy)]
pub(super) struct SpriteInput {
    pub texture: SpriteTextureId,
    /// Where it is among the sprites with this texture.
    pub position: u32,
}

#[derive(Default)]
pub(super) struct ManyInputs {
    pub prepare: ViewInputs,
    pub validate: ViewInputs,
    pub prepared_with: Values,
    pub validated_with: Values,
}

/// What a view may have read about the nodes around it.
#[derive(Clone, Copy)]
pub(super) struct Values {
    pub resolution: f32,
    pub world_transform: Matrix,
    pub alpha: f32,
    pub blend: BlendMode,
}

impl Values {
    /// Whether they are the same as others as far as they were read. Not a number equals itself here, otherwise views
    /// would run again and again.
    pub fn are_as(&self, other: &Self, read: &ViewInputs) -> bool {
        let same = |a: f32, b: f32| a.to_bits() == b.to_bits();
        let numbers = |matrix: &Matrix| {
            let Matrix { a, b, c, d, tx, ty } = *matrix;
            [a, b, c, d, tx, ty].map(f32::to_bits)
        };
        (!read.resolution || same(self.resolution, other.resolution))
            && (!read.world_transform
                || numbers(&self.world_transform) == numbers(&other.world_transform))
            && (!read.alpha || same(self.alpha, other.alpha))
            && (!read.blend || self.blend == other.blend)
    }
}

impl Default for Values {
    fn default() -> Self {
        Self {
            resolution: 1.0,
            world_transform: Matrix::IDENTITY,
            alpha: 1.0,
            blend: BlendMode::Normal,
        }
    }
}

/// The callback of a node. It is taken out while it runs.
#[derive(Default)]
pub(super) enum Callback {
    #[default]
    None,
    Set(OnRender),
    Running,
}

/// What only few nodes have.
#[derive(Default)]
pub(super) struct Extras {
    pub effects: Effects,
    /// The nodes that use this one as their mask.
    pub masked: Vec<NodeId>,
    /// Where it is among the users of its own mask.
    pub mask_position: u32,
    /// What its mask did in the last frame.
    pub mask_use: MaskUse,
    pub placement: Placement,
    pub on_render: Callback,
    pub listeners: Listeners,
    pub label: Option<Box<str>>,
    pub z_index: f32,
    pub bounds_area: Option<Rectangle>,
    pub cullable: bool,
    pub cull_area: Option<Rectangle>,
    pub skip_culling_children: bool,
    /// `None` as long as nobody has set it.
    pub event_mode: Option<EventMode>,
    pub hit_area: Option<HitArea>,
    pub ignores_children: bool,
    /// Whether it is among the nodes with filters that follow others.
    pub is_following: bool,
    pub layer: Option<Layered>,
    pub local_bounds: Bounds,
}

/// The first fields are those that a frame looks at for every node that changed.
#[repr(C)]
pub(super) struct Node {
    pub flags: Flags,
    /// The space that has its content.
    pub space: u32,
    pub parent: Option<NodeId>,
    /// Where it probably is among the children of its parent.
    pub index: Cell<u32>,
    /// Where it probably is in the instructions of its space.
    pub slot: Cell<Option<NodeSlot>>,
    /// Distance to the owner of the space.
    pub depth: u32,
    /// What is below it, through children, masks and layers, or more.
    pub height: Height,
    pub paint: Paint,
    /// From its own coordinates to those around it, without the placement by a view.
    pub local: Matrix,
    /// Relative to the space. Outdated while the node is hidden.
    pub state: State,

    pub children: Children,
    pub pose: Option<Box<Pose>>,
    pub extras: Option<Box<Extras>>,
    pub inputs: Inputs,
    pub kind: NodeKind,
}

impl Node {
    pub fn new(kind: NodeKind) -> Self {
        let mut flags = Flags::VISIBLE | Flags::RENDERABLE;
        flags.set(Flags::VIEW, kind.view().is_some());
        Self {
            flags,
            space: 0,
            parent: None,
            index: Cell::new(0),
            slot: Cell::new(None),
            depth: 0,
            height: Height::default(),
            paint: Paint::default(),
            local: Matrix::IDENTITY,
            state: State::default(),
            children: Children::default(),
            pose: None,
            extras: None,
            inputs: Inputs::None,
            kind,
        }
    }

    /// The lists of the old space do not count any more.
    pub fn change_space(&mut self, space: u32) {
        if self.space != space {
            self.space = space;
            self.flags.remove(Flags::MOVED | Flags::QUEUED);
        }
    }

    /// The layer it was attached to.
    pub fn layer(&self) -> Option<NodeId> {
        Some(self.extras.as_ref()?.layer.as_ref()?.layer)
    }

    pub const fn has(&self, flags: Flags) -> bool {
        self.flags.contains(flags)
    }

    /// Whether the node itself, its layer and the view around it want it to be drawn.
    pub const fn is_displayed(&self) -> bool {
        const RELEVANT: Flags = Flags::VISIBLE
            .union(Flags::RENDERABLE)
            .union(Flags::CULLED)
            .union(Flags::PLACED_HIDDEN);
        const DISPLAYED: Flags = Flags::VISIBLE.union(Flags::RENDERABLE);
        self.flags.intersection(RELEVANT).bits() == DISPLAYED.bits()
    }

    pub const fn is_layer(&self) -> bool {
        matches!(self.kind, NodeKind::RenderLayer(_))
    }

    /// Whether everything below the node or in it can be drawn. As in PixiJS, a layer that is hidden itself does not hide
    /// its nodes.
    pub const fn shows_content(&self) -> bool {
        self.is_displayed() || self.is_layer() && !self.has(Flags::PLACED_HIDDEN)
    }

    /// Whether it counts for bounds. As in PixiJS, nodes that are culled or not renderable do.
    pub const fn is_visible(&self) -> bool {
        self.has(Flags::VISIBLE) && !self.has(Flags::PLACED_HIDDEN)
    }

    pub fn extras_mut(&mut self) -> &mut Extras {
        self.extras.get_or_insert_default()
    }

    pub fn z_index(&self) -> f32 {
        self.extras.as_ref().map_or(0.0, |extras| extras.z_index)
    }

    /// `default` is that of the scene.
    pub fn event_mode(&self, default: EventMode) -> EventMode {
        let extras = self.extras.as_ref();
        extras
            .and_then(|extras| extras.event_mode)
            .unwrap_or(default)
    }

    pub fn effects(&self) -> Option<&Effects> {
        self.extras.as_ref().map(|extras| &extras.effects)
    }

    /// The nodes that use this one as their mask.
    pub fn masked(&self) -> &[NodeId] {
        self.extras.as_ref().map_or(&[], |extras| &extras.masked)
    }

    /// Including the placement by the view of the parent.
    pub fn placed_transform(&self) -> Matrix {
        match &self.extras {
            Some(extras) if self.has(Flags::PLACED) => {
                product(&extras.placement.transform, &self.local)
            }
            _ => self.local,
        }
    }

    /// Relative to the parent.
    pub fn placed_state(&self) -> State {
        let mut paint = self.paint;
        if self.has(Flags::PLACED)
            && let Some(extras) = &self.extras
        {
            paint.alpha *= extras.placement.alpha;
            paint.tint = multiply(paint.tint, extras.placement.tint);
        }
        State {
            transform: self.placed_transform(),
            paint,
        }
    }
}
