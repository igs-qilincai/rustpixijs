// Ported from PixiJS v8.24.0 src/scene/sprite-tiling/{TilingSprite,TilingSpritePipe,
// utils/setUvs,shader/TilingSpriteShader}.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Repeating textures on rectangular views.

use crate::bounds::Bounds;
use crate::interface::{
    ChangeNotifier, ElementDesc, ElementKey, EmitContext, GeometryRef, MaterialId, PrepareContext,
    RemoveContext, Structure, Texture, TextureLibrary, TextureMatrix, UpdateContext,
    ValidateContext, View, WrapMode,
};
use crate::math::Point;
use crate::shapes::Rectangle;

#[cfg(test)]
mod tests;

/// Repeats a frame of a texture atlas. Each vertex carries twelve floats, the first six of
/// the mapping matrix in (a, b, c, d, tx, ty) order, the two clamp offsets and the four edges.
pub const ATLAS_MATERIAL: MaterialId = MaterialId("tiling-sprite");

/// Repeats an image within a fixed area. Add it with [`Scene::create_view`](crate::scene::Scene::create_view).
///
/// A whole, unrotated frame switches its source sampler to repeat, including for other views
/// that share the source. A frame in an atlas wraps in the shader and leaves the sampler alone.
/// Each view computes its own `clamp_margin` and `clamp_offset`. Two views of the same
/// atlas frame can use different settings. PixiJS stores both settings on the shared texture.
#[derive(Debug)]
pub struct TilingSprite {
    texture: Option<Texture>,
    pub width: f32,
    pub height: f32,
    pub anchor: Point,
    /// Origin of the pattern in logical units of the sprite.
    pub tile_position: Point,
    pub tile_scale: Point,
    /// Rotation of the pattern in radians.
    pub tile_rotation: f32,
    /// Start the pattern at the anchor instead of the top left. As in PixiJS this applies
    /// to the whole-image path. The atlas shader always starts at the top left.
    pub apply_anchor_to_texture: bool,
    /// In source pixels, for atlas frames. `None` uses [`TextureMatrix::new`]'s default.
    pub clamp_margin: Option<f32>,
    /// Shifts the wrapping and clamping region of an atlas frame, in source pixels.
    pub clamp_offset: f32,
    observed: Option<(Texture, ChangeNotifier)>,
    quad: Option<Quad>,
}

impl Default for TilingSprite {
    /// A 1 by 1 area with no image.
    fn default() -> Self {
        Self {
            texture: None,
            width: 1.0,
            height: 1.0,
            anchor: Point::ZERO,
            tile_position: Point::ZERO,
            tile_scale: Point::splat(1.0),
            tile_rotation: 0.0,
            apply_anchor_to_texture: false,
            clamp_margin: None,
            clamp_offset: 0.0,
            observed: None,
            quad: None,
        }
    }
}

#[derive(Debug)]
struct Quad {
    uvs: [[f32; 2]; 4],
    atlas: Option<[[f32; 12]; 4]>,
}

impl TilingSprite {
    pub fn new(texture: impl Into<Texture>, width: f32, height: f32) -> Self {
        Self {
            texture: Some(texture.into()),
            width,
            height,
            ..Self::default()
        }
    }

    /// Starts at the untrimmed logical size. Returns `None` if the source is gone.
    pub fn from_texture(texture: impl Into<Texture>, textures: &TextureLibrary) -> Option<Self> {
        let texture = texture.into();
        let orig = textures.layout(&texture)?.orig;
        Some(Self::new(texture, orig.width, orig.height))
    }

    pub const fn texture(&self) -> Option<&Texture> {
        self.texture.as_ref()
    }

    /// Replacing the image preserves the size and anchor of the sprite.
    pub fn set_texture(&mut self, texture: impl Into<Texture>) {
        self.texture = Some(texture.into());
    }

    pub fn clear_texture(&mut self) {
        self.texture = None;
    }

    pub fn set_size(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
    }

    fn stop_observing(&mut self) {
        if let Some((texture, notifier)) = self.observed.take() {
            texture.stop_observing(&notifier);
        }
    }

    fn rect(&self) -> Rectangle {
        Rectangle::new(
            -self.anchor.x * self.width,
            -self.anchor.y * self.height,
            self.width,
            self.height,
        )
    }

    fn material(&self) -> Option<MaterialId> {
        self.quad.as_ref().map(|quad| {
            if quad.atlas.is_some() {
                ATLAS_MATERIAL
            } else {
                MaterialId::DEFAULT
            }
        })
    }

    fn element(&self) -> Option<ElementDesc<'_>> {
        let quad = self.quad.as_ref()?;
        let geometry = GeometryRef::Quad {
            rect: self.rect(),
            uvs: quad.uvs,
        };
        Some(ElementDesc {
            texture: Some(self.texture.as_ref()?.source()),
            material: self.material()?,
            extras: quad
                .atlas
                .as_ref()
                .map_or(&[], |data| bytemuck::bytes_of(data)),
            ..ElementDesc::new(ElementKey(0), geometry)
        })
    }

    fn quad(&self, textures: &mut TextureLibrary) -> Option<Quad> {
        let texture = self.texture.as_ref()?;
        let layout = textures.layout(texture)?;
        let mut matrix = TextureMatrix::new(texture, textures)?;
        let tile = if matrix.is_simple {
            layout.frame
        } else {
            layout.orig
        };
        let uvs = self.uvs(tile, matrix.is_simple)?;
        let atlas = if matrix.is_simple {
            let source = texture.source();
            let mut style = textures.get(source)?.descriptor().style;
            if style.wrap != [WrapMode::Repeat; 3] {
                style.wrap = [WrapMode::Repeat; 3];
                textures.set_style(source, style).ok()?;
            }
            None
        } else {
            if self.clamp_margin.is_some() || self.clamp_offset != 0.0 {
                matrix = TextureMatrix::with_clamp(
                    texture,
                    textures,
                    self.clamp_margin.unwrap_or(matrix.clamp_margin),
                    self.clamp_offset,
                )?;
            }
            let m = matrix.map_coord;
            let [u, v] = matrix.u_clamp_offset;
            let [left, top, right, bottom] = matrix.u_clamp_frame;
            Some(
                [[
                    m.a, m.b, m.c, m.d, m.tx, m.ty, u, v, left, top, right, bottom,
                ]; 4],
            )
        };
        Some(Quad { uvs, atlas })
    }

    /// Undo the pattern transform in local units before normalizing either axis. Rotating in
    /// normalized coordinates would shear a non-square sprite or texture.
    fn uvs(&self, tile: Rectangle, simple: bool) -> Option<[[f32; 2]; 4]> {
        let anchor = if simple && self.apply_anchor_to_texture {
            self.anchor
        } else {
            Point::ZERO
        };
        let (sin, cos) = f64::from(self.tile_rotation).sin_cos();
        let tw = f64::from(tile.width) * f64::from(self.tile_scale.x);
        let th = f64::from(tile.height) * f64::from(self.tile_scale.y);
        if tw == 0.0 || th == 0.0 || self.width == 0.0 || self.height == 0.0 {
            return None;
        }
        let map = |(u, v): (f64, f64)| {
            let x =
                (u - f64::from(anchor.x)) * f64::from(self.width) - f64::from(self.tile_position.x);
            let y = (v - f64::from(anchor.y)) * f64::from(self.height)
                - f64::from(self.tile_position.y);
            [
                ((cos * x + sin * y) / tw) as f32,
                ((cos * y - sin * x) / th) as f32,
            ]
        };
        let uvs = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(map);
        uvs.iter()
            .flatten()
            .all(|value| value.is_finite())
            .then_some(uvs)
    }
}

impl View for TilingSprite {
    fn default_label(&self) -> Option<&'static str> {
        Some("TilingSprite")
    }

    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        if let (Some((observed, _)), Some(texture)) = (&self.observed, &self.texture)
            && observed.same_as(texture)
        {
            return;
        }
        self.stop_observing();
        if let Some(texture) = &self.texture {
            let notifier = ctx.notifier();
            texture.observe(&notifier);
            self.observed = Some((texture.clone(), notifier));
        }
    }

    fn bounds(&self) -> Bounds {
        let rect = self.rect();
        Bounds::new(rect.left(), rect.top(), rect.right(), rect.bottom())
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let previous = self.material();
        self.quad = self.quad(ctx.textures());
        if self.material() == previous {
            Structure::Unchanged
        } else {
            Structure::Changed
        }
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        if let Some(element) = self.element() {
            ctx.element(&element);
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        if let Some(element) = self.element() {
            ctx.element(&element);
        }
    }

    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
        self.stop_observing();
    }
}
