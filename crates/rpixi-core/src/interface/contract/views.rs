use super::Log;
use crate::bounds::Bounds;
use crate::interface::{
    BlendMode, ElementColor, ElementDesc, ElementKey, EmitContext, GeometryRef, NodeId, Placement,
    PrepareContext, RemoveContext, SharedResource, Structure, TextureId, UpdateContext,
    ValidateContext, View,
};
use crate::math::{Matrix, Point};
use crate::shapes::Rectangle;

pub const UVS: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

/// One of the squares of a [`Puppet`], 10 units wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub key: u64,
    pub x: f32,
    pub texture: Option<TextureId>,
    pub color: [f32; 4],
    pub blend: BlendMode,
}

impl Part {
    pub const fn new(key: u64, x: f32) -> Self {
        Self {
            key,
            x,
            texture: None,
            color: [1.0; 4],
            blend: BlendMode::Inherit,
        }
    }

    fn desc(&self) -> ElementDesc<'static> {
        let geometry = GeometryRef::Quad {
            rect: Rectangle::new(self.x, 0.0, 10.0, 10.0),
            uvs: UVS,
        };
        ElementDesc {
            texture: self.texture,
            color: ElementColor::Uniform(self.color),
            blend: self.blend,
            ..ElementDesc::new(ElementKey(self.key), geometry)
        }
    }
}

/// Emits several elements with keys, inserts a child between them and masks some of it, as Spine will do.
#[derive(Default)]
pub struct Puppet {
    pub name: &'static str,
    pub log: Log,
    pub parts: Vec<Part>,
    /// Inserted after the first part, 5 units to the right.
    pub child: Option<NodeId>,
    /// Around everything after the first part, with the key 100.
    pub mask: Vec<Point>,
    /// Never reports a new structure.
    pub silent: bool,
    emitted: Option<PuppetStructure>,
}

/// Keys and blend modes, child, and whether there is no mask.
type PuppetStructure = (Vec<(u64, BlendMode)>, Option<NodeId>, bool);

impl Puppet {
    pub fn new(name: &'static str, log: &Log, parts: &[Part]) -> Self {
        Self {
            name,
            log: log.clone(),
            parts: parts.to_vec(),
            ..Self::default()
        }
    }

    fn log(&self, what: &str) {
        self.log.add(format!("{what} {}", self.name));
    }
}

const MASK: ElementKey = ElementKey(100);

impl View for Puppet {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.log("prepare");
        if let Some(child) = self.child {
            let placement = Placement {
                transform: Matrix::new(1.0, 0.0, 0.0, 1.0, 5.0, 0.0),
                ..Placement::default()
            };
            if let Err(error) = ctx.place_child(child, placement) {
                ctx.report(error);
            }
        }
    }

    fn bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        for part in &self.parts {
            bounds.add_frame(part.x, 0.0, part.x + 10.0, 10.0, None);
        }
        bounds
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        self.log("validate");
        let parts = self.parts.iter().map(|part| (part.key, part.blend));
        let structure = Some((parts.collect(), self.child, self.mask.is_empty()));
        if self.silent || self.emitted == structure {
            return Structure::Unchanged;
        }
        self.emitted = structure;
        Structure::Changed
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        self.log("emit");
        for (index, part) in self.parts.iter().enumerate() {
            if index == 1 && !self.mask.is_empty() {
                ctx.begin_polygon_mask(MASK, &self.mask);
            }
            ctx.element(&part.desc());
            if index == 0
                && let Some(child) = self.child
            {
                ctx.child(child);
            }
        }
        if self.parts.len() > 1 && !self.mask.is_empty() {
            ctx.end_section();
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        self.log("update");
        for part in &self.parts {
            ctx.element(&part.desc());
        }
        if self.parts.len() > 1 && !self.mask.is_empty() {
            ctx.polygon_mask(MASK, &self.mask);
        }
    }

    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
        self.log("removed");
        self.emitted = None;
    }

    fn accepts_children(&self) -> bool {
        true
    }
}

/// Draws its data with functions, and never says that its structure changed.
pub struct Sketch<T> {
    pub data: T,
    pub emit: fn(&T, &mut EmitContext<'_>),
    pub update: fn(&T, &mut UpdateContext<'_>),
}

impl<T: 'static> View for Sketch<T> {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        (self.emit)(&self.data, ctx);
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        (self.update)(&self.data, ctx);
    }

    fn accepts_children(&self) -> bool {
        true
    }
}

/// Places its children side by side, 10 units apart, and draws nothing itself.
pub struct Row {
    pub log: Log,
    pub tint: [u8; 3],
    pub alpha: f32,
    pub visible: bool,
}

impl Row {
    pub fn new(log: &Log) -> Self {
        Self {
            log: log.clone(),
            tint: [255; 3],
            alpha: 1.0,
            visible: true,
        }
    }
}

impl View for Row {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.log.add("prepare row");
        for (index, child) in ctx.children().iter().enumerate() {
            let placement = Placement {
                transform: Matrix::new(1.0, 0.0, 0.0, 1.0, index as f32 * 10.0, 0.0),
                tint: self.tint,
                alpha: self.alpha,
                visible: self.visible,
            };
            ctx.place_child(*child, placement).unwrap();
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}

    fn accepts_children(&self) -> bool {
        true
    }
}

/// A shared resource that says how wide things are.
pub struct Ruler {
    pub log: Log,
    pub width: f32,
    pub version: u64,
    /// Applied by the next `maintain`.
    pub next_width: Option<f32>,
}

impl Ruler {
    pub fn new(log: &Log, width: f32) -> Self {
        Self {
            log: log.clone(),
            width,
            version: 0,
            next_width: None,
        }
    }
}

impl SharedResource for Ruler {
    fn version(&self) -> u64 {
        self.version
    }

    fn maintain(&mut self, _ctx: &mut crate::interface::MaintainContext<'_>) {
        self.log.add("maintain");
        if let Some(width) = self.next_width.take() {
            self.width = width;
            self.version += 1;
        }
    }
}

/// A square that is as wide as the shared [`Ruler`] says.
pub struct Measured {
    pub name: &'static str,
    pub log: Log,
    width: f32,
}

impl Measured {
    pub fn new(name: &'static str, log: &Log) -> Self {
        Self {
            name,
            log: log.clone(),
            width: 0.0,
        }
    }

    fn desc(&self) -> ElementDesc<'static> {
        let rect = Rectangle::new(0.0, 0.0, self.width, 10.0);
        ElementDesc::new(ElementKey(0), GeometryRef::Quad { rect, uvs: UVS })
    }
}

impl View for Measured {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.log.add(format!("prepare {}", self.name));
        match ctx.resources().get_mut::<Ruler>() {
            Ok(ruler) => self.width = ruler.width,
            Err(error) => ctx.report(error),
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds::new(0.0, 0.0, self.width, 10.0)
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        self.log.add(format!("validate {}", self.name));
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        ctx.element(&self.desc());
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        self.log.add(format!("update {}", self.name));
        ctx.element(&self.desc());
    }
}
