//! The textures of cached groups.
//!
//! When they are drawn again follows PixiJS v8.24.0 src/scene/container/RenderGroupSystem.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{CacheOptions, RenderGroupId, RenderGroups, SamplerStyle, WrapMode};
use rpixi_core::shapes::Rectangle;

use crate::batch::Pipelines;
use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::owner::PerOwner;
use crate::registry::{GpuResources, ScratchTexture};
use crate::target::{Attachments, sample_count};
use crate::texture::TextureStore;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How to show a cached group.
#[derive(Clone, Debug)]
pub(crate) struct CachedImage {
    /// What the texture covers, in the coordinates of the group.
    pub area: Rectangle,
    /// Pixels per unit. Less than requested if the texture would be too large.
    pub resolution: f32,
    /// Right and bottom of the content in texture coordinates.
    pub uv: [f32; 2],
    /// `None` if the group has no content.
    pub bind_group: Option<wgpu::BindGroup>,
}

struct Cache {
    /// With the resolution that was requested.
    options: (CacheOptions, f32),
    texture: Option<ScratchTexture>,
    image: CachedImage,
}

#[derive(Default)]
pub(crate) struct Caches(PerOwner<IdMap<RenderGroupId, Cache>>);

impl Caches {
    /// The present texture, if it is still the right one.
    pub fn get(
        &self,
        resources: &mut GpuResources,
        id: RenderGroupId,
        options: &CacheOptions,
        resolution: f32,
    ) -> Option<CachedImage> {
        let cache = self.0.get(&id)?;
        if let Some(texture) = &cache.texture {
            resources.textures.touch(texture.handle);
        }
        (cache.options == (*options, resolution)).then(|| cache.image.clone())
    }

    /// Prepares a texture for `bounds`. `None` if there is nothing to draw.
    #[expect(
        clippy::too_many_arguments,
        reason = "parts of the renderer that are borrowed separately"
    )]
    pub fn replace(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        store: &mut TextureStore,
        pipelines: &mut Pipelines,
        id: RenderGroupId,
        (options, requested, antialias): (CacheOptions, f32, bool),
        bounds: &Bounds,
    ) -> Option<(CachedImage, Attachments)> {
        let old = self.0.remove(&id).and_then(|cache| cache.texture);
        let mut bounds = bounds.without_matrix();
        bounds.ceil();
        let area = bounds.rectangle();
        let longest = area.width.max(area.height);
        let max = gpu.max_texture_size() as f32;
        let resolution = requested.min(max / longest);
        let is_empty = !(bounds.is_positive() && longest.is_finite() && resolution > 0.0);
        let mut cache = Cache {
            options: (options, requested),
            texture: None,
            image: CachedImage {
                area,
                resolution,
                uv: [1.0; 2],
                bind_group: None,
            },
        };
        if is_empty {
            if let Some(texture) = old {
                resources.release_texture(texture.handle);
            }
            self.0.insert(id, cache);
            return None;
        }

        let pixels = |length: f32| ((length * resolution).ceil() as u32).clamp(1, max as u32);
        let content = (pixels(area.width), pixels(area.height));
        // The same size as in PixiJS, because the empty rest has an effect on the last row and column of pixels.
        let size = store.scratch.optimal_size(gpu, content, resolution);
        cache.image.uv = [
            area.width * resolution / size.0 as f32,
            area.height * resolution / size.1 as f32,
        ];
        let old = old.filter(|texture| {
            let old = texture.view.texture();
            let fits = (old.width(), old.height()) == size;
            if !fits {
                resources.release_texture(texture.handle);
            }
            fits
        });
        let texture = old.unwrap_or_else(|| {
            let descriptor = wgpu::TextureDescriptor {
                label: Some("cached group"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            };
            resources.create_scratch(gpu, &descriptor)
        });
        let style = SamplerStyle::new(WrapMode::ClampToEdge, options.scale_mode);
        let (_, sampler) = store.sampler(gpu, &style);
        cache.image.bind_group = Some(pipelines.bind_image(gpu, &texture.view, &sampler));
        let samples = sample_count(gpu, FORMAT, antialias);
        let mut target = Attachments::new(texture.view.clone(), size, samples, true);
        // PixiJS rounds up the size of the texture, but draws only up to the nearest pixel.
        let nearest = |length: f32, max: u32| ((length * resolution + 0.5) as u32).clamp(1, max);
        let width = nearest(area.width, content.0);
        let height = nearest(area.height, content.1);
        target.set_viewport(Some([0, 0, width, height]));
        cache.texture = Some(texture);
        let image = cache.image.clone();
        self.0.insert(id, cache);
        Some((image, target))
    }

    pub fn remove(&mut self, resources: &mut GpuResources, id: RenderGroupId) {
        if let Some(texture) = self.0.remove(&id).and_then(|cache| cache.texture) {
            resources.release_texture(texture.handle);
        }
    }

    /// Turns to the groups of a scene. Forgets those that no longer exist.
    pub fn select(&mut self, resources: &mut GpuResources, groups: &RenderGroups) {
        self.0.select(groups.id(), || groups.watch());
        for cache in self.0.orphans().flat_map(IdMap::into_values) {
            if let Some(texture) = cache.texture {
                resources.release_texture(texture.handle);
            }
        }
        self.0.retain(|id, cache| {
            let keep = groups.contains(*id);
            if let Some(texture) = cache.texture.as_ref().filter(|_| !keep) {
                resources.release_texture(texture.handle);
            }
            keep
        });
    }

    /// Lets every group be drawn again, for example because the call failed that should have drawn them.
    pub fn forget(&mut self, resources: &mut GpuResources) {
        for (_, cache) in self.0.all().flat_map(IdMap::drain) {
            if let Some(texture) = cache.texture {
                resources.release_texture(texture.handle);
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
