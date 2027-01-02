//! The textures of the library on the GPU, and textures for intermediate results.

mod attachments;
mod bind_groups;
mod blit;
mod depth;
mod format;
mod pool;
mod sampler;
mod scratch;
mod screens;
#[cfg(all(target_arch = "wasm32", feature = "video"))]
mod video;
mod views;

use std::collections::HashSet;

use rpixi_core::interface::{
    AlphaMode, Pending, RenderError, Revision, SamplerStyle, ScaleMode, TextureContent,
    TextureDescriptor, TextureFormat, TextureId, TextureLibrary, TextureRegion, TextureShape,
    TextureSource,
};

pub(crate) use bind_groups::TextureBindGroups;
pub(crate) use blit::Blitter;
use blit::{MIPMAP_USAGES, subresource};
pub use format::gpu_format;
pub use pool::{PoolRequest, TexturePool};
pub use rpixi_core::interface::texel_range_regions;
use sampler::Samplers;
pub(crate) use scratch::ScratchPool;
pub use screens::ScreenSizes;
#[cfg(all(target_arch = "wasm32", feature = "video"))]
pub use video::WebVideo;
use views::Views;

use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::owner::PerOwner;
use crate::registry::{GpuResources, Handle, TextureBinding};
use crate::stats::RenderStats;
use crate::target::{Attachments, sample_count};

/// Names a view together with its sampler. Whoever caches bind groups compares it: it changes with either of them, and
/// is never used twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BindingKey(u32);

impl BindingKey {
    pub const fn number(self) -> u64 {
        self.0 as u64
    }
}

/// What the batcher has to know about a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextureState {
    pub key: BindingKey,
    /// Whether colors are not multiplied by alpha, which needs other blend equations.
    pub straight: bool,
    /// Whether shaders can sample it like an image: two dimensions, filterable, without comparison.
    pub batchable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Allocation {
    size: wgpu::Extent3d,
    dimension: wgpu::TextureDimension,
    binding_dimension: Option<wgpu::TextureViewDimension>,
    alternate_format: Option<wgpu::TextureFormat>,
    format: wgpu::TextureFormat,
    mip_level_count: u32,
    usage: wgpu::TextureUsages,
}

struct Entry {
    /// `None` if the texture belongs to the application.
    handle: Option<Handle<wgpu::Texture>>,
    texture: wgpu::Texture,
    allocation: Allocation,
    binding: TextureBinding,
    /// Created lazily and tied to this allocation.
    views: Option<Box<Views>>,
    state: TextureState,
    style: SamplerStyle,
    seen: Revision,
    /// Whether the library can supply the image again after a collection.
    replaceable: bool,
    /// Whether the first level changed after the others were computed.
    mipmaps_outdated: bool,
    /// By mipmap level and layer.
    targets: Vec<((u32, u32), Attachments)>,
}

impl Entry {
    fn release(self, resources: &mut GpuResources) {
        for (_, attachments) in self.targets {
            attachments.release(resources);
        }
        if let Some(handle) = self.handle {
            resources.release_texture(handle);
        }
    }
}

/// A buffer for pixels on their way is kept up to this size.
const KEPT_STAGING: usize = 1 << 20;

/// Everything about the textures of one library.
#[derive(Default)]
struct Copies {
    entries: IdMap<TextureId, Entry>,
    external: IdMap<TextureId, wgpu::Texture>,
    /// When it last looked for textures to free.
    released: Option<Revision>,
    /// Textures that cannot be used, each of which is only logged once.
    reported: HashSet<TextureId>,
    /// Source settings outlive an individual allocation on the device.
    retained: HashSet<TextureId>,
}

impl Copies {
    fn release(&mut self, resources: &mut GpuResources, id: TextureId) {
        if let Some(entry) = self.entries.remove(&id) {
            entry.release(resources);
        }
        self.reported.remove(&id);
    }

    /// Frees the entries for which `is_released` returns `true`.
    fn release_if(
        &mut self,
        resources: &mut GpuResources,
        is_released: impl Fn(&GpuResources, TextureId, &Entry) -> bool,
    ) {
        let released: Vec<_> = self
            .entries
            .iter()
            .filter_map(|(id, entry)| is_released(resources, *id, entry).then_some(*id))
            .collect();
        for id in released {
            self.release(resources, id);
        }
    }

    fn report(&mut self, id: TextureId, reason: impl std::fmt::Display) {
        if self.reported.insert(id) {
            log::warn!("texture {id:?} cannot be used: {reason}");
        }
    }
}

/// Copies of the textures of the libraries. A texture is uploaded when it is first used, and later only what changed.
#[derive(Default)]
pub struct TextureStore {
    copies: PerOwner<Copies>,
    white: Option<(BindingKey, TextureBinding)>,
    samplers: Samplers,
    pub(crate) blitter: Blitter,
    pub(crate) depth_copy: depth::DepthCopy,
    pub(crate) scratch: ScratchPool,
    /// Work that has to be done before anything is drawn.
    commands: Vec<wgpu::CommandBuffer>,
    /// How many passes `commands` have.
    waiting_passes: u32,
    staging: Vec<u8>,
    last_key: u32,
    /// The target of the current call. It cannot be read at the same time.
    drawn_into: [Option<TextureId>; 4],
    active_depth: Option<rpixi_core::interface::DepthStencilAttachment>,
}

impl TextureStore {
    /// Turns to the textures of a library, before anything else is done with them. Frees copies of textures that were
    /// destroyed or unloaded, and all of libraries that are gone.
    pub(crate) fn select(&mut self, resources: &mut GpuResources, library: &TextureLibrary) {
        self.copies.select(library.id(), || library.watch());
        for copies in self.copies.orphans() {
            for entry in copies.entries.into_values() {
                entry.release(resources);
            }
        }
        let copies = &mut *self.copies;
        let revision = library.release_revision();
        if copies.released.replace(revision) == Some(revision) {
            return;
        }
        copies.release_if(resources, |_, id, entry| {
            library
                .get(id)
                .is_none_or(|source| source.is_unloaded(entry.seen))
        });
        copies.external.retain(|id, _| library.contains(*id));
        copies.reported.retain(|id| library.contains(*id));
        copies.retained.retain(|id| library.contains(*id));
    }

    pub(crate) fn set_auto_gc(
        &mut self,
        resources: &mut GpuResources,
        id: TextureId,
        enabled: bool,
    ) {
        if enabled {
            self.copies.retained.remove(&id);
        } else {
            self.copies.retained.insert(id);
        }
        if let Some(handle) = self.copies.entries.get(&id).and_then(|entry| entry.handle) {
            resources.textures.set_auto_gc(handle, enabled);
        }
    }

    /// Shows `texture`, which other code draws, wherever the selected library has `id`. The id comes from
    /// [`TextureLibrary::create_target`], whose descriptor says how it is sampled. Its size should be that of
    /// `texture`. Call it again after the device was lost.
    pub(crate) fn bind_external(
        &mut self,
        resources: &mut GpuResources,
        id: TextureId,
        texture: wgpu::Texture,
    ) {
        self.copies.release(resources, id);
        self.copies.external.insert(id, texture);
    }

    /// Returns the texture if there was one.
    pub(crate) fn unbind_external(
        &mut self,
        resources: &mut GpuResources,
        id: TextureId,
    ) -> Option<wgpu::Texture> {
        let texture = self.copies.external.remove(&id)?;
        self.copies.release(resources, id);
        Some(texture)
    }

    /// Frees idle textures, except those whose content is only here.
    pub(crate) fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: f64) {
        for copies in self.copies.abandoned() {
            for entry in copies.entries.into_values() {
                entry.release(resources);
            }
        }
        for copies in self.copies.all() {
            copies.release_if(resources, |resources, _, entry| {
                entry.replaceable
                    && entry
                        .handle
                        .is_some_and(|handle| resources.textures.collectable(handle, max_idle_ms))
            });
        }
        self.depth_copy.release_idle(resources, max_idle_ms);
        self.scratch.release_idle(resources, max_idle_ms);
    }

    /// Forgets device resources while retaining the settings of live sources.
    pub(crate) fn clear(&mut self) {
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.clear();
        let mut copies = std::mem::take(&mut self.copies);
        for library in copies.all() {
            *library = Copies {
                retained: std::mem::take(&mut library.retained),
                ..Copies::default()
            };
        }
        *self = Self {
            copies,
            scratch,
            ..Self::default()
        };
    }

    /// Everything that has to be submitted before the commands that use the textures.
    pub(crate) fn take_commands(&mut self) -> std::vec::Drain<'_, wgpu::CommandBuffer> {
        self.waiting_passes = 0;
        self.commands.drain(..)
    }

    /// For a view and a sampler that do not belong to the store.
    pub(crate) fn next_key(&mut self) -> BindingKey {
        self.last_key += 1;
        BindingKey(self.last_key)
    }

    /// A white pixel, for elements without a texture.
    pub(crate) fn white(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
    ) -> (BindingKey, &TextureBinding) {
        if self.white.is_none() {
            let descriptor = wgpu::TextureDescriptor {
                label: Some("white"),
                size: wgpu::Extent3d::default(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                texture_binding_view_dimension: None,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            };
            let texture = resources.create_scratch(gpu, &descriptor);
            let layout = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            };
            let to = texture.view.texture().as_image_copy();
            gpu.queue()
                .write_texture(to, &[255; 4], layout, wgpu::Extent3d::default());
            let binding = TextureBinding {
                view: texture.view,
                sampler: self.samplers.get(gpu, &SamplerStyle::default()).1,
            };
            self.white = Some((self.next_key(), binding));
        }
        match &self.white {
            Some((key, binding)) => (*key, binding),
            None => unreachable!("it was just created"),
        }
    }

    /// The binding of the white pixel, once it exists.
    pub(crate) fn white_binding(&self) -> Option<&TextureBinding> {
        self.white.as_ref().map(|(_, binding)| binding)
    }

    /// See [`PipeContext::texture`](crate::registry::PipeContext::texture).
    pub(crate) fn binding(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        library: &TextureLibrary,
        stats: &mut RenderStats,
        id: TextureId,
    ) -> Result<Option<TextureBinding>, RenderError> {
        let state = self.prepare(gpu, resources, library, stats, id);
        Ok(state.and_then(|_| {
            self.copies
                .entries
                .get(&id)
                .map(|entry| entry.binding.clone())
        }))
    }

    /// The binding of a texture that was prepared in this call.
    pub(crate) fn prepared(&self, id: TextureId) -> Option<&TextureBinding> {
        self.copies.entries.get(&id).map(|entry| &entry.binding)
    }

    /// A sampler together with a number that neither another one nor a [`BindingKey`] has.
    pub(crate) fn sampler(&mut self, gpu: &Gpu, style: &SamplerStyle) -> (u64, wgpu::Sampler) {
        let (number, sampler) = self.samplers.get(gpu, style);
        (u64::from(number) | 1 << 63, sampler)
    }

    /// Uploads what is new. `None` if the texture does not exist or cannot be used now.
    pub(crate) fn prepare(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        library: &TextureLibrary,
        stats: &mut RenderStats,
        id: TextureId,
    ) -> Option<TextureState> {
        let source = library.get(id)?;
        if self.is_attached(id) {
            self.copies
                .report(id, "it is drawn into and read at the same time");
            return None;
        }
        self.synchronize(gpu, resources, source, stats, id)?;
        let Self {
            copies,
            blitter,
            commands,
            waiting_passes,
            ..
        } = self;
        let entry = copies.entries.get_mut(&id)?;
        if std::mem::take(&mut entry.mipmaps_outdated)
            && entry.allocation.usage.contains(MIPMAP_USAGES)
            && is_filterable(gpu, &entry.texture)
        {
            blitter.mipmaps(
                gpu,
                &entry.texture,
                view_dimension(source.descriptor().shape),
                commands,
                waiting_passes,
            );
        }
        Some(entry.state)
    }

    /// Makes the copy of a texture equal to what the library has, except for mipmaps.
    fn synchronize(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        source: &TextureSource,
        stats: &mut RenderStats,
        id: TextureId,
    ) -> Option<()> {
        let descriptor = source.descriptor();
        let mut entry = self.copies.entries.get_mut(&id);
        if let Some(entry) = &mut entry
            && let Some(handle) = entry.handle
        {
            resources.textures.touch(handle);
        }
        let pending = source.pending(entry.as_ref().map(|entry| entry.seen));
        match (pending, entry) {
            (Pending::Nothing, Some(entry)) if entry.style == descriptor.style => return Some(()),
            (Pending::Nothing, Some(_)) => {}
            (Pending::Parts(parts), Some(entry)) => {
                for (_, region) in parts {
                    upload_region(
                        gpu,
                        &entry.texture,
                        source,
                        region,
                        &mut self.staging,
                        stats,
                    );
                }
                entry.seen = source.revision();
                entry.mipmaps_outdated = generates_mipmaps(descriptor);
            }
            _ => self.replace(gpu, resources, source, stats, id)?,
        }
        let entry = self.copies.entries.get(&id)?;
        if entry.style != descriptor.style {
            let format = entry.texture.format();
            let style = texture_style(descriptor.style, format);
            let (_, sampler) = self.samplers.get(gpu, &style);
            let key = self.next_key();
            let entry = self.copies.entries.get_mut(&id)?;
            entry.binding.sampler = sampler;
            entry.style = descriptor.style;
            entry.state.key = key;
            entry.state.batchable = is_batchable(gpu, &entry.texture, descriptor);
        }
        Some(())
    }

    /// Uploads everything, into a new texture if the old one does not fit.
    fn replace(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        source: &TextureSource,
        stats: &mut RenderStats,
        id: TextureId,
    ) -> Option<()> {
        let descriptor = source.descriptor();
        let external = self.copies.external.get(&id).cloned();
        let allocation = match &external {
            Some(texture) => Ok(allocation_of(texture)),
            None => allocation(gpu, descriptor, source.content()),
        };
        let allocation = match allocation.and_then(|allocation| {
            let format = allocation.format;
            if let Some(actual) = allocation.binding_dimension
                && actual != view_dimension(descriptor.shape)
            {
                return Err(format!(
                    "an external texture bound as {actual:?} cannot be used as {:?}",
                    descriptor.shape
                ));
            }
            if generates_mipmaps(descriptor) && format.is_depth_stencil_format() {
                return Err("cannot generate mipmaps of a depth texture".into());
            }
            if generates_mipmaps(descriptor) && integer_format(format) {
                return Err(format!("integer mipmaps must be supplied for {format:?}"));
            }
            if generates_mipmaps(descriptor) && matches!(descriptor.shape, TextureShape::D3 { .. })
            {
                let features = gpu.format_features(format);
                let filterable = wgpu::TextureFormatFeatureFlags::FILTERABLE;
                let sample = format.sample_type(None, Some(gpu.features()));
                if sample != Some(wgpu::TextureSampleType::Float { filterable: true })
                    || !features.flags.contains(filterable)
                    || !allocation.usage.contains(MIPMAP_USAGES)
                {
                    return Err(format!("cannot generate 3D mipmaps for {format:?}"));
                }
            }
            Ok(allocation)
        }) {
            Ok(allocation) => allocation,
            Err(reason) => {
                if let Some(entry) = self.copies.entries.remove(&id) {
                    entry.release(resources);
                }
                self.copies.report(id, reason);
                return None;
            }
        };
        let fits = |entry: &Entry| match &external {
            Some(texture) => entry.texture == *texture,
            None => entry.allocation == allocation,
        };
        if !self.copies.entries.get(&id).is_some_and(fits) {
            if let Some(entry) = self.copies.entries.remove(&id) {
                entry.release(resources);
            }
            let (handle, texture) = match external {
                Some(texture) => (None, texture),
                None => {
                    let handle = resources.create_texture(gpu, &allocation.descriptor(descriptor));
                    if self.copies.retained.contains(&id) {
                        resources.textures.set_auto_gc(handle, false);
                    }
                    (Some(handle), resources.textures.get(handle)?.clone())
                }
            };
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(view_dimension(descriptor.shape)),
                ..Default::default()
            });
            let style = texture_style(descriptor.style, texture.format());
            let entry = Entry {
                handle,
                views: None,
                binding: TextureBinding {
                    view,
                    sampler: self.samplers.get(gpu, &style).1,
                },
                state: TextureState {
                    key: self.next_key(),
                    straight: false,
                    batchable: is_batchable(gpu, &texture, descriptor),
                },
                texture,
                allocation,
                style: descriptor.style,
                replaceable: *source.content() != TextureContent::Gpu,
                seen: source.revision(),
                mipmaps_outdated: false,
                targets: Vec::new(),
            };
            self.copies.entries.insert(id, entry);
        }
        let entry = self.copies.entries.get_mut(&id)?;
        #[cfg(target_arch = "wasm32")]
        if let TextureContent::External(image) = source.content() {
            #[cfg(feature = "video")]
            let copy = video::upload(gpu, &entry.texture, source, image, stats);
            #[cfg(not(feature = "video"))]
            let copy = {
                _ = image;
                Err::<(), _>("external images need the video feature")
            };
            if let Err(reason) = copy {
                // Retry when the next draw finds a usable frame. Never mark a failed upload as seen.
                if let Some(entry) = self.copies.entries.remove(&id) {
                    entry.release(resources);
                }
                self.copies.report(id, reason);
                return None;
            }
            entry.mipmaps_outdated = generates_mipmaps(descriptor);
        }
        entry.seen = source.revision();
        entry.state.straight = is_straight(descriptor);
        if let TextureContent::Pixels(levels) = source.content() {
            upload_levels(
                gpu,
                &entry.texture,
                source,
                levels,
                &mut self.staging,
                stats,
            );
            entry.mipmaps_outdated = generates_mipmaps(descriptor);
        }
        Some(())
    }

    /// Lends what to draw into for one layer of a mipmap level of a texture that only exists on the GPU. Until it is
    /// given back with [`TextureStore::return_target`], the texture cannot be read.
    pub(crate) fn take_target(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        library: &TextureLibrary,
        stats: &mut RenderStats,
        (id, mip_level, layer): (TextureId, u32, u32),
    ) -> Result<Attachments, RenderError> {
        let error = || RenderError::Target(id);
        let source = library.render_color(id, mip_level, layer)?;
        let descriptor = source.descriptor();
        self.synchronize(gpu, resources, source, stats, id)
            .ok_or_else(error)?;
        let entry = self.copies.entries.get_mut(&id).ok_or_else(error)?;
        let drawable = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if !entry.allocation.usage.contains(drawable)
            || entry.allocation.format.is_depth_stencil_format()
        {
            return Err(error());
        }
        self.drawn_into[0] = Some(id);
        if mip_level == 0 {
            entry.mipmaps_outdated = generates_mipmaps(descriptor);
        }
        let place = (mip_level, layer);
        let known = entry.targets.iter().position(|(other, _)| *other == place);
        if let Some(position) = known {
            return Ok(entry.targets.swap_remove(position).1);
        }
        let view = subresource(&entry.texture, mip_level, layer);
        let size = descriptor.level_size(mip_level);
        let samples = sample_count(gpu, entry.allocation.format, descriptor.antialias);
        let mut attachments = Attachments::new(view, size, samples, false);
        // An integer clear value is raw data, including the fourth component.
        attachments.set_straight(
            descriptor.alpha_mode == AlphaMode::Straight || integer_format(entry.allocation.format),
        );
        // Nobody knows what the application did with its own texture.
        if entry.handle.is_none() {
            attachments.assume_content();
        }
        Ok(attachments)
    }

    pub(crate) fn return_target(
        &mut self,
        resources: &mut GpuResources,
        (id, mip_level, layer): (TextureId, u32, u32),
        mut attachments: Attachments,
    ) {
        attachments.end_draw();
        self.drawn_into = [None; 4];
        self.active_depth = None;
        if attachments.depth_only() {
            // This temporary wrapper was built from the depth image alone.
            return;
        }
        for (other, extra) in attachments.additional.drain(..) {
            self.return_target(resources, (other, mip_level, layer), extra);
        }
        match self.copies.entries.get_mut(&id) {
            Some(entry) => entry.targets.push(((mip_level, layer), attachments)),
            None => attachments.release(resources),
        }
    }

    /// The texture behind an id, after it was prepared.
    pub(crate) fn texture(&self, id: TextureId) -> Option<&wgpu::Texture> {
        self.copies.entries.get(&id).map(|entry| &entry.texture)
    }
}

const fn generates_mipmaps(descriptor: &TextureDescriptor) -> bool {
    descriptor.generate_mipmaps
        && descriptor.mip_level_count > 1
        && descriptor.format.compression().is_none()
}

/// Whether the colors on the GPU are not multiplied by alpha. That cannot be done while compressed blocks are uploaded.
const fn is_straight(descriptor: &TextureDescriptor) -> bool {
    match descriptor.alpha_mode {
        AlphaMode::Straight => true,
        AlphaMode::Premultiplied => false,
        AlphaMode::PremultiplyOnUpload => descriptor.format.compression().is_some(),
    }
}

pub(crate) const fn view_dimension(shape: TextureShape) -> wgpu::TextureViewDimension {
    match shape {
        TextureShape::D2 => wgpu::TextureViewDimension::D2,
        TextureShape::D2Array { .. } => wgpu::TextureViewDimension::D2Array,
        TextureShape::Cube => wgpu::TextureViewDimension::Cube,
        TextureShape::D3 { .. } => wgpu::TextureViewDimension::D3,
    }
}

pub(crate) fn integer_format(format: wgpu::TextureFormat) -> bool {
    matches!(
        format.sample_type(None, None),
        Some(wgpu::TextureSampleType::Uint | wgpu::TextureSampleType::Sint)
    )
}

/// Integer texels always use nearest filtering, including when the style changes after upload.
/// In particular a WebGL2 texture with a linear sampler would be incomplete even for texelFetch.
fn texture_style(mut style: SamplerStyle, format: wgpu::TextureFormat) -> SamplerStyle {
    if integer_format(format) || (format.is_depth_stencil_format() && style.compare.is_none()) {
        style.mag_filter = ScaleMode::Nearest;
        style.min_filter = ScaleMode::Nearest;
        style.mipmap_filter = ScaleMode::Nearest;
        style.max_anisotropy = 1;
        style.compare = None;
    }
    style
}

#[test]
fn integer_samplers_use_nearest_filtering_even_when_the_style_changes() {
    use rpixi_core::interface::{CompareFunction, WrapMode};
    let style = SamplerStyle {
        max_anisotropy: 8,
        compare: Some(CompareFunction::Less),
        ..SamplerStyle::new(WrapMode::Repeat, ScaleMode::Linear)
    };
    let nearest = SamplerStyle::new(WrapMode::Repeat, ScaleMode::Nearest);
    assert_eq!(
        texture_style(style, wgpu::TextureFormat::Rgba8Uint),
        nearest
    );
    assert_eq!(texture_style(style, wgpu::TextureFormat::Rg16Sint), nearest);
    assert_eq!(texture_style(style, wgpu::TextureFormat::Rgba8Unorm), style);
    assert_eq!(
        texture_style(style, wgpu::TextureFormat::Rg11b10Ufloat),
        style
    );
}

fn is_batchable(gpu: &Gpu, texture: &wgpu::Texture, descriptor: &TextureDescriptor) -> bool {
    descriptor.shape == TextureShape::D2
        && descriptor.style.compare.is_none()
        && is_filterable(gpu, texture)
}

fn is_filterable(gpu: &Gpu, texture: &wgpu::Texture) -> bool {
    if integer_format(texture.format()) {
        return false;
    }
    let filterable = wgpu::TextureFormatFeatureFlags::FILTERABLE;
    let features = gpu.format_features(texture.format());
    features.flags.contains(filterable)
}

fn allocation_of(texture: &wgpu::Texture) -> Allocation {
    Allocation {
        size: texture.size(),
        dimension: texture.dimension(),
        binding_dimension: texture.texture_binding_view_dimension(),
        // wgpu exposes no list of the alternate formats enabled on an external texture.
        alternate_format: None,
        format: texture.format(),
        mip_level_count: texture.mip_level_count(),
        usage: texture.usage(),
    }
}

impl Allocation {
    fn descriptor<'a>(&'a self, descriptor: &'a TextureDescriptor) -> wgpu::TextureDescriptor<'a> {
        wgpu::TextureDescriptor {
            label: Some(&descriptor.label)
                .filter(|label| !label.is_empty())
                .map(|label| &**label),
            size: self.size,
            mip_level_count: self.mip_level_count,
            sample_count: if self.format.is_depth_stencil_format() && descriptor.antialias {
                4
            } else {
                1
            },
            dimension: self.dimension,
            texture_binding_view_dimension: self.binding_dimension,
            format: self.format,
            usage: self.usage,
            view_formats: self.alternate_format.as_slice(),
        }
    }
}

/// What to create for a texture, or why the device cannot do it.
fn allocation(
    gpu: &Gpu,
    descriptor: &TextureDescriptor,
    content: &TextureContent,
) -> Result<Allocation, String> {
    let mut format = gpu_format(descriptor.format)
        .ok_or_else(|| format!("{:?} is not supported", descriptor.format))?;
    if gpu.is_webgl2() {
        // It has no colors that begin with blue. wgpu tries anyway, and nothing arrives.
        format = match format {
            wgpu::TextureFormat::Bgra8Unorm => wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Bgra8UnormSrgb => wgpu::TextureFormat::Rgba8UnormSrgb,
            other => other,
        };
    }
    // Without a feature, WebGL2 would still name the usages of some formats.
    if !gpu.features().contains(format.required_features()) {
        return Err(format!(
            "the GPU does not support textures in the format {:?}",
            descriptor.format
        ));
    }
    let layers = descriptor.shape.layers(0);
    let limits = gpu.limits();
    let (dimension, max_size, max_layers) = match descriptor.shape {
        TextureShape::D3 { .. } => {
            let max = limits.max_texture_dimension_3d;
            (wgpu::TextureDimension::D3, max, max)
        }
        _ => (
            wgpu::TextureDimension::D2,
            limits.max_texture_dimension_2d,
            limits.max_texture_array_layers,
        ),
    };
    let (width, height) = (descriptor.width, descriptor.height);
    if format.is_compressed() && dimension == wgpu::TextureDimension::D3 {
        return Err(format!("a 3D texture cannot have the format {format:?}"));
    }
    if width.max(height) > max_size || layers > max_layers {
        return Err(format!(
            "{width}x{height} pixels in {layers} layers are more than {max_size} and {max_layers}"
        ));
    }
    let allowed = gpu.format_features(format).allowed_usages;
    let mut usage = wgpu::TextureUsages::TEXTURE_BINDING;
    if format.is_depth_stencil_format() {
        usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
        if descriptor.antialias {
            if !gpu
                .format_features(format)
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4)
            {
                return Err(format!("cannot multisample {format:?}"));
            }
            if gpu.is_gl() {
                usage.remove(wgpu::TextureUsages::TEXTURE_BINDING);
            }
        }
    } else {
        usage |= wgpu::TextureUsages::COPY_DST;
    }
    if !allowed.contains(usage) {
        return Err(format!("{format:?} is not supported by the GPU"));
    }
    if !format.is_depth_stencil_format() {
        usage |= wgpu::TextureUsages::COPY_SRC & allowed;
    }
    // WebGPU also requires RENDER_ATTACHMENT for copyExternalImageToTexture.
    let drawn = !matches!(content, TextureContent::Pixels(_));
    if !format.is_depth_stencil_format() && (drawn || generates_mipmaps(descriptor)) {
        usage |= MIPMAP_USAGES & allowed;
    }
    Ok(Allocation {
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
        dimension,
        // WebGL2 needs the sampling target up front. Six layers alone could mean
        // either a cube or an array, and a single layer can still be an array.
        binding_dimension: Some(view_dimension(descriptor.shape)),
        alternate_format: views::alternate(gpu, format),
        format,
        mip_level_count: descriptor.mip_level_count,
        usage,
    })
}

/// What happens to pixels on their way to the GPU.
struct Conversion {
    format: TextureFormat,
    premultiplies: bool,
    swaps_red_blue: bool,
}

impl Conversion {
    fn new(descriptor: &TextureDescriptor, texture: &wgpu::Texture) -> Self {
        let format = descriptor.format;
        Self {
            format,
            premultiplies: descriptor.alpha_mode == AlphaMode::PremultiplyOnUpload
                && format::has_alpha(format),
            swaps_red_blue: gpu_format(format) != Some(texture.format()),
        }
    }

    const fn is_needed(&self) -> bool {
        self.premultiplies || self.swaps_red_blue
    }

    fn apply(&self, pixels: &mut [u8]) {
        if self.premultiplies {
            format::premultiply(self.format, pixels);
        }
        if self.swaps_red_blue {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
    }
}

fn upload_levels(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    source: &TextureSource,
    levels: &[Vec<u8>],
    staging: &mut Vec<u8>,
    stats: &mut RenderStats,
) {
    let descriptor = source.descriptor();
    let conversion = Conversion::new(descriptor, texture);
    for (mip_level, pixels) in (0..).zip(levels) {
        let (width, height) = descriptor.level_size(mip_level);
        let region = TextureRegion {
            mip_level,
            width,
            height,
            ..TextureRegion::default()
        };
        let layers = descriptor.shape.layers(mip_level);
        if conversion.is_needed() {
            staging.clear();
            staging.extend_from_slice(pixels);
            conversion.apply(staging);
            write(gpu, texture, descriptor, &region, layers, staging, stats);
        } else {
            write(gpu, texture, descriptor, &region, layers, pixels, stats);
        }
    }
    if staging.capacity() > KEPT_STAGING {
        *staging = Vec::new();
    }
}

fn upload_region(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    source: &TextureSource,
    region: &TextureRegion,
    staging: &mut Vec<u8>,
    stats: &mut RenderStats,
) {
    staging.clear();
    for row in source.rows(region) {
        staging.extend_from_slice(row);
    }
    let descriptor = source.descriptor();
    let conversion = Conversion::new(descriptor, texture);
    if conversion.is_needed() {
        conversion.apply(staging);
    }
    if !staging.is_empty() {
        write(gpu, texture, descriptor, region, 1, staging, stats);
    }
}

/// Writes tightly packed pixels to a region and as many layers after it.
fn write(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    descriptor: &TextureDescriptor,
    region: &TextureRegion,
    layers: u32,
    pixels: &[u8],
    stats: &mut RenderStats,
) {
    let block = descriptor.format.block_size();
    gpu.queue().write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: region.mip_level,
            origin: wgpu::Origin3d {
                x: region.x,
                y: region.y,
                z: region.layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(region.width.div_ceil(block.width) * block.bytes as u32),
            rows_per_image: Some(region.height.div_ceil(block.height)),
        },
        // Blocks are copied as a whole, even if a mipmap level ends within them.
        wgpu::Extent3d {
            width: region.width.next_multiple_of(block.width),
            height: region.height.next_multiple_of(block.height),
            depth_or_array_layers: layers,
        },
    );
    stats.texture_uploads += 1;
    stats.uploaded_bytes += pixels.len() as u64;
}
