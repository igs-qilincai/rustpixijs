// Ported from PixiJS v8.24.0 src/scene/particle-container/shared/ParticleContainerPipe.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{NodeState, RenderError, Shader, ShaderSource};
use rpixi_core::objects::particles::{PIPE, ParticleDraw};

use crate::registry::{
    CustomItem, CustomPipe, DrawPass, Extensions, GpuResources, PipeContext, TargetInfo,
};
use crate::shader::{
    GLOBAL_UNIFORMS_WGSL, LOCAL_UNIFORMS_WGSL, PreparedShader, ShaderCall, ShaderInput,
};

fn source() -> String {
    format!(
        "{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{}",
        include_str!("particles.wgsl")
    )
}

pub(crate) fn register(extensions: &mut Extensions, round_pixels: bool) {
    extensions.add_pipe(
        PIPE,
        ParticlePipe {
            shader: Shader::new(ShaderSource::new("particles", source())),
            prepared: Vec::new(),
            next: 0,
            round_pixels,
        },
    );
}

struct ParticlePipe {
    shader: Shader,
    prepared: Vec<Option<PreparedShader>>,
    next: usize,
    round_pixels: bool,
}

impl ParticlePipe {
    fn prepare_draw(
        &self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<Option<PreparedShader>, RenderError> {
        let Some(draw) = item.custom.payload.get::<ParticleDraw>() else {
            return Ok(None);
        };
        let limit = ctx.gpu.limits().max_buffer_size;
        for attribute in &draw.geometry.attributes {
            let size = attribute.buffer.read(<[u8]>::len) as u64;
            if size.next_multiple_of(16) > limit {
                return Err(RenderError::Gpu(format!(
                    "particle buffer of {size} bytes exceeds the device limit of {limit}"
                )));
            }
        }
        // The particle shader samples the same kind of texture as a sprite.
        let Some(state) = ctx
            .store
            .prepare(
                ctx.gpu,
                ctx.resources,
                ctx.textures,
                ctx.stats,
                draw.texture,
            )
            .filter(|state| state.batchable)
        else {
            return Ok(None);
        };
        let Some(texture) = ctx.store.prepared(draw.texture).cloned() else {
            return Ok(None);
        };
        let inputs = [
            ("uTexture", ShaderInput::Texture(&texture.view)),
            ("uSampler", ShaderInput::Sampler(&texture.sampler)),
        ];
        let call = ShaderCall {
            inputs: &inputs,
            straight_alpha: state.straight,
            ..ShaderCall::new(&self.shader, &draw.geometry)
        };
        let node = NodeState {
            round_pixels: self.round_pixels || item.node.round_pixels,
            ..*item.node
        };
        let item = CustomItem {
            node: &node,
            ..*item
        };
        ctx.prepare_item(&call, &item, target)
    }
}

impl CustomPipe for ParticlePipe {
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
        // A mask may draw one container several times with different projections.
        let prepared = self.prepare_draw(ctx, item, target)?;
        self.prepared.push(prepared);
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        item: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        if let Some(Some(prepared)) = self.prepared.get(self.next) {
            prepared.draw_in_pass(pass, ctx.stats);
            if let Some(draw) = item.custom.payload.get::<ParticleDraw>() {
                ctx.stats.elements = ctx
                    .stats
                    .elements
                    .saturating_add(draw.geometry.instance_count.unwrap_or(1));
            }
        }
        self.next += 1;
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

#[cfg(test)]
mod tests {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    #[test]
    fn particle_shader_is_valid() {
        let module = naga::front::wgsl::parse_str(&super::source()).unwrap();
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .unwrap();
    }
}
