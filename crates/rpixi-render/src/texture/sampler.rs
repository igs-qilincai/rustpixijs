//! Samplers, shared by all textures with the same style.

use std::collections::HashMap;

use rpixi_core::interface::{CompareFunction, SamplerStyle, ScaleMode, WrapMode};

use crate::gpu::Gpu;

/// A style that can be hashed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    wrap: [WrapMode; 3],
    filters: [ScaleMode; 3],
    lod: [u32; 2],
    compare: Option<CompareFunction>,
    anisotropy: u16,
}

impl Key {
    fn new(style: &SamplerStyle) -> Self {
        // wgpu rejects anything else.
        let anisotropy = style.max_anisotropy.clamp(1, 16);
        let filters = if anisotropy > 1 {
            [ScaleMode::Linear; 3]
        } else {
            [style.mag_filter, style.min_filter, style.mipmap_filter]
        };
        // No texture has more levels. In the browser, wgpu panics if a number is not finite.
        let limited = |lod: f32| {
            if lod.is_nan() {
                0.0
            } else {
                lod.clamp(0.0, 32.0)
            }
        };
        let min = limited(style.lod_min_clamp);
        let max = limited(style.lod_max_clamp).max(min);
        Self {
            wrap: style.wrap,
            filters,
            lod: [min.to_bits(), max.to_bits()],
            compare: style.compare,
            anisotropy,
        }
    }
}

#[derive(Default)]
pub(crate) struct Samplers(HashMap<Key, (u32, wgpu::Sampler)>);

impl Samplers {
    /// The sampler and its number.
    pub fn get(&mut self, gpu: &Gpu, style: &SamplerStyle) -> (u32, wgpu::Sampler) {
        let key = Key::new(style);
        let number = self.0.len() as u32;
        let create = || (number, gpu.device().create_sampler(&descriptor(&key)));
        self.0.entry(key).or_insert_with(create).clone()
    }
}

fn descriptor(key: &Key) -> wgpu::SamplerDescriptor<'static> {
    let [u, v, w] = key.wrap.map(|mode| match mode {
        WrapMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        WrapMode::Repeat => wgpu::AddressMode::Repeat,
        WrapMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
    });
    let filter = |mode| match mode {
        ScaleMode::Nearest => wgpu::FilterMode::Nearest,
        ScaleMode::Linear => wgpu::FilterMode::Linear,
    };
    let [mag, min, mipmap] = key.filters;
    wgpu::SamplerDescriptor {
        label: None,
        address_mode_u: u,
        address_mode_v: v,
        address_mode_w: w,
        mag_filter: filter(mag),
        min_filter: filter(min),
        mipmap_filter: match mipmap {
            ScaleMode::Nearest => wgpu::MipmapFilterMode::Nearest,
            ScaleMode::Linear => wgpu::MipmapFilterMode::Linear,
        },
        lod_min_clamp: f32::from_bits(key.lod[0]),
        lod_max_clamp: f32::from_bits(key.lod[1]),
        compare: key.compare.map(compare_function),
        anisotropy_clamp: key.anisotropy,
        border_color: None,
    }
}

pub(crate) const fn compare_function(function: CompareFunction) -> wgpu::CompareFunction {
    match function {
        CompareFunction::Never => wgpu::CompareFunction::Never,
        CompareFunction::Less => wgpu::CompareFunction::Less,
        CompareFunction::Equal => wgpu::CompareFunction::Equal,
        CompareFunction::LessEqual => wgpu::CompareFunction::LessEqual,
        CompareFunction::Greater => wgpu::CompareFunction::Greater,
        CompareFunction::NotEqual => wgpu::CompareFunction::NotEqual,
        CompareFunction::GreaterEqual => wgpu::CompareFunction::GreaterEqual,
        CompareFunction::Always => wgpu::CompareFunction::Always,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impossible_styles_are_corrected() {
        let style = SamplerStyle {
            max_anisotropy: 99,
            mipmap_filter: ScaleMode::Nearest,
            lod_min_clamp: f32::NAN,
            lod_max_clamp: -3.0,
            ..SamplerStyle::new(WrapMode::Repeat, ScaleMode::Nearest)
        };
        let descriptor = descriptor(&Key::new(&style));
        assert_eq!(descriptor.anisotropy_clamp, 16);
        assert_eq!(descriptor.mag_filter, wgpu::FilterMode::Linear);
        assert_eq!(descriptor.mipmap_filter, wgpu::MipmapFilterMode::Linear);
        assert_eq!(descriptor.lod_min_clamp, 0.0);
        assert_eq!(descriptor.lod_max_clamp, 0.0);
        let style = SamplerStyle {
            lod_min_clamp: f32::NEG_INFINITY,
            lod_max_clamp: f32::INFINITY,
            ..style
        };
        let descriptor = super::descriptor(&Key::new(&style));
        assert_eq!(descriptor.lod_min_clamp, 0.0);
        assert_eq!(descriptor.lod_max_clamp, 32.0);
    }
}
