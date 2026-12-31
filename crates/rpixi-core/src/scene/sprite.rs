// The size follows PixiJS v8.24.0 src/scene/sprite/Sprite.ts and src/utils/data/updateQuadBounds.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use crate::bounds::Bounds;
use crate::interface::{
    ChangeNotifier, ElementDesc, ElementKey, EmitContext, GeometryRef, PrepareContext,
    RemoveContext, Structure, Texture, TextureFrame, UpdateContext, ValidateContext, View,
};
use crate::math::Point;
use crate::shapes::Rectangle;

/// The size of `Texture.EMPTY` in PixiJS, which sprites have there until they get a texture.
const EMPTY_TEXTURE: Rectangle = Rectangle::new(0.0, 0.0, 1.0, 1.0);

/// Draws a texture. Without one, it draws nothing, but it is 1 by 1 large as in PixiJS.
#[derive(Debug, Default)]
pub struct Sprite {
    texture: Option<Texture>,
    anchor: Point,
    /// The texture that is being observed.
    observed: Option<(Texture, ChangeNotifier)>,
    /// The untrimmed texture relative to the anchor.
    area: Rectangle,
    /// The part of it that is not transparent.
    quad: Rectangle,
    /// Whether there is something to draw.
    has_source: bool,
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

    /// Where the texture is, in local coordinates. In contrast to the other bounds, this leaves out what was trimmed
    /// from it. It is known after the first frame, or after asking the scene for bounds.
    pub fn visual_bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        if self.quad != Rectangle::EMPTY {
            bounds.add_rect(&self.quad, None);
        }
        bounds
    }

    pub(super) const fn unscaled_size(&self) -> Point {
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
            rect: if self.has_source {
                self.quad
            } else {
                Rectangle::EMPTY
            },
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

/// The untrimmed area of a texture around an anchor, and the part of it that is not transparent.
fn quad(orig: &Rectangle, trim: Option<Rectangle>, anchor: Point) -> (Rectangle, Rectangle) {
    let Rectangle { width, height, .. } = *orig;
    let area = Rectangle::new(-anchor.x * width, -anchor.y * height, width, height);
    let quad = trim.map_or(area, |trim| {
        Rectangle::new(area.x + trim.x, area.y + trim.y, trim.width, trim.height)
    });
    (area, quad)
}

impl View for Sprite {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.has_source = false;
        let Some(texture) = self.texture.clone() else {
            (self.area, self.quad) = quad(&EMPTY_TEXTURE, None, self.anchor);
            return;
        };
        self.observe(&texture, ctx);
        if let Some(layout) = ctx.textures().layout(&texture) {
            (self.area, self.quad) = quad(&layout.orig, layout.trim, self.anchor);
            self.uvs = layout.uvs;
            self.has_source = true;
            return;
        }
        // As in PixiJS, the size outlives the source. That of a whole source is not known any more.
        let TextureFrame {
            frame, orig, trim, ..
        } = texture.frame();
        (self.area, self.quad) = orig
            .or(frame)
            .map_or_else(Default::default, |orig| quad(&orig, trim, self.anchor));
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
