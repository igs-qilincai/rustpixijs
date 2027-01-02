//! Draws single passes of filters.

use std::cell::{Cell, RefCell};

use rpixi_core::interface::{
    Attribute, BlendMode, Buffer, BufferUsage, Geometry, RenderError, SamplerStyle, ScaleMode,
    Shader, State, StepMode, VertexFormat, WrapMode,
};
use rpixi_core::math::Point;

use crate::mask::StencilUse;
use crate::registry::{FilterPass, PipeContext, ScratchTexture, TargetInfo};
use crate::shader::{PreparedShader, ShaderCall, ShaderInput};

/// What is recorded into the output of the last filter of a section.
#[derive(Default)]
pub(crate) struct Recording {
    /// These draw calls wait for the pass that goes on with the same output, because beginning one is expensive.
    pub draws: RefCell<Vec<PreparedShader>>,
    /// Whether a pass into the output began already.
    pub begun: Cell<bool>,
    /// Whether to keep the input for another draw on this output.
    pub delay: bool,
    /// Only set after that particular texture was taken out of circulation.
    pub held: Cell<bool>,
}

/// What filters need in every pass.
pub(crate) struct FilterTools {
    quad: Geometry,
    /// Stands for a backdrop that is not there.
    empty: Option<ScratchTexture>,
}

impl Default for FilterTools {
    fn default() -> Self {
        let corners = [[0.0_f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let indices = [0_u32, 1, 2, 0, 2, 3];
        let position = Attribute {
            name: "aPosition".to_owned(),
            buffer: Buffer::new(BufferUsage::Vertex, bytemuck::cast_slice(&corners).to_vec()),
            format: VertexFormat::Float32x2,
            stride: 0,
            offset: 0,
            step: StepMode::Vertex,
        };
        let indices = Buffer::new(BufferUsage::Index, bytemuck::cast_slice(&indices).to_vec());
        Self {
            quad: Geometry {
                label: "filter".to_owned(),
                attributes: vec![position],
                indices: Some(indices),
                ..Geometry::default()
            },
            empty: None,
        }
    }
}

impl FilterTools {
    /// Forgets what is on the GPU.
    pub fn clear(&mut self) {
        self.empty = None;
    }
}

const LINEAR: SamplerStyle = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Linear);

impl<'a> FilterPass<'a> {
    /// The same pass with another input. It has to cover the same area with the same resolution, like textures from
    /// [`PipeContext::filter_texture`].
    pub fn with_input<'b>(&self, input: &'b wgpu::TextureView) -> FilterPass<'b>
    where
        'a: 'b,
    {
        FilterPass {
            input,
            ..self.clone()
        }
    }

    /// A pass that replaces the content of a texture from [`PipeContext::filter_texture`]. It can be the input of the
    /// next one.
    pub fn between<'b>(
        &self,
        input: &'b wgpu::TextureView,
        output: &'b ScratchTexture,
    ) -> FilterPass<'b>
    where
        'a: 'b,
    {
        let [_, _, width, height] = self.input_area;
        let mut uniforms = self.uniforms;
        uniforms.output_frame[..2].fill(0.0);
        uniforms.global_frame[..2].fill(0.0);
        uniforms.output_texture = [self.area.width, self.area.height, -1.0, 0.0];
        FilterPass {
            input,
            output: &output.view,
            depth_slice: None,
            uniforms,
            target: TargetInfo {
                origin: [0; 2],
                width,
                height,
                resolution: self.resolution,
                projection: TargetInfo::projection_at(
                    Point::new(self.area.x, self.area.y),
                    width,
                    height,
                    self.resolution,
                ),
                format: output.view.texture().format(),
                color_formats: [Some(output.view.texture().format()), None, None, None],
                depth_stencil: None,
                depth_read_only: false,
                stencil_read_only: false,
                sample_count: 1,
                stencil_reference: 0,
                stencil: StencilUse::TEST,
                write_mask: wgpu::ColorWrites::ALL,
            },
            depth_stencil: None,
            scissor: None,
            clear: true,
            recording: None,
            ..self.clone()
        }
    }
}

impl PipeContext<'_> {
    /// A texture like the input of a pass, for [`FilterPass::between`]. Give it back with [`PipeContext::recycle`].
    pub fn filter_texture(&mut self, pass: &FilterPass<'_>) -> ScratchTexture {
        let input = pass.input.texture();
        let (width, height, format) = (input.width(), input.height(), input.format());
        let scratch = &mut self.store.scratch;
        scratch.exact(self.gpu, self.resources, width, height, format, 1)
    }

    /// Draws a whole pass with a shader, like `applyFilter` in PixiJS.
    ///
    /// The shader gets `gfu` ([`FilterUniforms`](super::FilterUniforms)), `uTexture`, `uSampler` and `uBackTexture` by
    /// these names, then what is in `inputs` and what it has by itself. Values that differ between the passes of a frame
    /// have to be in `inputs`.
    ///
    /// If a texture of the shader cannot be used now, nothing is drawn.
    pub fn draw_filter(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
        shader: &Shader,
        blend: BlendMode,
        inputs: &[(&str, ShaderInput<'_>)],
    ) -> Result<(), RenderError> {
        let (_, sampler) = self.store.sampler(self.gpu, &LINEAR);
        let quad = self.filters.quad.clone();
        let empty;
        let backdrop = match pass.backdrop {
            Some(backdrop) => backdrop,
            None => {
                empty = self.nothing();
                &empty
            }
        };
        let mut all = Vec::with_capacity(inputs.len() + 4);
        all.extend([
            (
                "gfu",
                ShaderInput::Uniforms(bytemuck::bytes_of(&pass.uniforms)),
            ),
            ("uTexture", ShaderInput::Texture(pass.input)),
            ("uSampler", ShaderInput::Sampler(&sampler)),
            ("uBackTexture", ShaderInput::Texture(backdrop)),
        ]);
        all.extend_from_slice(inputs);
        let call = ShaderCall {
            state: State {
                blend,
                ..State::DEFAULT_2D
            },
            inputs: &all,
            ..ShaderCall::new(shader, &quad)
        };
        let prepared = self.prepare_shader(&call, &pass.target);
        if let Some(recording) = pass.recording {
            if let Some(prepared) = prepared? {
                if recording.delay {
                    recording.held.set(self.store.scratch.hold(pass.input));
                }
                recording.draws.borrow_mut().push(prepared);
                self.stats.draw_calls += 1;
            }
            return Ok(());
        }
        // Also without anything to draw, because the next pass reads the output.
        // A single blur can need thousands of intermediate passes before the next filter runs.
        self.parts.divide(self.gpu, encoder);
        let mut pass = pass.begin(encoder);
        self.stats.passes += 1;
        if let Some(prepared) = prepared? {
            prepared.draw(&mut pass, self.stats);
        }
        Ok(())
    }

    /// For something that is not there.
    pub(super) fn filter_placeholder(&mut self) -> (wgpu::TextureView, wgpu::Sampler) {
        let (_, sampler) = self.store.sampler(self.gpu, &LINEAR);
        (self.nothing(), sampler)
    }

    /// A transparent texture.
    fn nothing(&mut self) -> wgpu::TextureView {
        let (gpu, resources) = (self.gpu, &mut *self.resources);
        let create = || {
            let descriptor = wgpu::TextureDescriptor {
                label: Some("no backdrop"),
                size: wgpu::Extent3d::default(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            };
            resources.create_scratch(gpu, &descriptor)
        };
        self.filters.empty.get_or_insert_with(create).view.clone()
    }
}
