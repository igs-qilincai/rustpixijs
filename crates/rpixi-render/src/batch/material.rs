//! The vertex formats and shaders that the batcher knows.

use std::collections::HashMap;
use std::rc::Rc;

use rpixi_core::interface::{
    BatchMaterial, BatchPlacement, ElementColor, ElementRef, GeometryRef, MaterialId, VertexFormat,
    VertexLayout,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;

use super::pipeline::TEXTURE_CLASSES;
use crate::gpu::Gpu;
use crate::registry::Extensions;
use crate::shader::{USE_OF_SLOT, default_batch_shader};

/// The 24 bytes of the default batcher of PixiJS.
///
/// Ported from PixiJS v8.24.0 src/rendering/batcher/shared/DefaultBatcher.ts (MIT, see THIRD_PARTY_NOTICES.md).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Vertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// Not premultiplied. The shader does it, because here the product would be rounded to 8 bits.
    pub color: [u8; 4],
    pub round_pixels: u16,
    pub slot: u16,
}

struct DefaultMaterial;

impl BatchMaterial for DefaultMaterial {
    fn id(&self) -> MaterialId {
        MaterialId::DEFAULT
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
                VertexFormat::Uint16x2,
            ],
        }
    }

    fn wgsl(&self, max_textures: usize) -> String {
        default_batch_shader(max_textures)
    }

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
        pack_default(element, placement, out);
    }
}

/// Cuts off the fraction, like PixiJS.
fn color_bytes(color: [f32; 4], tint: [u8; 3], alpha: f32) -> [u8; 4] {
    let [red, green, blue, own_alpha] = color;
    [
        (red * f32::from(tint[0])) as u8,
        (green * f32::from(tint[1])) as u8,
        (blue * f32::from(tint[2])) as u8,
        (own_alpha * alpha * 255.0) as u8,
    ]
}

#[inline(always)]
pub(super) fn pack_default(element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
    let Ok(vertices) = bytemuck::try_cast_slice_mut::<_, Vertex>(out) else {
        // Buffers are aligned, unless a caller passes something else.
        return;
    };
    let node = element.node;
    let Matrix { a, b, c, d, tx, ty } = node.transform;
    let vertex = |[x, y]: [f32; 2], uv, color| Vertex {
        position: [a * x + c * y + tx, b * x + d * y + ty],
        uv,
        color,
        round_pixels: placement.round_pixels.into(),
        slot: placement.texture_slot,
    };
    let bytes = |color| color_bytes(color, node.tint, placement.alpha);
    match (&element.geometry, &element.color) {
        (GeometryRef::Quad { rect, uvs }, ElementColor::Uniform(color)) => {
            let color = bytes(*color);
            let (left, top) = (rect.x, rect.y);
            let (right, bottom) = (left + rect.width, top + rect.height);
            if let [first, second, third, fourth] = vertices {
                *first = vertex([left, top], uvs[0], color);
                *second = vertex([right, top], uvs[1], color);
                *third = vertex([right, bottom], uvs[2], color);
                *fourth = vertex([left, bottom], uvs[3], color);
            }
        }
        (GeometryRef::Mesh { positions, uvs, .. }, ElementColor::Uniform(color)) => {
            let color = bytes(*color);
            for ((out, position), uv) in vertices.iter_mut().zip(*positions).zip(*uvs) {
                *out = vertex(*position, *uv, color);
            }
        }
        (geometry, color) => {
            for (index, out) in vertices.iter_mut().enumerate() {
                if let Some((position, uv)) = geometry.vertex(index) {
                    *out = vertex(position, uv, bytes(color.at(index)));
                }
            }
        }
    }
}

/// The vertices of an image that is no element, in the order of a quad. `uv` is its right bottom corner.
pub(super) fn image_vertices(
    rect: &Rectangle,
    uv: [f32; 2],
    transform: &Matrix,
    (tint, alpha): ([u8; 3], f32),
    slot: u16,
) -> [Vertex; 4] {
    let Matrix { a, b, c, d, tx, ty } = *transform;
    let color = color_bytes([1.0; 4], tint, alpha);
    [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(right, bottom)| {
        let (x, y) = (rect.x + rect.width * right, rect.y + rect.height * bottom);
        Vertex {
            position: [a * x + c * y + tx, b * x + d * y + ty],
            uv: [uv[0] * right, uv[1] * bottom],
            color,
            round_pixels: 0,
            slot,
        }
    })
}

/// A material with what was derived from it.
pub(super) struct Loaded {
    pub material: Rc<dyn BatchMaterial>,
    pub is_default: bool,
    pub stride: usize,
    pub extra_stride: usize,
    attributes: Vec<wgpu::VertexAttribute>,
    /// For each of [`TEXTURE_CLASSES`], for one sample per pixel and for more.
    modules: [[Option<wgpu::ShaderModule>; 2]; TEXTURE_CLASSES.len()],
}

impl Loaded {
    fn new(material: Rc<dyn BatchMaterial>, is_default: bool) -> Result<Self, String> {
        let layout = material.layout();
        let stride = layout.stride();
        if stride == 0 || !stride.is_multiple_of(4) || layout.attributes.len() > 16 {
            return Err(format!(
                "{} attributes with {stride} bytes per vertex are not possible",
                layout.attributes.len()
            ));
        }
        let mut offset = 0;
        let mut attributes = Vec::with_capacity(layout.attributes.len());
        for (location, format) in (0..).zip(&layout.attributes) {
            attributes.push(wgpu::VertexAttribute {
                format: vertex_format(*format)
                    .ok_or_else(|| format!("unknown format {format:?}"))?,
                offset,
                shader_location: location,
            });
            offset += u64::from(format.size());
        }
        Ok(Self {
            is_default,
            stride,
            extra_stride: material.extra_stride(),
            attributes,
            modules: Default::default(),
            material,
        })
    }

    pub fn attributes(&self) -> &[wgpu::VertexAttribute] {
        &self.attributes
    }

    /// The compiled shader for batches with as many textures as this one of [`TEXTURE_CLASSES`] has.
    pub fn module(&mut self, gpu: &Gpu, class: u8, samples: u32) -> &wgpu::ShaderModule {
        let material = &self.material;
        let max_textures = TEXTURE_CLASSES[usize::from(class)];
        let needs_slot = samples > 1 || max_textures > 1;
        self.modules[usize::from(class)][usize::from(needs_slot)].get_or_insert_with(|| {
            let mut wgsl = material.wgsl(max_textures);
            if !needs_slot {
                wgsl = wgsl.replace(USE_OF_SLOT, "");
            }
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(material.id().0),
                    source: wgpu::ShaderSource::Wgsl(wgsl.into()),
                })
        })
    }
}

/// Position of the material that PixiJS always uses, even if the application replaced it for elements.
pub(super) const BUILT_IN: u16 = 0;

/// The materials that were used so far. Positions stay valid until `revision` changes.
#[derive(Default)]
pub(super) struct Materials {
    /// Starts with the one at [`BUILT_IN`], once anything is in it.
    list: Vec<Loaded>,
    /// `None` for materials that cannot be used.
    positions: HashMap<MaterialId, Option<u16>>,
    revision: u32,
}

impl Materials {
    /// Starts again if materials were added. Returns whether it did.
    pub fn refresh(&mut self, extensions: &Extensions) -> bool {
        let is_outdated = self.revision != extensions.materials_revision();
        if is_outdated {
            self.list.clear();
            self.positions.clear();
            self.revision = extensions.materials_revision();
        }
        if self.list.is_empty() {
            let built_in = Loaded::new(Rc::new(DefaultMaterial), true);
            self.list.extend(built_in);
        }
        is_outdated
    }

    pub fn position(&mut self, extensions: &Extensions, id: MaterialId) -> Option<u16> {
        if let Some(position) = self.positions.get(&id) {
            return *position;
        }
        let position = self.load(extensions, id);
        self.positions.insert(id, position);
        position
    }

    fn load(&mut self, extensions: &Extensions, id: MaterialId) -> Option<u16> {
        let loaded = match extensions.material(id) {
            Some(material) => Loaded::new(Rc::clone(material), false),
            None if id == MaterialId::DEFAULT => return Some(BUILT_IN),
            None => Err("it is not registered".to_owned()),
        };
        match loaded {
            Ok(loaded) => {
                self.list.push(loaded);
                u16::try_from(self.list.len() - 1).ok()
            }
            Err(reason) => {
                log::warn!(
                    "elements with the material {:?} are left out: {reason}",
                    id.0
                );
                None
            }
        }
    }

    pub fn get(&self, position: u16) -> Option<&Loaded> {
        self.list.get(usize::from(position))
    }

    pub fn get_mut(&mut self, position: u16) -> Option<&mut Loaded> {
        self.list.get_mut(usize::from(position))
    }
}

/// `None` for formats this renderer does not know.
pub(crate) const fn vertex_format(format: VertexFormat) -> Option<wgpu::VertexFormat> {
    Some(match format {
        VertexFormat::Uint8x2 => wgpu::VertexFormat::Uint8x2,
        VertexFormat::Uint8x4 => wgpu::VertexFormat::Uint8x4,
        VertexFormat::Sint8x2 => wgpu::VertexFormat::Sint8x2,
        VertexFormat::Sint8x4 => wgpu::VertexFormat::Sint8x4,
        VertexFormat::Unorm8x2 => wgpu::VertexFormat::Unorm8x2,
        VertexFormat::Unorm8x4 => wgpu::VertexFormat::Unorm8x4,
        VertexFormat::Snorm8x2 => wgpu::VertexFormat::Snorm8x2,
        VertexFormat::Snorm8x4 => wgpu::VertexFormat::Snorm8x4,
        VertexFormat::Uint16x2 => wgpu::VertexFormat::Uint16x2,
        VertexFormat::Uint16x4 => wgpu::VertexFormat::Uint16x4,
        VertexFormat::Sint16x2 => wgpu::VertexFormat::Sint16x2,
        VertexFormat::Sint16x4 => wgpu::VertexFormat::Sint16x4,
        VertexFormat::Unorm16x2 => wgpu::VertexFormat::Unorm16x2,
        VertexFormat::Unorm16x4 => wgpu::VertexFormat::Unorm16x4,
        VertexFormat::Snorm16x2 => wgpu::VertexFormat::Snorm16x2,
        VertexFormat::Snorm16x4 => wgpu::VertexFormat::Snorm16x4,
        VertexFormat::Float16x2 => wgpu::VertexFormat::Float16x2,
        VertexFormat::Float16x4 => wgpu::VertexFormat::Float16x4,
        VertexFormat::Float32 => wgpu::VertexFormat::Float32,
        VertexFormat::Float32x2 => wgpu::VertexFormat::Float32x2,
        VertexFormat::Float32x3 => wgpu::VertexFormat::Float32x3,
        VertexFormat::Float32x4 => wgpu::VertexFormat::Float32x4,
        VertexFormat::Uint32 => wgpu::VertexFormat::Uint32,
        VertexFormat::Uint32x2 => wgpu::VertexFormat::Uint32x2,
        VertexFormat::Uint32x3 => wgpu::VertexFormat::Uint32x3,
        VertexFormat::Uint32x4 => wgpu::VertexFormat::Uint32x4,
        VertexFormat::Sint32 => wgpu::VertexFormat::Sint32,
        VertexFormat::Sint32x2 => wgpu::VertexFormat::Sint32x2,
        VertexFormat::Sint32x3 => wgpu::VertexFormat::Sint32x3,
        VertexFormat::Sint32x4 => wgpu::VertexFormat::Sint32x4,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PixiJS calculates with integers and with `f64`.
    #[test]
    fn colors_are_as_exact_as_in_pixi() {
        for color in 0..=255_u8 {
            for tint in 0..=255_u8 {
                let part = f32::from(color) / 255.0;
                let expected = (u32::from(color) * u32::from(tint) / 255) as u8;
                let bytes = color_bytes([part; 4], [tint; 3], f32::from(tint) / 255.0);
                assert_eq!(bytes, [expected; 4], "{color} and {tint}");
            }
        }
        for a in 0..=100 {
            for b in 0..=100 {
                let [a, b] = [a, b].map(|percent| f64::from(percent) / 100.0);
                let bytes = color_bytes([a as f32; 4], [255; 3], b as f32);
                assert_eq!(bytes[0], (a * 255.0) as u8, "{a}");
                assert_eq!(bytes[3], (a * b * 255.0) as u8, "{a} and {b}");
            }
        }
    }
}
