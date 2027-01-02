//! Filters, which turn the picture of a node with its children into another one.
//!
//! What they can use, and where their result goes, is ported from PixiJS v8.24.0 src/filters/FilterSystem.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

mod alpha;
mod area;
mod blend;
mod blur;
mod color_matrix;
mod displacement;
pub(crate) mod image;
mod noise;
mod pass;
mod run;
mod uniforms;

use rpixi_core::interface::{Filter, FilterProgram, UniformGroup, UniformValue};

pub use alpha::AlphaFilter;
pub use blur::{BlurFilter, BlurOptions};
pub use color_matrix::{ColorMatrix, ColorMatrixFilter};
pub use displacement::DisplacementFilter;
pub use noise::NoiseFilter;

pub(crate) use area::{Area, Surroundings, measure};
pub use blend::blend_filter;
pub(crate) use blend::blend_filters;
pub(crate) use pass::{FilterTools, Recording};
pub(crate) use run::run;
pub use uniforms::{FILTER_WGSL, FilterUniforms, fragment_source};

use crate::registry::Extensions;

/// The source of a fragment shader. Clones of the same one share the compiled program.
macro_rules! shared_source {
    ($label:literal, $wgsl:expr) => {{
        thread_local! {
            static SOURCE: rpixi_core::interface::ShaderSource =
                $crate::filter::fragment_source($label, $wgsl);
        }
        SOURCE.with(Clone::clone)
    }};
}

pub(crate) use shared_source;

pub(crate) const BLUR: rpixi_core::interface::PipeId = blur::Blur::ID;

/// Lets the renderer run the filters of this module that are not just a shader.
pub(crate) fn register(extensions: &mut Extensions) {
    extensions.add_filter(BLUR, blur::Blur);
    extensions.add_filter(displacement::Displacement::ID, displacement::Displacement);
}

fn get(uniforms: &UniformGroup, name: &str) -> f32 {
    match uniforms.get(name) {
        Some(UniformValue::F32(value)) => value,
        _ => 0.0,
    }
}

/// For uniforms that always have the same type.
fn set(uniforms: &UniformGroup, name: &str, value: impl Into<UniformValue>) {
    let result = uniforms.set(name, value);
    debug_assert!(result.is_ok(), "{result:?}");
}

/// The filters that have an effect, with their position and padding.
pub(crate) fn usable<'a>(
    extensions: &'a Extensions,
    filters: &'a [Filter],
) -> impl Iterator<Item = (usize, &'a Filter, f32)> {
    let filters = filters.iter().enumerate();
    let enabled = filters.filter(|(_, filter)| filter.enabled);
    enabled.filter_map(|(position, filter)| {
        let padding = match &filter.program {
            FilterProgram::Shader(_) => filter.padding,
            FilterProgram::Pipe { pipe, .. } => extensions.filters.get(pipe)?.padding(filter),
            _ => return None,
        };
        Some((position, filter, padding))
    })
}

/// The format of what is drawn for a target and then shown in it. Filters need all channels, and something that can be
/// blended and sampled.
pub(crate) fn input_format(target: wgpu::TextureFormat) -> wgpu::TextureFormat {
    use wgpu::TextureFormat::{
        Bgra8Unorm, Bgra8UnormSrgb, Rgb10a2Unorm, Rgba8Unorm, Rgba8UnormSrgb, Rgba16Float,
    };
    match target {
        Bgra8Unorm | Bgra8UnormSrgb | Rgba8UnormSrgb | Rgba16Float => target,
        // It has nearly no alpha.
        Rgb10a2Unorm => Rgba16Float,
        _ => Rgba8Unorm,
    }
}
