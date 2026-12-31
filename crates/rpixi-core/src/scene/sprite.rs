// The size follows PixiJS v8.24.0 src/scene/sprite/Sprite.ts and src/utils/data/updateQuadBounds.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use crate::bounds::Bounds;
use crate::interface::{
    ChangeNotifier, ElementDesc, ElementKey, EmitContext, GeometryRef, PrepareContext,
    RemoveContext, Structure, Texture, TextureLayout, UpdateContext, ValidateContext, View,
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
    /// The untrimmed texture relative to the anchor. Empty without a texture.
    area: Rectangle,
    /// What is drawn of it.
    quad: Rectangle,
    uvs: [[f32; 2]; 4],
    /// The size that the application asked for, zero if it did not.
    wanted: Point,
    /// Whether the node has to be scaled for another texture.
    needs_fit: bool,
}

impl Sprite {
    /// The anchor is the default one of the texture.
    pub fn new(texture: impl Into<Texture>) -> Self {
        let texture = texture.into();
        Self {
            anchor: texture.default_anchor().unwrap_or_default(),
            texture: Some(texture),
            ..Self::default()
        }
    }

    /// The anchor stays. A width or height that was set with [`Scene::set_width`](super::Scene::set_width) or
    /// [`Scene::set_height`](super::Scene::set_height) stays as well, otherwise the scale does.
    pub fn set_texture(&mut self, texture: impl Into<Texture>) {
        let texture = texture.into();
        let current = self.texture.as_ref();
        if current.is_none_or(|current| !current.same_as(&texture)) {
            self.needs_fit = self.wanted != Point::ZERO;
            self.texture = Some(texture);
        }
    }

    pub const fn texture(&self) -> Option<&Texture> {
        self.texture.as_ref()
    }

    /// The point of the texture that lies at the position of the node, from 0 to 1.
    pub const fn set_anchor(&mut self, anchor: Point) {
        self.anchor = anchor;
    }

    pub const fn anchor(&self) -> Point {
        self.anchor
    }

    /// Where something is drawn, in local coordinates. In contrast to the other bounds, this leaves out what was
    /// trimmed from the texture. It is known after the first frame, or after asking the scene for bounds.
    pub fn visual_bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        if self.quad != Rectangle::EMPTY {
            bounds.add_rect(&self.quad, None);
        }
        bounds
    }

    /// Without a texture, it is the one of the empty texture of PixiJS.
    pub(super) const fn unscaled_size(&self) -> Point {
        if self.texture.is_none() {
            return Point::splat(1.0);
        }
        Point::new(self.area.width, self.area.height)
    }

    pub(super) const fn want_width(&mut self, width: f32) {
        self.wanted.x = width;
    }

    pub(super) const fn want_height(&mut self, height: f32) {
        self.wanted.y = height;
    }

    /// The size for which the node has to be scaled again.
    pub(super) const fn take_wanted_size(&mut self) -> Option<Point> {
        if !self.needs_fit {
            return None;
        }
        self.needs_fit = false;
        Some(self.wanted)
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

/// The untrimmed area of a texture around an anchor, and the part of it that is drawn.
fn quad(layout: &TextureLayout, anchor: Point) -> (Rectangle, Rectangle) {
    let Rectangle { width, height, .. } = layout.orig;
    let area = Rectangle::new(-anchor.x * width, -anchor.y * height, width, height);
    let quad = layout.trim.map_or(area, |trim| {
        Rectangle::new(area.x + trim.x, area.y + trim.y, trim.width, trim.height)
    });
    (area, quad)
}

impl View for Sprite {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        (self.area, self.quad) = (Rectangle::EMPTY, Rectangle::EMPTY);
        let Some(texture) = self.texture.clone() else {
            return;
        };
        self.observe(&texture, ctx);
        if let Some(layout) = ctx.textures().layout(&texture) {
            (self.area, self.quad) = quad(&layout, self.anchor);
            self.uvs = layout.uvs;
        }
    }

    fn bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        if self.area != Rectangle::EMPTY {
            bounds.add_rect(&self.area, None);
        }
        bounds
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
