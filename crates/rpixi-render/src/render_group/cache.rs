//! The textures of cached groups.
//!
//! When they are drawn again follows PixiJS v8.24.0 src/scene/container/RenderGroupSystem.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    CacheOptions, RenderGroup, RenderGroupId, RenderGroups, SamplerStyle, WrapMode,
};
use rpixi_core::shapes::Rectangle;

use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::owner::PerOwner;
use crate::registry::{GpuResources, ScratchTexture, TextureBinding};
use crate::target::{Attachments, sample_count};
use crate::texture::{BindingKey, TextureStore};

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
    /// Changes with the texture and with the sampler, but not with the content.
    pub key: BindingKey,
    pub binding: TextureBinding,
}

/// What applies to cached groups that say nothing else.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CacheDefaults {
    pub resolution: f32,
    pub antialias: bool,
}

struct Cache {
    /// With the resolution that was requested.
    options: (CacheOptions, f32),
    antialias: bool,
    /// `None` if the group has no content.
    texture: Option<(ScratchTexture, CachedImage)>,
    /// The part of the texture to draw into, in pixels.
    content: [u32; 2],
    /// Whether the texture shows the group, or at least will at the end of the call.
    is_drawn: bool,
}

#[derive(Default)]
pub(crate) struct Caches(PerOwner<IdMap<RenderGroupId, Cache>>);

impl Caches {
    /// Gives a cached group the right texture, which [`Caches::begin`] lets fill if it has to be. This comes first, because
    /// the batches around the group need to know the texture. `None` if there is nothing to show.
    pub fn prepare(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        store: &mut TextureStore,
        (id, group): (RenderGroupId, &RenderGroup),
        defaults: &CacheDefaults,
    ) -> Option<&CachedImage> {
        let options = group.cache?;
        let wanted = (options, options.resolution.unwrap_or(defaults.resolution));
        let known = self.0.get(&id);
        if !known.is_some_and(|cache| cache.is_drawn && cache.options == wanted) {
            let antialias = options.antialias.unwrap_or(defaults.antialias);
            self.replace(gpu, resources, store, (id, group), wanted, antialias);
        }
        let (texture, image) = self.0.get(&id)?.texture.as_ref()?;
        resources.textures.touch(texture.handle);
        Some(image)
    }

    /// What [`Caches::prepare`] returned.
    pub fn image(&self, id: RenderGroupId) -> Option<&CachedImage> {
        let (_, image) = self.0.get(&id)?.texture.as_ref()?;
        Some(image)
    }

    /// The texture of a group, if somebody has to draw its content now.
    pub fn begin(&mut self, gpu: &Gpu, id: RenderGroupId) -> Option<(&CachedImage, Attachments)> {
        let cache = self.0.get_mut(&id)?;
        if std::mem::replace(&mut cache.is_drawn, true) {
            return None;
        }
        let (texture, image) = cache.texture.as_ref()?;
        let size = texture.view.texture();
        let size = (size.width(), size.height());
        let samples = sample_count(gpu, FORMAT, cache.antialias);
        let mut target = Attachments::new(texture.view.clone(), size, samples, true);
        let [width, height] = cache.content;
        target.set_viewport(Some([0, 0, width, height]));
        Some((image, target))
    }

    fn replace(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        store: &mut TextureStore,
        (id, group): (RenderGroupId, &RenderGroup),
        (options, requested): (CacheOptions, f32),
        antialias: bool,
    ) {
        let old = self.0.remove(&id);
        let old_mode = old.as_ref().map(|cache| cache.options.0.scale_mode);
        let old = old.and_then(|cache| cache.texture);
        let mut bounds = group.bounds.without_matrix();
        bounds.ceil();
        let area = bounds.rectangle();
        let longest = area.width.max(area.height);
        let max = gpu.max_texture_size() as f32;
        let resolution = requested.min(max / longest);
        let is_empty = !(bounds.is_positive() && longest.is_finite() && resolution > 0.0);
        let mut cache = Cache {
            options: (options, requested),
            antialias,
            texture: None,
            content: [0; 2],
            is_drawn: is_empty,
        };
        if is_empty {
            if let Some((texture, _)) = old {
                resources.release_texture(texture.handle);
            }
            self.0.insert(id, cache);
            return;
        }

        let pixels = |length: f32| ((length * resolution).ceil() as u32).clamp(1, max as u32);
        let content = (pixels(area.width), pixels(area.height));
        // The same size as in PixiJS, because the empty rest has an effect on the last row and column of pixels.
        let size = store.scratch.optimal_size(gpu, content, resolution);
        let old = old.filter(|(texture, _)| {
            let old = texture.view.texture();
            let fits = (old.width(), old.height()) == size;
            if !fits {
                resources.release_texture(texture.handle);
            }
            fits
        });
        let same_sampler = old_mode == Some(options.scale_mode);
        let (old, old_key) = old.map(|(texture, image)| (texture, image.key)).unzip();
        let key = old_key.filter(|_| same_sampler);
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
        let image = CachedImage {
            area,
            resolution,
            uv: [
                area.width * resolution / size.0 as f32,
                area.height * resolution / size.1 as f32,
            ],
            key: key.unwrap_or_else(|| store.next_key()),
            binding: TextureBinding {
                view: texture.view.clone(),
                sampler,
            },
        };
        cache.texture = Some((texture, image));
        // PixiJS rounds up the size of the texture, but draws only up to the nearest pixel.
        let nearest = |length: f32, max: u32| ((length * resolution + 0.5) as u32).clamp(1, max);
        cache.content = [
            nearest(area.width, content.0),
            nearest(area.height, content.1),
        ];
        self.0.insert(id, cache);
    }

    pub fn remove(&mut self, resources: &mut GpuResources, id: RenderGroupId) {
        if let Some((texture, _)) = self.0.remove(&id).and_then(|cache| cache.texture) {
            resources.release_texture(texture.handle);
        }
    }

    /// Turns to the groups of a scene. Forgets those that no longer exist.
    pub fn select(&mut self, resources: &mut GpuResources, groups: &RenderGroups) {
        self.0.select(groups.id(), || groups.watch());
        for cache in self.0.orphans().flat_map(IdMap::into_values) {
            if let Some((texture, _)) = cache.texture {
                resources.release_texture(texture.handle);
            }
        }
        self.0.retain(|id, cache| {
            let keep = groups.contains(*id);
            if let Some((texture, _)) = cache.texture.as_ref().filter(|_| !keep) {
                resources.release_texture(texture.handle);
            }
            keep
        });
    }

    /// Lets every group be drawn again, for example because the call failed that should have drawn them.
    pub fn forget(&mut self, resources: &mut GpuResources) {
        for (_, cache) in self.0.all().flat_map(IdMap::drain) {
            if let Some((texture, _)) = cache.texture {
                resources.release_texture(texture.handle);
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
