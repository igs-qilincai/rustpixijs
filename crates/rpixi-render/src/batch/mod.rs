//! Batching of renderable elements into draw calls.

use std::ops::Range;

use rpixi_core::color::Color;
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

use crate::gpu::Gpu;
use crate::shader::batch_shader;
use crate::texture::{Texture, TextureError};

/// WebGL2 guarantees 16 texture units per fragment shader, and wgpu supports no more there.
pub const MAX_TEXTURES_PER_BATCH: usize = 16;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum BatchError {
    #[error("texture index {index} is out of range for {count} textures")]
    UnknownTexture { index: usize, count: usize },
    #[error("too many sprites for 32-bit indices")]
    TooManySprites,
}

/// A textured quad, drawn with the normal blend mode.
#[derive(Clone, Debug)]
pub struct Sprite {
    /// Index into the textures passed along with the sprites.
    pub texture: usize,
    /// The part of the texture to show, in texture coordinates from 0 to 1.
    pub frame: Rectangle,
    /// Size of the quad in local space, with the origin at its top left corner.
    pub size: Point,
    pub transform: Matrix,
    pub tint: Color,
    pub alpha: f32,
}

/// The layout of the default batcher of PixiJS, 24 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    /// RGBA, not premultiplied.
    color: [u8; 4],
    /// A flag to round to whole pixels, not supported yet, and the texture slot.
    flags_and_texture: [u16; 2],
}

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4, 3 => Uint16x2];

#[derive(Debug, PartialEq, Eq)]
struct Batch {
    /// Texture indices by slot.
    textures: Vec<usize>,
    indices: Range<u32>,
}

#[derive(Debug, Default)]
struct Geometry {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    batches: Vec<Batch>,
}

/// Packs the sprites in order and starts a new batch when the slots of the current one are used up.
fn build_geometry(sprites: &[Sprite], texture_count: usize) -> Result<Geometry, BatchError> {
    let index_count = sprites.len().checked_mul(6);
    if index_count.is_none_or(|count| u32::try_from(count).is_err()) {
        return Err(BatchError::TooManySprites);
    }
    let mut geometry = Geometry::default();
    for sprite in sprites {
        if sprite.texture >= texture_count {
            return Err(BatchError::UnknownTexture {
                index: sprite.texture,
                count: texture_count,
            });
        }
        let first_vertex = geometry.vertices.len() as u32;
        let first_index = geometry.indices.len() as u32;

        let slot = geometry.batches.last().and_then(|batch| {
            let known = batch.textures.iter().position(|&t| t == sprite.texture);
            let free =
                (batch.textures.len() < MAX_TEXTURES_PER_BATCH).then_some(batch.textures.len());
            known.or(free)
        });
        if slot.is_none() {
            geometry.batches.push(Batch {
                textures: Vec::with_capacity(MAX_TEXTURES_PER_BATCH),
                indices: first_index..first_index,
            });
        }
        let slot = slot.unwrap_or(0);
        if let Some(batch) = geometry.batches.last_mut() {
            if slot == batch.textures.len() {
                batch.textures.push(sprite.texture);
            }
            batch.indices.end = first_index + 6;
        }

        // The shader multiplies color and alpha. Doing it here would round the product to 8 bits.
        let argb = sprite.tint.to_premultiplied(sprite.alpha, false);
        let [a, r, g, b] = argb.to_be_bytes();
        let Rectangle {
            x,
            y,
            width,
            height,
        } = sprite.frame;
        for [u, v] in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
            let position = sprite
                .transform
                .apply(Point::new(u * sprite.size.x, v * sprite.size.y));
            geometry.vertices.push(Vertex {
                position: [position.x, position.y],
                uv: [x + u * width, y + v * height],
                color: [r, g, b, a],
                flags_and_texture: [0, slot as u16],
            });
        }
        geometry
            .indices
            .extend([0, 1, 2, 0, 2, 3].map(|corner| first_vertex + corner));
    }
    Ok(geometry)
}

/// What a call to [`SpriteRenderer::draw`] submitted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawStats {
    pub sprites: usize,
    pub draw_calls: usize,
}

/// Where and how [`SpriteRenderer::draw`] renders.
pub struct DrawTarget<'a> {
    pub view: &'a wgpu::TextureView,
    pub width: u32,
    pub height: u32,
    pub clear: Color,
    pub timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'a>>,
}

/// Draws sprites into targets of one format.
pub struct SpriteRenderer {
    pipeline: wgpu::RenderPipeline,
    projection_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    /// Fills the slots a batch does not use.
    empty: Texture,
}

impl SpriteRenderer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Result<Self, TextureError> {
        let device = &gpu.device;
        let projection_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("projection"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_entries: Vec<_> = (0..MAX_TEXTURES_PER_BATCH as u32)
            .flat_map(|slot| {
                [
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ]
                .into_iter()
                .zip(slot * 2..)
                .map(|(ty, binding)| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty,
                    count: None,
                })
            })
            .collect();
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("batch textures"),
            entries: &texture_entries,
        });

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("batch"),
            source: wgpu::ShaderSource::Wgsl(batch_shader(MAX_TEXTURES_PER_BATCH).into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("batch"),
            bind_group_layouts: &[Some(&projection_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("batch"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &VERTEX_ATTRIBUTES,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(Self {
            pipeline,
            projection_layout,
            texture_layout,
            empty: Texture::from_rgba8(gpu, 1, 1, &[255; 4], wgpu::FilterMode::Nearest)?,
        })
    }

    /// Clears the target, draws the sprites in order and submits the work.
    pub fn draw(
        &self,
        gpu: &Gpu,
        target: DrawTarget<'_>,
        textures: &[Texture],
        sprites: &[Sprite],
    ) -> Result<DrawStats, BatchError> {
        let geometry = build_geometry(sprites, textures.len())?;
        let device = &gpu.device;

        let projection = [
            2.0 / target.width as f32,
            -2.0 / target.height as f32,
            -1.0,
            1.0,
        ];
        let projection = upload(
            gpu,
            bytemuck::bytes_of(&projection),
            wgpu::BufferUsages::UNIFORM,
        );
        let projection = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projection"),
            layout: &self.projection_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: projection.as_entire_binding(),
            }],
        });
        let vertices = bytemuck::cast_slice(&geometry.vertices);
        let vertices = upload(gpu, vertices, wgpu::BufferUsages::VERTEX);
        let indices = bytemuck::cast_slice(&geometry.indices);
        let indices = upload(gpu, indices, wgpu::BufferUsages::INDEX);
        let bind_groups: Vec<_> = geometry
            .batches
            .iter()
            .map(|batch| self.bind_textures(gpu, batch, textures))
            .collect();

        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sprites"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(premultiplied(&target.clear)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: target.timestamp_writes,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !geometry.batches.is_empty() {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &projection, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            }
            for (batch, bind_group) in geometry.batches.iter().zip(&bind_groups) {
                pass.set_bind_group(1, bind_group, &[]);
                pass.draw_indexed(batch.indices.clone(), 0, 0..1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        Ok(DrawStats {
            sprites: sprites.len(),
            draw_calls: geometry.batches.len(),
        })
    }

    fn bind_textures(&self, gpu: &Gpu, batch: &Batch, textures: &[Texture]) -> wgpu::BindGroup {
        let entries: Vec<_> = (0..MAX_TEXTURES_PER_BATCH)
            .flat_map(|slot| {
                let texture = batch
                    .textures
                    .get(slot)
                    .and_then(|&index| textures.get(index))
                    .unwrap_or(&self.empty);
                [
                    wgpu::BindGroupEntry {
                        binding: slot as u32 * 2,
                        resource: wgpu::BindingResource::TextureView(&texture.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: slot as u32 * 2 + 1,
                        resource: wgpu::BindingResource::Sampler(&texture.sampler),
                    },
                ]
            })
            .collect();
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("batch textures"),
            layout: &self.texture_layout,
            entries: &entries,
        })
    }
}

/// Creates a buffer without `mapped_at_creation`: once a browser has lost its GPU process, mapping
/// throws and wgpu turns that into a panic.
fn upload(gpu: &Gpu, data: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: data.len() as wgpu::BufferAddress,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue.write_buffer(&buffer, 0, data);
    buffer
}

fn premultiplied(color: &Color) -> wgpu::Color {
    let alpha = f64::from(color.alpha());
    wgpu::Color {
        r: f64::from(color.red()) * alpha,
        g: f64::from(color.green()) * alpha,
        b: f64::from(color.blue()) * alpha,
        a: alpha,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprites(textures: impl IntoIterator<Item = usize>) -> Vec<Sprite> {
        textures
            .into_iter()
            .map(|texture| Sprite {
                texture,
                frame: Rectangle::new(0.0, 0.0, 1.0, 1.0),
                size: Point::new(1.0, 1.0),
                transform: Matrix::IDENTITY,
                tint: Color::default(),
                alpha: 1.0,
            })
            .collect()
    }

    fn batches(textures: impl IntoIterator<Item = usize>) -> Vec<Batch> {
        build_geometry(&sprites(textures), 64).unwrap().batches
    }

    #[test]
    fn sixteen_textures_share_a_batch() {
        assert_eq!(
            batches(0..16),
            [Batch {
                textures: (0..16).collect(),
                indices: 0..96
            }]
        );
    }

    #[test]
    fn seventeenth_texture_starts_a_batch() {
        assert_eq!(
            batches(0..17),
            [
                Batch {
                    textures: (0..16).collect(),
                    indices: 0..96
                },
                Batch {
                    textures: vec![16],
                    indices: 96..102
                }
            ]
        );
    }

    #[test]
    fn known_textures_do_not_break_a_full_batch() {
        assert_eq!(batches((0..16).chain(0..16)).len(), 1);
    }

    #[test]
    fn a_new_batch_numbers_its_slots_from_zero() {
        let geometry = build_geometry(&sprites((0..17).chain([3, 16])), 64).unwrap();
        assert_eq!(geometry.batches[1].textures, [16, 3]);
        let slots: Vec<_> = geometry.vertices[64..]
            .iter()
            .step_by(4)
            .map(|vertex| vertex.flags_and_texture[1])
            .collect();
        assert_eq!(slots, [0, 1, 0]);
    }

    #[test]
    fn vertex_colors_are_not_premultiplied() {
        let mut sprites = sprites([0]);
        sprites[0].tint = Color::new([255_u8, 128, 64]).unwrap();
        sprites[0].alpha = 0.5;
        let geometry = build_geometry(&sprites, 1).unwrap();
        assert_eq!(geometry.vertices[0].color, [255, 128, 64, 127]);
    }

    #[test]
    fn unknown_texture_is_an_error() {
        assert_eq!(
            build_geometry(&sprites([2]), 2).unwrap_err(),
            BatchError::UnknownTexture { index: 2, count: 2 }
        );
    }

    #[test]
    fn no_sprites_need_no_batch() {
        assert_eq!(batches([]), []);
    }
}
