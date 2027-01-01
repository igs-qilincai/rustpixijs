// The size follows PixiJS v8.24.0 src/scene/sprite/Sprite.ts and src/utils/data/updateQuadBounds.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use crate::bounds::Bounds;
use crate::interface::{
    ChangeNotifier, ElementDesc, ElementKey, EmitContext, GeometryRef, PrepareContext,
    RemoveContext, Structure, Texture, TextureFrame, TextureId, TextureLayout, TextureLibrary,
    UpdateContext, ValidateContext, View,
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
    /// Whether the scene has it on its list of those to be scaled.
    is_listed: bool,
}

impl Sprite {
    /// That of its only element.
    pub(super) const KEY: ElementKey = ElementKey(0);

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

    /// Draws nothing until there is another texture. The size is that of `Texture.EMPTY` in PixiJS, 1 by 1, and
    /// everything else is as for [`Sprite::set_texture`].
    pub fn clear_texture(&mut self) {
        if self.texture.take().is_some() {
            self.needs_fit = self.wanted != Point::ZERO;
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

    /// The size of the texture without what was trimmed from it.
    pub(super) fn unscaled_size(&self, textures: &TextureLibrary) -> Point {
        let Some(texture) = &self.texture else {
            return Point::new(EMPTY_TEXTURE.width, EMPTY_TEXTURE.height);
        };
        let TextureFrame { frame, orig, .. } = texture.frame();
        let size = match orig.or(frame) {
            Some(size) => Some(Point::new(size.width, size.height)),
            None => textures.size(texture.source()),
        };
        size.unwrap_or_else(|| {
            let size = remembered_size(texture, textures).unwrap_or_default();
            Point::new(size.width, size.height)
        })
    }

    pub(super) const fn want_width(&mut self, width: f32) {
        self.wanted.x = width;
    }

    pub(super) const fn want_height(&mut self, height: f32) {
        self.wanted.y = height;
    }

    /// Whether it may get another texture for which the node has to be scaled, and is not on the list yet. It is then.
    pub(super) fn put_on_list(&mut self) -> bool {
        self.wanted != Point::ZERO && !std::mem::replace(&mut self.is_listed, true)
    }

    /// The scale for the size that the application asked for, if the texture is another one since then.
    pub(super) fn fitting_scale(&self, scale: Point, textures: &TextureLibrary) -> Option<Point> {
        if !self.needs_fit {
            return None;
        }
        let size = self.unscaled_size(textures);
        let fit = |wanted: f32, size: f32, scale: f32| {
            if wanted.abs() > 0.0 {
                scale_for(wanted, size, scale)
            } else {
                scale
            }
        };
        Some(Point::new(
            fit(self.wanted.x, size.x, scale.x),
            fit(self.wanted.y, size.y, scale.y),
        ))
    }

    /// The node was scaled.
    pub(super) const fn take_off_list(&mut self) {
        self.is_listed = false;
        self.needs_fit = false;
    }

    /// What it draws. Empty without a texture, so that a texture can be set later without a new structure.
    #[inline]
    pub(super) fn drawn_quad(&self) -> (Option<TextureId>, Rectangle, [[f32; 2]; 4]) {
        let rect = if self.has_source {
            self.quad
        } else {
            Rectangle::EMPTY
        };
        let texture = self.texture.as_ref().map(Texture::source);
        (texture, rect, self.uvs)
    }

    fn element(&self) -> ElementDesc<'static> {
        let (texture, rect, uvs) = self.drawn_quad();
        ElementDesc {
            texture,
            ..ElementDesc::new(Self::KEY, GeometryRef::Quad { rect, uvs })
        }
    }

    /// Finds out where to draw what. `layout` is that of the texture, if there is one and its source is not gone.
    pub(super) fn arrange(&mut self, layout: Option<&TextureLayout>, textures: &TextureLibrary) {
        self.has_source = layout.is_some();
        (self.area, self.quad) = if let Some(layout) = layout {
            self.uvs = layout.uvs;
            quad(&layout.orig, layout.trim, self.anchor)
        } else if let Some(texture) = &self.texture {
            let trim = texture.frame().trim;
            remembered_size(texture, textures)
                .map_or_else(Default::default, |orig| quad(&orig, trim, self.anchor))
        } else {
            quad(&EMPTY_TEXTURE, None, self.anchor)
        };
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

/// The scale that makes something as large as wanted, with the sign of the present one.
pub(super) fn scale_for(wanted: f32, size: f32, scale: f32) -> f32 {
    let sign = if scale == 0.0 { 1.0 } else { scale.signum() };
    if size == 0.0 {
        sign
    } else {
        wanted / size * sign
    }
}

/// What is known of the size of a texture whose source is gone. As in PixiJS, it stays the same.
// Updates of sprites would get several percent slower if this was a part of the functions that need it.
#[cold]
#[inline(never)]
fn remembered_size(texture: &Texture, textures: &TextureLibrary) -> Option<Rectangle> {
    let TextureFrame { frame, orig, .. } = texture.frame();
    let whole = || {
        let size = textures.last_size(texture.source())?;
        Some(Rectangle::new(0.0, 0.0, size.x, size.y))
    };
    orig.or(frame).or_else(whole)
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
    /// Only for sprites inside of other views. The scene does the same for its own ones, but observes textures that
    /// several of them show only once.
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let mut layout = None;
        if let Some(texture) = self.texture.clone() {
            self.observe(&texture, ctx);
            layout = ctx.textures().layout(&texture);
        }
        self.arrange(layout.as_ref(), ctx.textures());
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

    fn default_label(&self) -> Option<&'static str> {
        Some("Sprite")
    }
}
