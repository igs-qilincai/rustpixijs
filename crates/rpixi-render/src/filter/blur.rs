//! Blurs a picture.
//!
//! Ported from PixiJS v8.24.0 src/filters/defaults/blur/BlurFilter.ts, BlurFilterPass.ts, const.ts and
//! gpu/blur-template.wgsl (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::{Cell, OnceCell};
use std::fmt::Write;
use std::rc::Rc;

use rpixi_core::interface::{
    BlendMode, Filter, FilterProgram, Payload, PipeId, RenderError, Shader, ShaderSource,
};

use super::fragment_source;
use crate::registry::{FilterPass, FilterPipe, PipeContext, ScratchTexture};
use crate::shader::ShaderInput;

/// The weights of the first half of each kernel, up to the one in the middle.
const KERNELS: [&[f32]; 6] = [
    &[0.153388, 0.221461, 0.250301],
    &[0.071303, 0.131514, 0.189879, 0.214607],
    &[0.028532, 0.067234, 0.124009, 0.179044, 0.20236],
    &[0.0093, 0.028002, 0.065984, 0.121703, 0.175713, 0.198596],
    &[
        0.002406, 0.009255, 0.027867, 0.065666, 0.121117, 0.174868, 0.197641,
    ],
    &[
        0.000489, 0.002403, 0.009246, 0.02784, 0.065602, 0.120999, 0.174697, 0.197448,
    ],
];

thread_local! {
    /// Clones of the same source share the compiled program.
    static SOURCES: [OnceCell<ShaderSource>; KERNELS.len()] = const { [const { OnceCell::new() }; KERNELS.len()] };
}

/// Without loops, and with texture coordinates from the fragment shader, because 15 of them are all that WebGL2 can
/// hand over from the vertex shader.
fn source(kernel: usize) -> ShaderSource {
    let write = || {
        let half = KERNELS[kernel];
        let size = half.len() * 2 - 1;
        let mut wgsl = "\
struct BlurUniforms {
    uStep: vec2f,
}
@group(1) @binding(0) var<uniform> blurUniforms: BlurUniforms;

fn read(uv: vec2f) -> vec4f {
    return textureSampleLevel(uTexture, uSampler, clamp(uv, gfu.uInputClamp.xy, gfu.uInputClamp.zw), 0.0);
}

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    let step = blurUniforms.uStep;
    var color = vec4f(0.0);
"
        .to_owned();
        for index in 0..size {
            let weight = half[index.min(size - 1 - index)];
            let distance = index as f32 - (half.len() - 1) as f32;
            _ = writeln!(
                wgsl,
                "    color += read(uv + {distance:?} * step) * {weight:?};"
            );
        }
        wgsl.push_str("    return color;\n}\n");
        fragment_source(format!("blur {size}"), &wgsl)
    };
    SOURCES.with(|sources| sources[kernel].get_or_init(write).clone())
}

#[derive(Debug)]
struct Values {
    strength_x: Cell<f32>,
    strength_y: Cell<f32>,
    quality: Cell<u32>,
    repeat_edge_pixels: Cell<bool>,
    /// Position in [`KERNELS`].
    kernel: usize,
    legacy: bool,
}

/// What does not change after a [`BlurFilter`] was created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlurOptions {
    /// How many pixels are mixed in each pass: 5, 7, 9, 11, 13 or 15. Other numbers count as the next of these.
    pub kernel_size: u32,
    /// Blurs by the same distance in every pass, as PixiJS did before version 8.10. Otherwise it is halved each time,
    /// which needs fewer passes to look good.
    pub legacy: bool,
}

impl Default for BlurOptions {
    fn default() -> Self {
        Self {
            kernel_size: 5,
            legacy: false,
        }
    }
}

/// Blurs a picture, first horizontally and then vertically. Clones are the same filter.
///
/// It adds as much padding as it needs, on top of [`Filter::padding`].
#[derive(Clone, Debug)]
pub struct BlurFilter(Rc<Values>);

impl Default for BlurFilter {
    fn default() -> Self {
        Self::new(8.0)
    }
}

impl BlurFilter {
    /// With a quality of 4.
    pub fn new(strength: f32) -> Self {
        Self::with_options(strength, BlurOptions::default())
    }

    pub fn with_options(strength: f32, options: BlurOptions) -> Self {
        let fits = |half: &&[f32]| half.len() * 2 > options.kernel_size as usize;
        let kernel = KERNELS.iter().position(fits);
        Self(Rc::new(Values {
            strength_x: Cell::new(strength),
            strength_y: Cell::new(strength),
            quality: Cell::new(4),
            repeat_edge_pixels: Cell::new(false),
            kernel: kernel.unwrap_or(KERNELS.len() - 1),
            legacy: options.legacy,
        }))
    }

    /// For [`Effects::filters`](rpixi_core::interface::Effects::filters). Changes of this filter apply to all that it
    /// returned.
    pub fn filter(&self) -> Filter {
        Filter::new(FilterProgram::Pipe {
            pipe: Blur::ID,
            parameters: Payload::new(self.clone()),
        })
    }

    /// How far the blur reaches. `None` if that differs between the directions.
    pub fn strength(&self) -> Option<f32> {
        let strength = self.strength_x();
        (strength == self.strength_y()).then_some(strength)
    }

    pub fn set_strength(&self, strength: f32) {
        self.set_strength_x(strength);
        self.set_strength_y(strength);
    }

    pub fn strength_x(&self) -> f32 {
        self.0.strength_x.get()
    }

    pub fn set_strength_x(&self, strength: f32) {
        self.0.strength_x.set(strength);
    }

    pub fn strength_y(&self) -> f32 {
        self.0.strength_y.get()
    }

    pub fn set_strength_y(&self, strength: f32) {
        self.0.strength_y.set(strength);
    }

    /// The number of passes for each direction.
    pub fn quality(&self) -> u32 {
        self.0.quality.get()
    }

    /// At least 1. More passes look smoother and take longer.
    pub fn set_quality(&self, quality: u32) {
        self.0.quality.set(quality.max(1));
    }

    pub fn repeat_edge_pixels(&self) -> bool {
        self.0.repeat_edge_pixels.get()
    }

    /// Leaves out the padding, so that the edges of the picture are not mixed with the nothing around them.
    pub fn set_repeat_edge_pixels(&self, repeat: bool) {
        self.0.repeat_edge_pixels.set(repeat);
    }

    /// The space that is needed around the content.
    pub fn padding(&self) -> f32 {
        if self.repeat_edge_pixels() {
            return 0.0;
        }
        self.strength_x().abs().max(self.strength_y().abs()) * 2.0
    }

    /// Draws the blurred input into the output. This way other filters can blur something, too.
    pub fn apply(
        &self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let mut spare = Spare::default();
        let (x, y) = (self.strength_x(), self.strength_y());
        let result = if x != 0.0 && y != 0.0 {
            let middle = spare.take(ctx, pass);
            let first = pass.between(pass.input, &middle);
            let done = self.direction(ctx, encoder, &first, [x, 0.0], BlendMode::None, &mut spare);
            let second = pass.with_input(&middle.view);
            let blend = pass.filter.blend;
            let result = done
                .and_then(|()| self.direction(ctx, encoder, &second, [0.0, y], blend, &mut spare));
            spare.0.push(middle);
            result
        } else {
            // Also without any strength, because something has to be in the output.
            self.direction(ctx, encoder, pass, [x, y], pass.filter.blend, &mut spare)
        };
        for texture in spare.0 {
            ctx.recycle(texture);
        }
        result
    }

    fn direction(
        &self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
        strength: [f32; 2],
        blend: BlendMode,
        spare: &mut Spare,
    ) -> Result<(), RenderError> {
        let passes = self.quality();
        // Blurs add up like the squares of their strengths.
        let (first, next) = if self.0.legacy {
            (1.0 / passes as f32, 1.0)
        } else {
            let squares = (0..passes.min(32)).map(|pass| 0.25_f32.powi(pass as i32));
            (1.0 / squares.sum::<f32>().sqrt(), 0.5)
        };
        let [_, _, width, height] = pass.uniforms.input_size;
        let mut step = [
            strength[0] * width * first,
            strength[1] * height * first,
            0.0,
            0.0,
        ];
        let shader = Shader::new(source(self.0.kernel));
        let mut current: Option<ScratchTexture> = None;
        let mut result = Ok(());
        for index in 1..=passes {
            let input = current.as_ref().map_or(pass.input, |texture| &texture.view);
            let uniforms = bytemuck::bytes_of(&step);
            let inputs = [("blurUniforms", ShaderInput::Uniforms(uniforms))];
            if index == passes {
                let last = pass.with_input(input);
                result = ctx.draw_filter(encoder, &last, &shader, blend, &inputs);
                break;
            }
            let output = spare.take(ctx, pass);
            let between = pass.between(input, &output);
            result = ctx.draw_filter(encoder, &between, &shader, BlendMode::None, &inputs);
            spare.0.extend(current.replace(output));
            if result.is_err() {
                break;
            }
            step = step.map(|length| length * next);
        }
        spare.0.extend(current);
        result
    }
}

/// Textures that are not needed at the moment.
#[derive(Default)]
struct Spare(Vec<ScratchTexture>);

impl Spare {
    fn take(&mut self, ctx: &mut PipeContext<'_>, pass: &FilterPass<'_>) -> ScratchTexture {
        self.0.pop().unwrap_or_else(|| ctx.filter_texture(pass))
    }
}

/// Runs the filters of every [`BlurFilter`].
pub(super) struct Blur;

impl Blur {
    pub const ID: PipeId = PipeId("blur-filter");
}

impl FilterPipe for Blur {
    fn padding(&self, filter: &Filter) -> f32 {
        let own = match &filter.program {
            FilterProgram::Pipe { parameters, .. } => parameters.get::<BlurFilter>(),
            _ => None,
        };
        filter.padding + own.map_or(0.0, BlurFilter::padding)
    }

    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        match pass.parameters.get::<BlurFilter>() {
            Some(filter) => filter.apply(ctx, encoder, pass),
            None => Ok(()),
        }
    }

    fn reset(&mut self) {}
}

/// Ported from PixiJS v8.24.0 src/filters/defaults/blur/__tests__/BlurFilter.test.ts.
#[cfg(test)]
mod tests {
    use super::*;

    fn strengths(filter: &BlurFilter) -> (Option<f32>, f32, f32) {
        (filter.strength(), filter.strength_x(), filter.strength_y())
    }

    #[test]
    fn strengths_can_differ() {
        let filter = BlurFilter::default();
        assert_eq!(strengths(&filter), (Some(8.0), 8.0, 8.0));
        assert_eq!(filter.quality(), 4);
        let filter = BlurFilter::new(10.0);
        assert_eq!(strengths(&filter), (Some(10.0), 10.0, 10.0));
        filter.set_strength_x(15.0);
        filter.set_strength_y(20.0);
        // Upstream throws instead.
        assert_eq!(strengths(&filter), (None, 15.0, 20.0));
    }

    #[test]
    fn repeated_edges_need_no_padding() {
        let filter = BlurFilter::default();
        assert!(!filter.repeat_edge_pixels());
        assert!(filter.padding() > 0.0);
        filter.set_repeat_edge_pixels(true);
        assert!(filter.repeat_edge_pixels());
        assert_eq!(filter.padding(), 0.0);
    }
}
