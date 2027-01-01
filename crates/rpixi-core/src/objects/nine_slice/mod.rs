// Ported from PixiJS v8.24.0 src/scene/sprite-nine-slice/{NineSliceSprite,NineSliceGeometry}.ts
// and src/scene/mesh-plane/PlaneGeometry.ts (MIT, see THIRD_PARTY_NOTICES.md).

use crate::bounds::Bounds;
use crate::interface::{
    ChangeNotifier, ElementDesc, ElementKey, EmitContext, GeometryRef, PrepareContext,
    RemoveContext, Structure, Texture, TextureBorders, TextureLibrary, TextureMatrix,
    UpdateContext, ValidateContext, View,
};
use crate::math::Point;
use crate::shapes::Rectangle;

#[cfg(test)]
mod tests;

/// A resizable panel. Corners retain their size until a pair of borders no longer fits.
/// The edges stretch along one axis and the centre stretches along both.
///
/// Add it with [`Scene::create_view`](crate::scene::Scene::create_view). Set the size here
/// to keep the borders, or scale the node to scale the whole panel.
#[derive(Debug)]
pub struct NineSliceSprite {
    /// Replacing this preserves the anchor, borders and displayed size.
    pub texture: Texture,
    pub width: f32,
    pub height: f32,
    pub anchor: Point,
    pub borders: TextureBorders,
    observed: Option<(Texture, ChangeNotifier)>,
    grid: Option<Grid>,
}

impl NineSliceSprite {
    /// Uses the texture's default anchor and borders, falling back to the top left and ten units.
    pub fn new(texture: impl Into<Texture>, width: f32, height: f32) -> Self {
        let texture = texture.into();
        Self {
            width,
            height,
            anchor: texture.default_anchor().unwrap_or_default(),
            borders: texture.default_borders().unwrap_or(TextureBorders {
                left: 10.0,
                right: 10.0,
                top: 10.0,
                bottom: 10.0,
            }),
            texture,
            observed: None,
            grid: None,
        }
    }

    /// Starts at the untrimmed logical size. Returns `None` if the source is gone.
    pub fn from_texture(texture: impl Into<Texture>, textures: &TextureLibrary) -> Option<Self> {
        let texture = texture.into();
        let orig = textures.layout(&texture)?.orig;
        Some(Self::new(texture, orig.width, orig.height))
    }

    pub fn set_size(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
    }

    pub fn trim(&self) -> Option<Rectangle> {
        self.texture.frame().trim
    }

    fn stop_observing(&mut self) {
        if let Some((texture, notifier)) = self.observed.take() {
            texture.stop_observing(&notifier);
        }
    }

    fn element(&self) -> Option<ElementDesc<'_>> {
        let grid = self.grid.as_ref()?;
        let geometry = GeometryRef::Mesh {
            positions: &grid.positions,
            uvs: &grid.uvs,
            indices: &INDICES,
        };
        Some(ElementDesc {
            texture: Some(self.texture.source()),
            ..ElementDesc::new(ElementKey(0), geometry)
        })
    }

    fn grid(&self, textures: &TextureLibrary) -> Option<Grid> {
        let layout = textures.layout(&self.texture)?;
        let orig = layout.orig;
        if orig.width <= 0.0 || orig.height <= 0.0 {
            return None;
        }
        let matrix = TextureMatrix::new(&self.texture, textures)?;
        let trim = layout
            .trim
            .unwrap_or(Rectangle::new(0.0, 0.0, orig.width, orig.height));
        let TextureBorders {
            left,
            top,
            right,
            bottom,
        } = self.borders;
        // Shrink all four borders together so the corners keep their aspect ratio.
        let fit = |size: f32, edges: f32| {
            if edges > 0.0 && size <= edges {
                size / edges
            } else {
                1.0
            }
        };
        let scale = fit(self.width, left + right).min(fit(self.height, top + bottom));
        let x = positions(self.width, self.anchor.x, left, right, scale);
        let y = positions(self.height, self.anchor.y, top, bottom, scale);
        let u = coordinates(orig.width, trim.x, trim.width, left, right);
        let v = coordinates(orig.height, trim.y, trim.height, top, bottom);
        let mut uvs = grid(u, v);
        // As in BatchableMesh, a full unrotated frame already uses source coordinates.
        if !matrix.is_simple {
            matrix.multiply_uvs(&mut uvs);
        }
        Some(Grid {
            positions: grid(x, y),
            uvs,
        })
    }
}

#[derive(Debug)]
struct Grid {
    positions: [[f32; 2]; 16],
    uvs: [[f32; 2]; 16],
}

fn positions(size: f32, anchor: f32, before: f32, after: f32, scale: f32) -> [f32; 4] {
    [0.0, before * scale, size - after * scale, size].map(|value| value - size * anchor)
}

fn coordinates(original: f32, start: f32, span: f32, before: f32, after: f32) -> [f32; 4] {
    let end = start + span;
    [start, start + before, end - after, end].map(|value| value / original)
}

fn grid(x: [f32; 4], y: [f32; 4]) -> [[f32; 2]; 16] {
    std::array::from_fn(|i| [x[i % 4], y[i / 4]])
}

// Keep triangles even when an interval in the source has zero width or height.
const INDICES: [u32; 54] = {
    let mut indices = [0; 54];
    let mut cell = 0;
    while cell < 9 {
        let i = cell + cell / 3;
        let corners = [i, i + 1, i + 4, i + 1, i + 5, i + 4];
        let mut k = 0;
        while k < 6 {
            indices[cell as usize * 6 + k] = corners[k];
            k += 1;
        }
        cell += 1;
    }
    indices
};

impl View for NineSliceSprite {
    fn default_label(&self) -> Option<&'static str> {
        Some("NineSliceSprite")
    }

    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        if let Some((observed, _)) = &self.observed
            && observed.same_as(&self.texture)
        {
            return;
        }
        self.stop_observing();
        let notifier = ctx.notifier();
        self.texture.observe(&notifier);
        self.observed = Some((self.texture.clone(), notifier));
    }

    fn bounds(&self) -> Bounds {
        let x = -self.anchor.x * self.width;
        let y = -self.anchor.y * self.height;
        Bounds::new(x, y, x + self.width, y + self.height)
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let was_drawn = self.grid.is_some();
        self.grid = self.grid(ctx.textures());
        if self.grid.is_some() == was_drawn {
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
