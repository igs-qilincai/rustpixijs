use crate::bounds::Bounds;
use crate::interface::{
    ChangeNotifier, ElementDesc, ElementKey, EmitContext, GeometryRef, PrepareContext,
    RemoveContext, Structure, Texture, UpdateContext, ValidateContext, View,
};
use crate::math::Point;
use crate::shapes::Rectangle;

/// Draws a texture.
#[derive(Debug, Default)]
pub struct Sprite {
    texture: Option<Texture>,
    anchor: Point,
    /// The texture that is being observed.
    observed: Option<(Texture, ChangeNotifier)>,
    bounds: Bounds,
    quad: Rectangle,
    uvs: [[f32; 2]; 4],
}

impl Sprite {
    pub fn new(texture: impl Into<Texture>) -> Self {
        let texture = texture.into();
        Self {
            anchor: texture.default_anchor().unwrap_or_default(),
            texture: Some(texture),
            ..Self::default()
        }
    }

    pub fn set_texture(&mut self, texture: impl Into<Texture>) {
        self.texture = Some(texture.into());
    }

    /// The point of the texture that lies at the position of the node, from 0 to 1.
    pub const fn set_anchor(&mut self, anchor: Point) {
        self.anchor = anchor;
    }

    /// Empty without a texture, so that a texture can be set later without a new structure.
    fn element(&self) -> ElementDesc<'static> {
        let geometry = GeometryRef::Quad {
            rect: self.quad,
            uvs: self.uvs,
        };
        ElementDesc {
            texture: self.texture.as_ref().map(Texture::source),
            ..ElementDesc::new(ElementKey(0), geometry)
        }
    }

    fn observe(&mut self, texture: &Texture, ctx: &PrepareContext<'_>) {
        if let Some((observed, _)) = &self.observed
            && observed.same_as(texture)
        {
            return;
        }
        self.stop_observing();
        let notifier = ctx.notifier();
        texture.observe(&notifier);
        self.observed = Some((texture.clone(), notifier));
    }

    fn stop_observing(&mut self) {
        if let Some((texture, notifier)) = self.observed.take() {
            texture.stop_observing(&notifier);
        }
    }
}

impl View for Sprite {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.bounds = Bounds::default();
        self.quad = Rectangle::EMPTY;
        let Some(texture) = self.texture.clone() else {
            return;
        };
        self.observe(&texture, ctx);
        if let Some(layout) = ctx.textures().layout(&texture) {
            let left = -self.anchor.x * layout.orig.width;
            let top = -self.anchor.y * layout.orig.height;
            let size = Rectangle::new(left, top, layout.orig.width, layout.orig.height);
            self.bounds.add_rect(&size, None);
            self.quad = layout.trim.map_or(size, |trim| {
                Rectangle::new(left + trim.x, top + trim.y, trim.width, trim.height)
            });
            self.uvs = layout.uvs;
        }
    }

    fn bounds(&self) -> Bounds {
        self.bounds.clone()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        ctx.element(&self.element());
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        ctx.element(&self.element());
    }

    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
        self.stop_observing();
    }
}
