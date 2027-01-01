//! What graphics look like in one scene, and how the renderer gets it.

use std::rc::Rc;

use super::build::{GraphicsGeometry, Source};
use super::context::WeakGraphicsContext;
use super::{DashLineShader, SmoothGraphics};
use crate::interface::{
    ElementColor, ElementDesc, ElementKey, GeometryRef, MaterialId, PipeId, TextureId,
};

/// What [`Graphics`](super::Graphics) and [`SmoothGraphics`] leave for the pipe [`Self::PIPE`] if they are not
/// batched, see [`BatchMode`](super::BatchMode).
///
/// The renderer keeps the vertices for as long as [`Self::context`] exists, and uploads them again after
/// [`Self::revision`] changed. All nodes that show the context can use the same copy.
#[derive(Debug)]
pub struct GraphicsDrawing {
    pub(super) context: WeakGraphicsContext,
    pub(super) is_smooth: bool,
    pub(super) geometry: Rc<GraphicsGeometry>,
    /// One for each run.
    pub(super) textures: Vec<Option<TextureId>>,
    pub(super) dash_line: Option<DashLineShader>,
}

impl GraphicsDrawing {
    pub const PIPE: PipeId = PipeId("graphics");

    /// Names what is drawn, together with [`Self::is_smooth`].
    pub const fn context(&self) -> &WeakGraphicsContext {
        &self.context
    }

    /// Whether the elements are for the materials of [`SmoothGraphics`].
    pub const fn is_smooth(&self) -> bool {
        self.is_smooth
    }

    /// Changes together with anything in the elements except the textures.
    pub fn revision(&self) -> u64 {
        self.geometry.revision
    }

    /// The texture of each element. Gradients have another one in every scene.
    pub fn textures(&self) -> &[Option<TextureId>] {
        &self.textures
    }

    /// Only there if the drawing is smooth.
    pub fn dash_line(&self) -> Option<&DashLineShader> {
        self.dash_line.as_ref().filter(|_| self.is_smooth)
    }

    pub fn vertex_count(&self) -> usize {
        self.geometry.vertex_count()
    }

    pub fn index_count(&self) -> usize {
        self.geometry.index_count()
    }

    /// Everything to draw, in order.
    pub fn elements(&self, add: impl FnMut(&ElementDesc<'_>)) {
        self.elements_with(None, add);
    }

    /// Lets `material` replace the one of all elements.
    pub(super) fn elements_with(
        &self,
        material: Option<MaterialId>,
        mut add: impl FnMut(&ElementDesc<'_>),
    ) {
        let geometry = &*self.geometry;
        for (index, (run, texture)) in geometry.runs().iter().zip(&self.textures).enumerate() {
            let mesh = GeometryRef::Mesh {
                positions: geometry.positions(&run.vertices),
                uvs: geometry.uvs(&run.vertices),
                indices: geometry.indices(&run.indices),
            };
            let usual = match (self.is_smooth, &run.source) {
                (false, _) => MaterialId::DEFAULT,
                (true, Source::Solid) => SmoothGraphics::MATERIAL,
                (true, _) => SmoothGraphics::TEXTURED_MATERIAL,
            };
            add(&ElementDesc {
                texture: *texture,
                color: match geometry.colors(run) {
                    Ok(color) => ElementColor::Uniform(color),
                    Err(colors) => ElementColor::PerVertex(colors),
                },
                material: material.unwrap_or(usual),
                extras: bytemuck::cast_slice(geometry.extras(run)),
                topology: run.topology,
                ..ElementDesc::new(ElementKey(index as u64), mesh)
            });
        }
    }
}
