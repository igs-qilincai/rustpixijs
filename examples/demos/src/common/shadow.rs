// Ported from pixi-filters 6.1.5 lib/drop-shadow/{DropShadowFilter,drop-shadow2}.mjs
// and lib/kawase-blur/{KawaseBlurFilter,kawase-blur2}.mjs (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    BlendMode, Filter, FilterProgram, Payload, PipeId, RenderError, Shader,
};
use rpixi_render::filter::fragment_source;
use rpixi_render::registry::{Extensions, FilterPass, FilterPipe, PipeContext};
use rpixi_render::shader::ShaderInput;
use rpixi_render::wgpu::CommandEncoder;

const ID: PipeId = PipeId("demos-drop-shadow");

/// The drop shadow used by the demos. Distances are in logical pixels.
/// The demo player registers this filter on its renderer automatically.
#[derive(Clone, Copy, Debug)]
pub struct DropShadowFilter {
    pub offset: [f32; 2],
    pub color: [u8; 3],
    pub alpha: f32,
    pub blur: f32,
    pub quality: u8,
    pub shadow_only: bool,
}

impl Default for DropShadowFilter {
    fn default() -> Self {
        Self {
            offset: [4., 4.],
            color: [0; 3],
            alpha: 0.5,
            blur: 2.,
            quality: 3,
            shadow_only: false,
        }
    }
}

impl DropShadowFilter {
    /// For a renderer outside the demo player.
    pub fn register(extensions: &mut Extensions) {
        extensions.add_filter(ID, ShadowPipe::new());
    }

    pub fn filter(self) -> Filter {
        let mut filter = Filter::new(FilterProgram::Pipe {
            pipe: ID,
            parameters: Payload::new(self),
        });
        let [x, y] = self.offset;
        filter.padding =
            x.abs().max(y.abs()) + self.blur * 2. + f32::from(self.quality.max(1)) * 4.;
        filter
    }

    /// One four-tap Kawase pass per kernel, from largest to smallest.
    fn offsets(self) -> impl ExactSizeIterator<Item = f32> {
        let count = if self.blur == 0. {
            1
        } else {
            self.quality.max(1)
        };
        let mut radius = f64::from(self.blur);
        let step = radius / f64::from(count);
        (0..count).map(move |_| {
            let offset = radius + 0.5;
            radius -= step;
            offset as f32
        })
    }
}

const SHADOW: &str = "
struct Shadow {
    color: vec4f,
    offset: vec2f,
}
@group(1) @binding(0) var<uniform> shadow: Shadow;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let source = uv - shadow.offset * gfu.uInputSize.zw;
    let alpha = textureSample(uTexture, uSampler, source).a;
    return vec4f(shadow.color.rgb * alpha, alpha) * shadow.color.a;
}
";

const KAWASE: &str = "
struct Kawase {
    radius: f32,
}
@group(1) @binding(0) var<uniform> kawase: Kawase;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let step = kawase.radius * gfu.uInputSize.zw;
    let diagonal = step * vec2f(-1.0, 1.0);
    var color = textureSample(uTexture, uSampler, uv + diagonal);
    color += textureSample(uTexture, uSampler, uv + step);
    color += textureSample(uTexture, uSampler, uv - diagonal);
    color += textureSample(uTexture, uSampler, uv - step);
    return color * 0.25;
}
";

const BASE: &str = "
@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    return textureSample(uTexture, uSampler, uv);
}
";

struct ShadowPipe {
    shadow: Shader,
    blur: Shader,
    base: Shader,
}

impl ShadowPipe {
    fn new() -> Self {
        Self {
            shadow: Shader::new(fragment_source("drop shadow", SHADOW)),
            blur: Shader::new(fragment_source("Kawase blur", KAWASE)),
            base: Shader::new(fragment_source("drop shadow base", BASE)),
        }
    }
}

impl FilterPipe for ShadowPipe {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let Some(settings) = pass.parameters.get::<DropShadowFilter>() else {
            return Ok(());
        };
        let [r, g, b] = settings.color.map(|v| f32::from(v) / 255.);
        let [x, y] = settings.offset;
        let bytes = [r, g, b, settings.alpha, x, y, 0., 0.].map(f32::to_ne_bytes);
        let shadow = [("shadow", ShaderInput::Uniforms(bytes.as_flattened()))];
        let mut current = ctx.filter_texture(pass);
        let mut result = ctx.draw_filter(
            encoder,
            &pass.between(pass.input, &current),
            &self.shadow,
            BlendMode::None,
            &shadow,
        );
        let mut offsets = settings.offsets();
        let mut spare = None;
        while result.is_ok()
            && let Some(offset) = offsets.next()
        {
            let bytes = [offset, 0., 0., 0.].map(f32::to_ne_bytes);
            let inputs = [("kawase", ShaderInput::Uniforms(bytes.as_flattened()))];
            if offsets.len() == 0 {
                let output = pass.with_input(&current.view);
                result = ctx.draw_filter(encoder, &output, &self.blur, pass.filter.blend, &inputs);
            } else {
                let next = spare.take().unwrap_or_else(|| ctx.filter_texture(pass));
                let output = pass.between(&current.view, &next);
                result = ctx.draw_filter(encoder, &output, &self.blur, BlendMode::None, &inputs);
                spare = Some(std::mem::replace(&mut current, next));
            }
        }
        ctx.recycle(current);
        if let Some(texture) = spare {
            ctx.recycle(texture);
        }
        result?;
        if !settings.shadow_only {
            // Preserve the blurred pass even when another filter follows.
            let mut over = pass.clone();
            over.clear = false;
            ctx.draw_filter(encoder, &over, &self.base, BlendMode::Normal, &[])?;
        }
        Ok(())
    }

    fn reset(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernels_and_padding_cover_the_three_demo_styles() {
        let default = DropShadowFilter::default();
        assert_eq!(default.filter().padding, 20.);
        assert_eq!(
            default.offsets().collect::<Vec<_>>(),
            [2.5, 11. / 6., 7. / 6.]
        );
        let dots = DropShadowFilter {
            blur: 4.,
            offset: [0., -10.],
            ..default
        };
        assert_eq!(dots.filter().padding, 30.);
        assert_eq!(
            dots.offsets().collect::<Vec<_>>(),
            [4.5, 19. / 6., 11. / 6.]
        );
        let background = DropShadowFilter {
            quality: 10,
            blur: 4.,
            ..default
        };
        assert_eq!(background.filter().padding, 52.);
        assert_eq!(
            background.offsets().collect::<Vec<_>>(),
            [4.5, 4.1, 3.7, 3.3, 2.9, 2.5, 2.1, 1.7, 1.3, 0.9]
        );
        assert_eq!(
            DropShadowFilter {
                blur: 0.,
                ..default
            }
            .offsets()
            .collect::<Vec<_>>(),
            [0.5]
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn all_passes_are_valid_wgsl() {
    for pass in [SHADOW, KAWASE, BASE] {
        super::check_filter_shader(pass);
    }
}
