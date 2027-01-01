//! Views for custom shaders. A view shares the lifetime of the texture allocation.

use rpixi_core::interface::{
    TextureAspect, TextureId, TextureShape, TextureViewDescriptor, TextureViewDimension,
};
use wgpu::{TextureAspect as Aspect, TextureFormat as Format, TextureViewDimension as Dimension};

use super::{Allocation, BindingKey, TextureStore, gpu_format, view_dimension};
use crate::gpu::Gpu;
use crate::hash::IdMap;

/// The extra format that can be enabled at creation. Both directions are useful
/// when an application stores an image in one encoding and samples it in two.
pub(super) fn alternate(gpu: &Gpu, format: Format) -> Option<Format> {
    let other = if format.has_srgb_suffix() {
        format.remove_srgb_suffix()
    } else {
        format.add_srgb_suffix()
    };
    if other == format {
        return None;
    }
    let flags = gpu.adapter().get_downlevel_capabilities().flags;
    flags
        .contains(wgpu::DownlevelFlags::VIEW_FORMATS)
        .then_some(other)
}

pub(super) type Views = IdMap<TextureViewDescriptor, ShaderView>;

#[derive(Clone)]
pub(crate) struct ShaderView {
    pub key: BindingKey,
    pub view: wgpu::TextureView,
    pub format: Format,
    pub dimension: Dimension,
}

impl TextureStore {
    /// After prepare. Each allocation has its own cache, so replacing a source also
    /// invalidates every view and gives the shader a new key for the binding.
    pub(crate) fn shader_view(
        &mut self,
        id: TextureId,
        shape: TextureShape,
        descriptor: TextureViewDescriptor,
    ) -> Result<ShaderView, String> {
        let entry = self
            .copies
            .entries
            .get(&id)
            .ok_or("texture is not prepared")?;
        if let Some(known) = entry
            .views
            .as_ref()
            .and_then(|views| views.get(&descriptor))
        {
            return Ok(known.clone());
        }
        let texture = &entry.texture;
        let resolved = resolve(
            &entry.allocation,
            shape,
            texture.texture_binding_view_dimension(),
            descriptor,
        )?;
        if texture.sample_count() != 1 {
            return Err("a multisampled texture needs a multisampled binding".into());
        }
        let view = texture.create_view(&resolved);
        let sampled = ShaderView {
            key: self.next_key(),
            view,
            format: resolved.format.unwrap(),
            dimension: resolved.dimension.unwrap(),
        };
        let entry = self
            .copies
            .entries
            .get_mut(&id)
            .ok_or("texture is not prepared")?;
        entry
            .views
            .get_or_insert_with(Default::default)
            .insert(descriptor, sampled.clone());
        Ok(sampled)
    }
}

/// Resolves the ranges before asking the device to create anything. WebGL2 can restrict
/// mip levels, but cannot bind a different dimension or a subset of an array's layers.
fn resolve(
    allocation: &Allocation,
    shape: TextureShape,
    fixed: Option<Dimension>,
    view: TextureViewDescriptor,
) -> Result<wgpu::TextureViewDescriptor<'static>, String> {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING;
    if !allocation.usage.contains(usage) {
        return Err("the texture cannot be sampled".into());
    }
    let dimension = match view.dimension {
        None => view_dimension(shape),
        Some(TextureViewDimension::D2) => Dimension::D2,
        Some(TextureViewDimension::D2Array) => Dimension::D2Array,
        Some(TextureViewDimension::Cube) => Dimension::Cube,
        Some(TextureViewDimension::D3) => Dimension::D3,
    };
    if dimension.compatible_texture_dimension() != allocation.dimension
        || fixed.is_some_and(|bound| bound != dimension)
    {
        return Err(format!(
            "cannot bind {shape:?} as a {dimension:?} view on this device"
        ));
    }
    if dimension == Dimension::Cube && allocation.size.width != allocation.size.height {
        return Err("a cube view needs square faces".into());
    }
    let aspect = match view.aspect {
        TextureAspect::All => Aspect::All,
        TextureAspect::DepthOnly => Aspect::DepthOnly,
        TextureAspect::StencilOnly => Aspect::StencilOnly,
    };
    let base = allocation.format;
    let resolved = base
        .aspect_specific_format(aspect)
        .filter(|f| !f.is_combined_depth_stencil_format())
        .ok_or_else(|| format!("cannot sample {base:?} with aspect {aspect:?}"))?;
    let format = match view.format {
        None => resolved,
        Some(requested) => gpu_format(requested)
            .filter(|format| *format == resolved || Some(*format) == allocation.alternate_format)
            .ok_or_else(|| format!("cannot view {base:?} as {requested:?} on this device"))?,
    };
    let mips = allocation.mip_level_count;
    let mip_count = view
        .mip_level_count
        .unwrap_or_else(|| mips.saturating_sub(view.base_mip_level));
    if mip_count == 0
        || view
            .base_mip_level
            .checked_add(mip_count)
            .is_none_or(|end| end > mips)
    {
        return Err("the texture view has an invalid mip range".into());
    }
    let layers = if dimension == Dimension::D3 {
        1
    } else {
        allocation.size.depth_or_array_layers
    };
    let required = match dimension {
        Dimension::D2Array => None,
        Dimension::Cube => Some(6),
        _ => Some(1),
    };
    let count = view
        .array_layer_count
        .or(required)
        .unwrap_or_else(|| layers.saturating_sub(view.base_array_layer));
    if count == 0
        || required.is_some_and(|n| n != count)
        || view
            .base_array_layer
            .checked_add(count)
            .is_none_or(|end| end > layers)
    {
        return Err("the texture view has an invalid layer range".into());
    }
    if fixed.is_some() && count != layers {
        return Err("this device cannot sample a subset of the array layers".into());
    }
    Ok(wgpu::TextureViewDescriptor {
        format: Some(format),
        dimension: Some(dimension),
        usage: Some(usage),
        aspect,
        base_mip_level: view.base_mip_level,
        mip_level_count: Some(mip_count),
        base_array_layer: view.base_array_layer,
        array_layer_count: Some(count),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rpixi_core::interface::{
        TextureFormat, TextureViewDescriptor as View, TextureViewDimension as Dim,
    };

    fn array() -> Allocation {
        Allocation {
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 8,
            },
            dimension: wgpu::TextureDimension::D2,
            binding_dimension: Some(Dimension::D2Array),
            alternate_format: Some(Format::Rgba8UnormSrgb),
            format: Format::Rgba8Unorm,
            mip_level_count: 3,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
        }
    }

    #[test]
    fn array_ranges_cannot_be_empty_overflow_or_escape_their_source() {
        let texture = array();
        let resolve_view =
            |view| resolve(&texture, TextureShape::D2Array { layers: 8 }, None, view);
        let view = View {
            base_array_layer: 2,
            base_mip_level: 1,
            ..View::default()
        };
        let full = resolve_view(view).unwrap();
        assert_eq!(full.array_layer_count, Some(6));
        assert_eq!(full.mip_level_count, Some(2));
        for value in [0, 7, u32::MAX] {
            assert!(
                resolve_view(View {
                    array_layer_count: Some(value),
                    ..view
                })
                .is_err()
            );
        }
        for value in [0, 3, u32::MAX] {
            assert!(
                resolve_view(View {
                    mip_level_count: Some(value),
                    ..view
                })
                .is_err()
            );
        }
        for base in [8, u32::MAX] {
            assert!(
                resolve_view(View {
                    base_array_layer: base,
                    ..view
                })
                .is_err()
            );
            assert!(
                resolve_view(View {
                    base_mip_level: base,
                    ..view
                })
                .is_err()
            );
        }
        for (dim, count) in [(Dim::D2, 1), (Dim::Cube, 6)] {
            let face = View {
                dimension: Some(dim),
                ..view
            };
            assert_eq!(resolve_view(face).unwrap().array_layer_count, Some(count));
            assert!(
                resolve_view(View {
                    array_layer_count: Some(2),
                    ..face
                })
                .is_err()
            );
        }
        assert!(
            resolve_view(View {
                dimension: Some(Dim::D3),
                ..view
            })
            .is_err()
        );
        assert!(
            resolve_view(View {
                aspect: TextureAspect::DepthOnly,
                ..view
            })
            .is_err()
        );
        assert!(
            resolve_view(View {
                format: Some(TextureFormat::Rgba8Uint),
                ..view
            })
            .is_err()
        );
        assert_eq!(
            resolve_view(View {
                format: Some(TextureFormat::Rgba8UnormSrgb),
                ..view
            })
            .unwrap()
            .format,
            Some(Format::Rgba8UnormSrgb)
        );
    }

    #[test]
    fn restricted_bindings_keep_the_original_layers_and_dimension() {
        let texture = array();
        let fixed = |view| {
            resolve(
                &texture,
                TextureShape::D2Array { layers: 8 },
                Some(Dimension::D2Array),
                view,
            )
        };
        let view = View {
            base_mip_level: 1,
            ..View::default()
        };
        assert!(fixed(view).is_ok());
        assert!(
            fixed(View {
                base_array_layer: 1,
                ..view
            })
            .is_err()
        );
        assert!(
            fixed(View {
                array_layer_count: Some(1),
                ..view
            })
            .is_err()
        );
        assert!(
            fixed(View {
                dimension: Some(Dim::D2),
                ..view
            })
            .is_err()
        );
        let mut volume = array();
        volume.dimension = wgpu::TextureDimension::D3;
        let check = |view| resolve(&volume, TextureShape::D3 { depth: 8 }, None, view);
        assert!(check(view).is_ok());
        assert!(
            check(View {
                base_array_layer: 1,
                ..view
            })
            .is_err()
        );
        assert!(
            check(View {
                array_layer_count: Some(8),
                ..view
            })
            .is_err()
        );
    }

    #[test]
    fn sampling_a_depth_stencil_image_selects_one_aspect() {
        let mut texture = array();
        texture.format = Format::Depth24PlusStencil8;
        texture.alternate_format = None;
        let check = |aspect| {
            resolve(
                &texture,
                TextureShape::D2Array { layers: 8 },
                None,
                View {
                    aspect,
                    ..View::default()
                },
            )
        };
        assert!(check(TextureAspect::All).is_err());
        assert_eq!(
            check(TextureAspect::DepthOnly).unwrap().format,
            Some(Format::Depth24Plus)
        );
        assert_eq!(
            check(TextureAspect::StencilOnly).unwrap().format,
            Some(Format::Stencil8)
        );
    }
}
