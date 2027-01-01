//! Filters, which turn the picture of a node with its children into another one.
//!
//! What they can use, and where their result goes, is ported from PixiJS v8.24.0 src/filters/FilterSystem.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

mod area;
mod pass;
mod run;
mod uniforms;

use rpixi_core::interface::{Filter, FilterProgram};

pub(crate) use area::{Area, Surroundings, measure};
pub(crate) use pass::{FilterTools, Recording};
pub(crate) use run::run;
pub use uniforms::{FILTER_WGSL, FilterUniforms, fragment_source};

use crate::registry::Extensions;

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
