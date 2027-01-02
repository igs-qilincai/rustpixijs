// Ported from PixiJS v8.24.0 src/scene/mesh/{shared/MeshPipe,gpu/GpuMeshAdapter}.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

//! Individual mesh draws. The batcher handles the smaller textured meshes.

use rpixi_core::interface::{BlendMode, Custom, RenderError, Shader, ShaderSource, State};
use rpixi_core::objects::mesh::{Material, MeshDraw, PIPE};

use crate::registry::{
    CustomItem, CustomPipe, DrawPass, Extensions, GpuResources, PipeContext, TargetInfo,
};
use crate::shader::{
    GLOBAL_UNIFORMS_WGSL, LOCAL_UNIFORMS_WGSL, PreparedShader, ShaderCall, ShaderInput, columns,
};

fn source() -> String {
    format!(
        "{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{}",
        include_str!("texture.wgsl")
    )
}

pub(crate) fn register(extensions: &mut Extensions, round_pixels: bool) {
    let pipe = MeshPipe {
        round_pixels,
        textured: Shader::new(ShaderSource::new("mesh", source())),
        prepared: Vec::new(),
        next: 0,
    };
    extensions.add_pipe(PIPE, pipe);
}

struct MeshPipe {
    round_pixels: bool,
    textured: Shader,
    // One node can be used repeatedly as a mask, each time with a different transform or stencil reference.
    prepared: Vec<Option<PreparedShader>>,
    next: usize,
}

impl MeshPipe {
    fn prepare_draw(
        &self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<Option<PreparedShader>, RenderError> {
        let mesh =
            item.custom.payload.get::<MeshDraw>().ok_or_else(|| {
                RenderError::Gpu("a mesh instruction has the wrong payload".into())
            })?;
        let texture;
        let matrix;
        let bindings;
        let (shader, straight_alpha, inputs): (&Shader, bool, &[(&str, ShaderInput<'_>)]) =
            match &mesh.material {
                Material::Shader {
                    shader,
                    straight_alpha,
                } => (shader, *straight_alpha, &[]),
                Material::Texture { source, map } => {
                    if crate::texture::integer_format(target.format) {
                        return Err(RenderError::Gpu(
                            "an integer attachment needs an integer fragment shader".into(),
                        ));
                    }
                    // The stock shader needs the same filterable 2D view and sampler as the batcher.
                    let Some(state) = ctx
                        .store
                        .prepare(ctx.gpu, ctx.resources, ctx.textures, ctx.stats, *source)
                        .filter(|state| state.batchable)
                    else {
                        return Ok(None);
                    };
                    let Some(binding) = ctx.store.prepared(*source) else {
                        return Ok(None);
                    };
                    texture = binding.clone();
                    matrix = columns(map);
                    bindings = [
                        ("uMap", ShaderInput::Uniforms(bytemuck::bytes_of(&matrix))),
                        ("uTexture", ShaderInput::Texture(&texture.view)),
                        ("uTextureSampler", ShaderInput::Sampler(&texture.sampler)),
                    ];
                    (&self.textured, state.straight, &bindings)
                }
            };
        let call = ShaderCall {
            shader,
            geometry: &mesh.geometry,
            // The instruction has already resolved the blend mode within any isolated section.
            state: State {
                blend: BlendMode::Inherit,
                ..mesh.state
            },
            straight_alpha,
            inputs,
            start: mesh.start,
            count: mesh.count,
        };
        let mut node = *item.node;
        node.round_pixels |= self.round_pixels;
        ctx.prepare_item(
            &call,
            &CustomItem {
                node: &node,
                ..*item
            },
            target,
        )
    }
}

impl CustomPipe for MeshPipe {
    fn uses_depth(&self, custom: &Custom) -> bool {
        custom
            .payload
            .get::<MeshDraw>()
            .is_some_and(|mesh| mesh.state.depth_test)
    }

    fn begin(&mut self, _: &mut PipeContext<'_>) -> Result<(), RenderError> {
        self.reset();
        Ok(())
    }

    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        let prepared = self.prepare_draw(ctx, item, target)?;
        self.prepared.push(prepared);
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        let draw = self.prepared.get(self.next).ok_or_else(|| {
            RenderError::Gpu("a mesh instruction was drawn without preparation".into())
        })?;
        self.next += 1;
        if let Some(prepared) = draw {
            prepared.draw_in_pass(pass, ctx.stats);
            ctx.stats.elements += 1;
        }
        Ok(())
    }

    fn end(&mut self, _: &mut GpuResources) {
        self.reset();
    }

    fn reset(&mut self) {
        self.prepared.clear();
        self.next = 0;
    }
}

#[test]
fn texture_shader_is_valid() {
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    let module = naga::front::wgsl::parse_str(&source()).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap();
}
