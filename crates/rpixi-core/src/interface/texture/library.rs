use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Weak;

use slotmap::SlotMap;

use super::{
    AlphaMode, AttachmentSet, AttachmentSetId, SamplerStyle, Texture, TextureFormat, TextureLayout,
    TextureShape,
};
#[cfg(target_arch = "wasm32")]
use crate::interface::Payload;
use crate::interface::group::Identity;
use crate::interface::revision::ChangeLog;
use crate::interface::{ContentId, Pending, Revision, TextureId};
use crate::math::Point;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TextureError {
    #[error("there is no texture {0:?}")]
    Unknown(TextureId),
    #[error("a texture cannot be {width}x{height} pixels in the shape {shape:?}")]
    Size {
        width: u32,
        height: u32,
        shape: TextureShape,
    },
    #[error(
        "a texture in the format {format:?} consists of whole blocks of {}x{} pixels, {width}x{height} pixels do not",
        format.block_size().width, format.block_size().height
    )]
    Blocks {
        width: u32,
        height: u32,
        format: TextureFormat,
    },
    #[error("a texture cannot have the resolution {0}")]
    Resolution(f32),
    #[error("a 3D texture cannot be multisampled")]
    MultisampledVolume,
    #[error("depth and stencil need a GPU-only 2D target without automatic mipmaps")]
    DepthStencil,
    #[error("{expected} bytes expected, got {actual}")]
    DataLength { expected: usize, actual: usize },
    #[error("{expected} mipmap levels expected, got {actual}")]
    MipLevels { expected: u32, actual: usize },
    #[error("{0:?} is not inside the texture or splits a compressed block")]
    Region(TextureRegion),
    #[error("mip level {mip_level} has no uncompressed {format:?} texels in the library")]
    TexelLevel {
        mip_level: u32,
        format: TextureFormat,
    },
    #[cfg(target_arch = "wasm32")]
    #[error("an external image needs a single RGBA8 layer with any mipmaps generated on upload")]
    ExternalImage,
    #[cfg_attr(target_arch = "wasm32", error("the library holds no pixels of {0:?}"))]
    #[cfg_attr(
        not(target_arch = "wasm32"),
        error("the library holds no pixels of {0:?}, only the GPU does")
    )]
    NoPixels(TextureId),
}

/// Everything about a texture except its pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureDescriptor {
    pub label: String,
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Pixels per logical unit.
    pub resolution: f32,
    pub format: TextureFormat,
    pub alpha_mode: AlphaMode,
    pub shape: TextureShape,
    pub mip_level_count: u32,
    /// Lets the renderer compute the levels after the first one. Supply compressed and integer levels explicitly.
    pub generate_mipmaps: bool,
    /// Lets the renderer draw into the texture with multisampling. Unavailable for 3D textures.
    pub antialias: bool,
    pub style: SamplerStyle,
}

impl TextureDescriptor {
    /// An 8-bit RGBA texture with straight alpha and linear filtering.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            label: String::new(),
            width,
            height,
            resolution: 1.0,
            format: TextureFormat::default(),
            alpha_mode: AlphaMode::default(),
            shape: TextureShape::default(),
            mip_level_count: 1,
            generate_mipmaps: false,
            antialias: false,
            style: SamplerStyle::default(),
        }
    }

    /// Defaults for a pixel buffer, matching PixiJS `BufferImageSource`.
    /// Integer data and images with more than one layer or slice use
    /// [`AlphaMode::Straight`]. A one-layer RGBA array still premultiplies on
    /// upload. Set `alpha_mode` after construction to override the default.
    /// Integer channels are always uploaded verbatim.
    ///
    /// Supply every layer to [`TextureLibrary::create`]. For empty GPU storage,
    /// pass the descriptor to [`TextureLibrary::create_target`] instead.
    ///
    /// ```
    /// use rpixi_core::interface::{AlphaMode, TextureDescriptor, TextureFormat, TextureShape};
    /// let shape = TextureShape::D2Array { layers: 2 };
    /// let mut desc = TextureDescriptor::buffer(8, 8, shape, TextureFormat::Rgba8Unorm);
    /// assert_eq!(desc.alpha_mode, AlphaMode::Straight);
    /// desc.alpha_mode = AlphaMode::PremultiplyOnUpload;
    /// ```
    pub fn buffer(width: u32, height: u32, shape: TextureShape, format: TextureFormat) -> Self {
        use TextureFormat::*;
        let integer = matches!(
            format,
            R8Uint
                | R8Sint
                | Rg8Uint
                | Rg8Sint
                | Rgba8Uint
                | Rgba8Sint
                | R16Uint
                | R16Sint
                | Rg16Uint
                | Rg16Sint
                | Rgba16Uint
                | Rgba16Sint
                | R32Uint
                | R32Sint
                | Rg32Uint
                | Rg32Sint
                | Rgba32Uint
                | Rgba32Sint
        );
        Self {
            shape,
            format,
            alpha_mode: if integer || shape.layers(0) > 1 {
                AlphaMode::Straight
            } else {
                AlphaMode::PremultiplyOnUpload
            },
            ..Self::new(width, height)
        }
    }

    /// Size of a mipmap level in pixels.
    pub fn level_size(&self, mip_level: u32) -> (u32, u32) {
        let shrink = |size: u32| size.checked_shr(mip_level).unwrap_or(0).max(1);
        (shrink(self.width), shrink(self.height))
    }

    /// Bytes of a mipmap level with all of its layers.
    fn level_length(&self, mip_level: u32) -> Option<usize> {
        let (width, height) = self.level_size(mip_level);
        self.format
            .block_size()
            .byte_length(width, height)?
            .checked_mul(self.shape.layers(mip_level) as usize)
    }

    #[cfg(target_arch = "wasm32")]
    fn check_external_image(&self) -> Result<(), TextureError> {
        self.check()?;
        if self.format != TextureFormat::Rgba8Unorm
            || self.shape != TextureShape::D2
            || self.mip_level_count > 1 && !self.generate_mipmaps
        {
            return Err(TextureError::ExternalImage);
        }
        Ok(())
    }

    fn check(&self) -> Result<(), TextureError> {
        let Self {
            width,
            height,
            shape,
            resolution,
            ..
        } = *self;
        let fits = width > 0
            && height > 0
            && shape != (TextureShape::D2Array { layers: 0 })
            && shape != (TextureShape::D3 { depth: 0 })
            && (shape != TextureShape::Cube || width == height)
            && self.level_length(0).is_some();
        if !fits {
            return Err(TextureError::Size {
                width,
                height,
                shape,
            });
        }
        // Graphics APIs want this of the first level only. The others are cut off.
        let block = self.format.block_size();
        if !(width.is_multiple_of(block.width) && height.is_multiple_of(block.height)) {
            return Err(TextureError::Blocks {
                width,
                height,
                format: self.format,
            });
        }
        if !(resolution.is_finite() && resolution > 0.0) {
            return Err(TextureError::Resolution(resolution));
        }
        if self.antialias && matches!(shape, TextureShape::D3 { .. }) {
            return Err(TextureError::MultisampledVolume);
        }
        if self.format == TextureFormat::Depth24PlusStencil8
            && (shape != TextureShape::D2
                || self.generate_mipmaps
                || self.antialias && self.mip_level_count > 1)
        {
            return Err(TextureError::DepthStencil);
        }
        let largest = match shape {
            TextureShape::D3 { depth } => width.max(height).max(depth),
            _ => width.max(height),
        };
        let expected = largest.ilog2() + 1;
        if !(1..=expected).contains(&self.mip_level_count) {
            return Err(TextureError::MipLevels {
                expected,
                actual: self.mip_level_count as usize,
            });
        }
        Ok(())
    }

    fn check_pixels(&self, levels: &[Vec<u8>]) -> Result<(), TextureError> {
        if self.format == TextureFormat::Depth24PlusStencil8 {
            return Err(TextureError::DepthStencil);
        }
        // Nobody can draw into compressed textures.
        let generated =
            self.generate_mipmaps && self.format.compression().is_none() && levels.len() == 1;
        if levels.len() != self.mip_level_count as usize && !generated {
            return Err(TextureError::MipLevels {
                expected: self.mip_level_count,
                actual: levels.len(),
            });
        }
        for (level, pixels) in (0..).zip(levels) {
            let expected = self.level_length(level).unwrap_or(usize::MAX);
            if pixels.len() != expected {
                return Err(TextureError::DataLength {
                    expected,
                    actual: pixels.len(),
                });
            }
        }
        Ok(())
    }
}

/// A rectangle of pixels in one layer of one mipmap level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextureRegion {
    pub mip_level: u32,
    pub layer: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// A browser image known to the renderer. Identity is independent of its
/// changing frames. Each refresh advances the texture revision.
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Debug)]
pub struct ExternalImage(Payload);

#[cfg(target_arch = "wasm32")]
impl ExternalImage {
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.get()
    }
}

#[cfg(target_arch = "wasm32")]
impl PartialEq for ExternalImage {
    fn eq(&self, other: &Self) -> bool {
        self.0.same_as(&other.0)
    }
}

#[cfg(target_arch = "wasm32")]
impl Eq for ExternalImage {}

/// Where the pixels of a texture are.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextureContent {
    /// One tightly packed buffer per mipmap level, layer after layer. Renderers upload them when they
    /// first need the texture, and again after the device was lost.
    Pixels(Vec<Vec<u8>>),
    /// An image to copy on demand, such as an HTML video frame.
    #[cfg(target_arch = "wasm32")]
    External(ExternalImage),
    /// Only on the GPU: a render target, or a texture the application hands to the renderer. The
    /// content is gone when the device is lost.
    Gpu,
}

/// A texture as the library holds it.
#[derive(Clone, Debug)]
pub struct TextureSource {
    descriptor: TextureDescriptor,
    content: TextureContent,
    log: ChangeLog<TextureRegion>,
    unloaded: Option<Revision>,
}

impl TextureSource {
    pub const fn descriptor(&self) -> &TextureDescriptor {
        &self.descriptor
    }

    pub const fn content(&self) -> &TextureContent {
        &self.content
    }

    /// What a renderer remembers after an upload and passes to [`TextureSource::pending`] later.
    pub fn revision(&self) -> Revision {
        self.log.revision()
    }

    /// What to upload for a renderer that has uploaded `seen`, or nothing yet. `Everything` also stands
    /// for a new size or format.
    pub fn pending(&self, seen: Option<Revision>) -> Pending<'_, TextureRegion> {
        self.log.since(seen)
    }

    /// Whether a copy that was uploaded at `seen` should be freed.
    pub fn is_unloaded(&self, seen: Revision) -> bool {
        self.unloaded.is_some_and(|unloaded| unloaded > seen)
    }

    /// The bytes of a region, one tightly packed row of blocks at a time. Empty for regions outside the
    /// texture and for textures without pixels.
    pub fn rows(&self, region: &TextureRegion) -> impl Iterator<Item = &[u8]> {
        self.row_ranges(region)
            .into_iter()
            .flatten()
            .filter_map(move |range| match &self.content {
                TextureContent::Pixels(levels) => levels.get(region.mip_level as usize)?.get(range),
                _ => None,
            })
    }

    fn row_ranges(
        &self,
        region: &TextureRegion,
    ) -> Option<impl Iterator<Item = std::ops::Range<usize>> + use<>> {
        let (width, height) = self.descriptor.level_size(region.mip_level);
        let right = region.x.checked_add(region.width)?;
        let bottom = region.y.checked_add(region.height)?;
        let block = self.descriptor.format.block_size();
        let aligned = region.x.is_multiple_of(block.width)
            && region.y.is_multiple_of(block.height)
            && (right.is_multiple_of(block.width) || right == width)
            && (bottom.is_multiple_of(block.height) || bottom == height);
        let inside = region.width > 0
            && region.height > 0
            && right <= width
            && bottom <= height
            && region.layer < self.descriptor.shape.layers(region.mip_level)
            && region.mip_level < self.descriptor.mip_level_count;
        if !(aligned && inside) {
            return None;
        }
        // `check` made sure that a whole level does not overflow.
        let stride = width.div_ceil(block.width) as usize * block.bytes;
        let layer = stride * height.div_ceil(block.height) as usize * region.layer as usize;
        let start = layer + (region.x / block.width) as usize * block.bytes;
        let length = region.width.div_ceil(block.width) as usize * block.bytes;
        let rows = (region.y / block.height) as usize..bottom.div_ceil(block.height) as usize;
        Some(rows.map(move |row| {
            let first = start + row * stride;
            first..first + length
        }))
    }
}

/// Owns all textures of an application. Its ids are the only textures that the scene, the assets and the
/// views know.
///
/// The library keeps the pixels. Renderers read them when they first draw a texture, compare revisions
/// to upload only what changed, and start over after the device was lost.
#[derive(Debug)]
pub struct TextureLibrary {
    identity: Identity,
    sources: SlotMap<TextureId, TextureSource>,
    pub(super) attachments: HashMap<AttachmentSetId, AttachmentSet>,
    last_sizes: LastSizes,
    /// Textures that got another size or were destroyed.
    layouts: ChangeLog<TextureId>,
    release_revision: Revision,
    /// The textures that a view looks at, see [`TextureLibrary::track`].
    tracking: Cell<bool>,
    tracked: RefCell<Vec<TextureId>>,
}

/// The sizes of the textures that were destroyed last.
#[derive(Debug, Default)]
struct LastSizes {
    sizes: HashMap<TextureId, Point>,
    /// The oldest first.
    order: VecDeque<TextureId>,
}

impl LastSizes {
    const LIMIT: usize = 4096;

    fn add(&mut self, id: TextureId, size: Point) {
        if self.order.len() == Self::LIMIT
            && let Some(oldest) = self.order.pop_front()
        {
            self.sizes.remove(&oldest);
        }
        self.order.push_back(id);
        self.sizes.insert(id, size);
    }
}

impl Default for TextureLibrary {
    fn default() -> Self {
        Self {
            identity: Identity::default(),
            sources: SlotMap::with_key(),
            attachments: HashMap::new(),
            last_sizes: LastSizes::default(),
            layouts: ChangeLog::new(),
            release_revision: Revision::next(),
            tracking: Cell::new(false),
            tracked: RefCell::new(Vec::new()),
        }
    }
}

impl TextureLibrary {
    /// Every library has another one. The ids of its textures mean nothing to others, so renderers have to compare it
    /// before they use their copy of a texture.
    pub fn id(&self) -> ContentId {
        self.identity.id()
    }

    /// Lets renderers notice that the library is gone, and with it all of its textures.
    pub fn watch(&self) -> Weak<ContentId> {
        self.identity.watch()
    }

    /// Adds a texture with its first mipmap level.
    pub fn create(
        &mut self,
        descriptor: TextureDescriptor,
        pixels: Vec<u8>,
    ) -> Result<TextureId, TextureError> {
        self.create_with_mipmaps(descriptor, vec![pixels])
    }

    pub fn create_with_mipmaps(
        &mut self,
        descriptor: TextureDescriptor,
        levels: Vec<Vec<u8>>,
    ) -> Result<TextureId, TextureError> {
        descriptor.check()?;
        descriptor.check_pixels(&levels)?;
        Ok(self.add(descriptor, TextureContent::Pixels(levels)))
    }

    /// Adds a browser image that the renderer can upload directly.
    /// The renderer defines which payloads it accepts.
    #[cfg(target_arch = "wasm32")]
    pub fn create_external_image(
        &mut self,
        descriptor: TextureDescriptor,
        image: Payload,
    ) -> Result<TextureId, TextureError> {
        descriptor.check_external_image()?;
        Ok(self.add(descriptor, TextureContent::External(ExternalImage(image))))
    }

    /// Marks a new frame for upload when a renderer next uses this texture.
    #[cfg(target_arch = "wasm32")]
    pub fn set_external_image(
        &mut self,
        id: TextureId,
        width: u32,
        height: u32,
        image: Payload,
    ) -> Result<(), TextureError> {
        let source = self.source(id)?;
        if source.content == TextureContent::Gpu {
            return Err(TextureError::NoPixels(id));
        }
        if (source.descriptor.width, source.descriptor.height) == (width, height)
            && let TextureContent::External(current) = &source.content
            && current.0.same_as(&image)
        {
            self.source_mut(id)?.log.everything_changed();
            return Ok(());
        }
        let descriptor = source.descriptor.resized(width, height);
        descriptor.check_external_image()?;
        self.apply(
            id,
            descriptor,
            Some(TextureContent::External(ExternalImage(image))),
        )
    }

    /// Adds a texture whose content only exists on the GPU, for example to render into.
    /// An integer attachment needs a custom shader with matching signed or unsigned outputs.
    pub fn create_target(
        &mut self,
        descriptor: TextureDescriptor,
    ) -> Result<TextureId, TextureError> {
        descriptor.check()?;
        Ok(self.add(descriptor, TextureContent::Gpu))
    }

    fn add(&mut self, descriptor: TextureDescriptor, content: TextureContent) -> TextureId {
        self.sources.insert(TextureSource {
            descriptor,
            content,
            log: ChangeLog::new(),
            unloaded: None,
        })
    }

    /// Whether the texture existed. Whatever still refers to it is not drawn any more.
    pub fn destroy(&mut self, id: TextureId) -> bool {
        let Some(source) = self.sources.remove(id) else {
            return false;
        };
        self.last_sizes.add(id, source.descriptor.size());
        self.layouts.part_changed(id);
        self.release_revision = Revision::next();
        true
    }

    /// Asks renderers to free their copy. They upload the texture again when they next need it.
    pub fn unload(&mut self, id: TextureId) -> Result<(), TextureError> {
        let unloaded = Revision::next();
        self.source_mut(id)?.unloaded = Some(unloaded);
        self.release_revision = unloaded;
        Ok(())
    }

    /// Overwrites a part of the texture with tightly packed rows. The id stays the same.
    pub fn write(
        &mut self,
        id: TextureId,
        region: TextureRegion,
        data: &[u8],
    ) -> Result<(), TextureError> {
        let source = self.source_mut(id)?;
        let rows = source
            .row_ranges(&region)
            .ok_or(TextureError::Region(region))?;
        let TextureContent::Pixels(levels) = &mut source.content else {
            return Err(TextureError::NoPixels(id));
        };
        let pixels = levels
            .get_mut(region.mip_level as usize)
            .ok_or(TextureError::Region(region))?;
        let block = source.descriptor.format.block_size();
        let expected = block
            .byte_length(region.width, region.height)
            .unwrap_or(usize::MAX);
        if data.len() != expected {
            return Err(TextureError::DataLength {
                expected,
                actual: data.len(),
            });
        }
        let row_length = region.width.div_ceil(block.width) as usize * block.bytes;
        for (range, row) in rows.zip(data.chunks_exact(row_length)) {
            if let Some(target) = pixels.get_mut(range) {
                target.copy_from_slice(row);
            }
        }
        source.log.part_changed(region);
        Ok(())
    }

    /// Writes uncompressed texels in row order across layers or depth slices of one mip level.
    /// As in PixiJS `BufferImageSource.update(start, end)`, the end is exclusive and the range
    /// stops at the last texel. An empty or reversed range needs no bytes and changes nothing.
    ///
    /// Supply exactly the bytes of the clipped range. Use [`Self::write`] for compressed blocks.
    pub fn write_texels(
        &mut self,
        id: TextureId,
        mip_level: u32,
        range: std::ops::Range<usize>,
        data: &[u8],
    ) -> Result<(), TextureError> {
        let source = self.source_mut(id)?;
        let TextureContent::Pixels(levels) = &mut source.content else {
            return Err(TextureError::NoPixels(id));
        };
        let format = source.descriptor.format;
        let pixels = levels
            .get_mut(mip_level as usize)
            .filter(|_| format.compression().is_none())
            .ok_or(TextureError::TexelLevel { mip_level, format })?;
        let bytes = format.block_size().bytes;
        // Clip before multiplication so even usize::MAX as the end cannot overflow.
        let end = range.end.min(pixels.len() / bytes);
        let start = range.start.min(end);
        let target = &mut pixels[start * bytes..end * bytes];
        if target.len() != data.len() {
            return Err(TextureError::DataLength {
                expected: target.len(),
                actual: data.len(),
            });
        }
        target.copy_from_slice(data);
        let (width, height) = source.descriptor.level_size(mip_level);
        let layers = source.descriptor.shape.layers(mip_level);
        for mut region in
            super::texel_range_regions(start as u64, end as u64, width, height, layers)
        {
            region.mip_level = mip_level;
            source.log.part_changed(region);
        }
        Ok(())
    }

    /// Replaces all pixels and, if it differs, the size. Mipmap levels after the first one are only
    /// possible if the renderer generates them.
    pub fn replace(
        &mut self,
        id: TextureId,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) -> Result<(), TextureError> {
        let source = self.source(id)?;
        if source.content == TextureContent::Gpu {
            return Err(TextureError::NoPixels(id));
        }
        let descriptor = source.descriptor.resized(width, height);
        descriptor.check()?;
        let levels = vec![pixels];
        descriptor.check_pixels(&levels)?;
        self.apply(id, descriptor, Some(TextureContent::Pixels(levels)))
    }

    /// Changes the size of a texture that only exists on the GPU and drops its content.
    pub fn resize_target(
        &mut self,
        id: TextureId,
        width: u32,
        height: u32,
    ) -> Result<(), TextureError> {
        let source = self.source(id)?;
        let descriptor = source.descriptor.resized(width, height);
        descriptor.check()?;
        if source.content != TextureContent::Gpu {
            return Err(TextureError::DataLength {
                expected: descriptor.level_length(0).unwrap_or(usize::MAX),
                actual: 0,
            });
        }
        self.apply(id, descriptor, None)
    }

    pub fn set_resolution(&mut self, id: TextureId, resolution: f32) -> Result<(), TextureError> {
        let mut descriptor = self.source(id)?.descriptor.clone();
        descriptor.resolution = resolution;
        descriptor.check()?;
        self.source_mut(id)?.descriptor = descriptor;
        self.layouts.part_changed(id);
        Ok(())
    }

    pub fn set_style(&mut self, id: TextureId, style: SamplerStyle) -> Result<(), TextureError> {
        self.source_mut(id)?.descriptor.style = style;
        Ok(())
    }

    pub fn set_alpha_mode(&mut self, id: TextureId, mode: AlphaMode) -> Result<(), TextureError> {
        let source = self.source_mut(id)?;
        if source.descriptor.alpha_mode != mode {
            source.descriptor.alpha_mode = mode;
            source.log.everything_changed();
        }
        Ok(())
    }

    fn apply(
        &mut self,
        id: TextureId,
        descriptor: TextureDescriptor,
        content: Option<TextureContent>,
    ) -> Result<(), TextureError> {
        let source = self.source_mut(id)?;
        let resized = source.descriptor != descriptor;
        source.descriptor = descriptor;
        if let Some(content) = content {
            source.content = content;
        }
        source.log.everything_changed();
        if resized {
            self.layouts.part_changed(id);
        }
        Ok(())
    }

    pub fn contains(&self, id: TextureId) -> bool {
        self.sources.contains_key(id)
    }

    pub fn get(&self, id: TextureId) -> Option<&TextureSource> {
        if self.tracking.get() {
            let mut tracked = self.tracked.borrow_mut();
            if !tracked.contains(&id) {
                tracked.push(id);
            }
        }
        self.sources.get(id)
    }

    /// Width and height in logical units.
    pub fn size(&self, id: TextureId) -> Option<Point> {
        Some(self.get(id)?.descriptor().size())
    }

    /// The size that a destroyed texture had, in logical units. What shows it keeps its size, as in PixiJS.
    ///
    /// The library forgets it after 4,096 more textures were destroyed, because applications can make new ones in every
    /// frame.
    pub fn last_size(&self, id: TextureId) -> Option<Point> {
        self.last_sizes.sizes.get(&id).copied()
    }

    /// The frame and texture coordinates for the current size of the source. `None` if the source is
    /// gone.
    pub fn layout(&self, texture: &Texture) -> Option<TextureLayout> {
        let size = self.size(texture.source())?;
        Some(TextureLayout::new(&texture.frame(), size.x, size.y))
    }

    pub fn iter(&self) -> impl Iterator<Item = (TextureId, &TextureSource)> {
        self.sources.iter()
    }

    pub fn len(&self) -> usize {
        self.sources.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    /// Changes when a texture got another size or was destroyed.
    pub fn layout_revision(&self) -> Revision {
        self.layouts.revision()
    }

    /// The textures that got another size or were destroyed since the revision `seen`.
    pub fn pending_layouts(&self, seen: Revision) -> Pending<'_, TextureId> {
        self.layouts.since(Some(seen))
    }

    /// Changes when a texture was destroyed or unloaded. Renderers then look for copies to free.
    pub const fn release_revision(&self) -> Revision {
        self.release_revision
    }

    /// Starts to remember which textures are looked at. This is how the core finds out on which ones a view
    /// depends.
    pub(crate) fn track(&self) {
        self.tracking.set(true);
        self.tracked.borrow_mut().clear();
    }

    /// Stops remembering and adds what was looked at to `ids`.
    pub(crate) fn finish_tracking(&self, ids: &mut Vec<TextureId>) {
        self.tracking.set(false);
        for id in self.tracked.borrow_mut().drain(..) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }

    fn source(&self, id: TextureId) -> Result<&TextureSource, TextureError> {
        self.sources.get(id).ok_or(TextureError::Unknown(id))
    }

    fn source_mut(&mut self, id: TextureId) -> Result<&mut TextureSource, TextureError> {
        self.sources.get_mut(id).ok_or(TextureError::Unknown(id))
    }
}

impl TextureDescriptor {
    /// Width and height in logical units.
    fn size(&self) -> Point {
        Point::new(
            self.width as f32 / self.resolution,
            self.height as f32 / self.resolution,
        )
    }

    /// Mipmaps are clamped to what the new size allows.
    fn resized(&self, width: u32, height: u32) -> Self {
        let levels = width.max(height).max(1).ilog2() + 1;
        Self {
            width,
            height,
            mip_level_count: self.mip_level_count.min(levels),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interface::AstcBlock;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn descriptor(width: u32, height: u32) -> TextureDescriptor {
        TextureDescriptor::new(width, height)
    }

    fn region(x: u32, y: u32, width: u32, height: u32) -> TextureRegion {
        TextureRegion {
            x,
            y,
            width,
            height,
            ..TextureRegion::default()
        }
    }

    #[test]
    fn buffer_alpha_defaults_follow_the_format_and_layer_count() {
        use TextureFormat::{R8Sint, Rgba8Unorm, Rgba32Uint};
        use TextureShape::{Cube, D2, D2Array, D3};
        let mut library = TextureLibrary::default();
        for shape in [
            D2,
            D2Array { layers: 1 },
            D2Array { layers: 2 },
            D3 { depth: 1 },
            D3 { depth: 2 },
            Cube,
        ] {
            for format in [Rgba8Unorm, Rgba32Uint, R8Sint] {
                let mut desc = TextureDescriptor::buffer(2, 2, shape, format);
                let expected = if format == Rgba8Unorm && shape.layers(0) == 1 {
                    AlphaMode::PremultiplyOnUpload
                } else {
                    AlphaMode::Straight
                };
                assert_eq!(desc.alpha_mode, expected);
                assert_eq!(
                    desc.level_length(0),
                    Some(4 * format.block_size().bytes * shape.layers(0) as usize)
                );
                desc.alpha_mode = AlphaMode::PremultiplyOnUpload;
                let id = library.create_target(desc.clone()).unwrap();
                assert_eq!(library.get(id).unwrap().descriptor(), &desc);
            }
        }
    }

    #[test]
    fn volumes_shrink_along_all_three_axes_and_cannot_be_multisampled() {
        let mut library = TextureLibrary::default();
        let mut volume = TextureDescriptor {
            shape: TextureShape::D3 { depth: 9 },
            mip_level_count: 4,
            ..descriptor(2, 2)
        };
        let lengths = [0, 1, 2, 3].map(|mip| volume.level_length(mip).unwrap());
        assert_eq!(lengths, [144, 16, 8, 4]);
        library.create_target(volume.clone()).unwrap();
        volume.mip_level_count += 1;
        assert!(matches!(
            library.create_target(volume.clone()),
            Err(TextureError::MipLevels { expected: 4, .. })
        ));
        volume.mip_level_count = 1;
        volume.antialias = true;
        assert_eq!(
            library.create_target(volume.clone()),
            Err(TextureError::MultisampledVolume)
        );
        assert_eq!(
            library.create(volume, vec![0; 144]),
            Err(TextureError::MultisampledVolume)
        );
    }

    #[test]
    fn writing_changes_only_a_part() {
        let mut library = TextureLibrary::default();
        let descriptor = TextureDescriptor {
            format: TextureFormat::R8Unorm,
            ..descriptor(4, 3)
        };
        let id = library.create(descriptor, vec![0; 12]).unwrap();
        let seen = library.get(id).unwrap().revision();
        let layout = library.layout_revision();
        let part = region(1, 1, 2, 2);
        library.write(id, part, &[1, 2, 3, 4]).unwrap();

        let source = library.get(id).unwrap();
        assert_eq!(
            *source.content(),
            TextureContent::Pixels(vec![vec![0, 0, 0, 0, 0, 1, 2, 0, 0, 3, 4, 0]])
        );
        assert!(source.rows(&part).eq([[1, 2], [3, 4]]));
        assert!(matches!(source.pending(Some(seen)), Pending::Parts([(_, p)]) if *p == part));
        assert_eq!(library.layout_revision(), layout);
    }

    #[test]
    fn texels_span_layers_at_the_requested_mip_level() {
        for shape in [
            TextureShape::D2Array { layers: 4 },
            TextureShape::D3 { depth: 8 },
        ] {
            let mut library = TextureLibrary::default();
            let descriptor = TextureDescriptor {
                shape,
                format: TextureFormat::Rg8Unorm,
                mip_level_count: 2,
                ..descriptor(8, 4)
            };
            // The first level has eight slices in a volume, the next level four. Arrays keep all four.
            let first = vec![55; descriptor.level_length(0).unwrap()];
            let id = library
                .create_with_mipmaps(descriptor, vec![first.clone(), vec![0; 64]])
                .unwrap();
            let seen = library.get(id).unwrap().revision();
            let layout = library.layout_revision();
            let data: Vec<_> = (1..=54).collect();
            library.write_texels(id, 1, 3..30, &data).unwrap();
            let source = library.get(id).unwrap();
            let mut expected = vec![0; 64];
            expected[6..60].copy_from_slice(&data);
            assert_eq!(
                *source.content(),
                TextureContent::Pixels(vec![first, expected])
            );
            assert_eq!(library.layout_revision(), layout);
            let Pending::Parts(changes) = source.pending(Some(seen)) else {
                panic!("partial update")
            };
            assert_eq!(changes.len(), 6);
            let mut uploaded = Vec::new();
            for (_, part) in changes {
                assert_eq!(part.mip_level, 1);
                for row in source.rows(part) {
                    uploaded.extend_from_slice(row);
                }
            }
            assert_eq!(uploaded, data);
            assert!(source.revision() > seen);
            assert_eq!(source.pending(Some(source.revision())), Pending::Nothing);
        }
    }

    #[test]
    fn texel_ranges_are_clipped_before_byte_offsets_are_computed() {
        let mut library = TextureLibrary::default();
        let id = library.create(descriptor(3, 1), vec![0; 12]).unwrap();
        library.write_texels(id, 0, 2..usize::MAX, &[7; 4]).unwrap();
        let seen = library.get(id).unwrap().revision();
        for (start, end) in [(1, 1), (2, 0), (usize::MAX, usize::MAX), (4, usize::MAX)] {
            library.write_texels(id, 0, start..end, &[]).unwrap();
            assert!(library.write_texels(id, 0, start..end, &[7]).is_err());
        }
        for len in [7, 9] {
            assert_eq!(
                library.write_texels(id, 0, 1..3, &vec![1; len]),
                Err(TextureError::DataLength {
                    expected: 8,
                    actual: len
                })
            );
        }
        assert!(library.write_texels(id, u32::MAX, 0..1, &[4; 4]).is_err());
        let source = library.get(id).unwrap();
        assert_eq!(source.revision(), seen);
        assert_eq!(
            *source.content(),
            TextureContent::Pixels(vec![[[0; 8].as_slice(), &[7; 4]].concat()])
        );
    }

    #[test]
    fn texel_writes_require_individually_addressable_pixels_in_the_library() {
        let mut library = TextureLibrary::default();
        let compressed = TextureDescriptor {
            format: TextureFormat::Bc1RgbaUnorm,
            ..descriptor(4, 4)
        };
        let generated = TextureDescriptor {
            mip_level_count: 3,
            generate_mipmaps: true,
            ..descriptor(4, 4)
        };
        let block = library.create(compressed, vec![0; 8]).unwrap();
        let mip = library.create(generated, vec![0; 64]).unwrap();
        let gpu = library.create_target(descriptor(1, 1)).unwrap();
        for (id, level) in [(block, 0), (mip, 1), (gpu, 0)] {
            let before = library.get(id).unwrap().revision();
            assert!(library.write_texels(id, level, 0..1, &[1; 4]).is_err());
            assert_eq!(library.get(id).unwrap().revision(), before);
        }
    }

    #[test]
    fn mistakes_change_nothing() {
        let mut library = TextureLibrary::default();
        let id = library.create(descriptor(2, 2), vec![0; 16]).unwrap();
        let revision = library.get(id).unwrap().revision();
        for region in [
            region(1, 0, 2, 1),
            region(0, 0, 0, 1),
            region(u32::MAX, 0, 2, 1),
            TextureRegion {
                mip_level: 1,
                ..region(0, 0, 1, 1)
            },
            TextureRegion {
                layer: 1,
                ..region(0, 0, 1, 1)
            },
        ] {
            let result = library.write(id, region, &[0; 8]);
            assert_eq!(result, Err(TextureError::Region(region)));
        }
        assert_eq!(
            library.write(id, region(0, 0, 1, 1), &[0; 3]),
            Err(TextureError::DataLength {
                expected: 4,
                actual: 3
            })
        );
        assert!(library.replace(id, 3, 3, vec![0; 16]).is_err());
        assert!(library.set_resolution(id, 0.0).is_err());
        assert_eq!(library.get(id).unwrap().revision(), revision);

        assert!(library.create(descriptor(0, 1), Vec::new()).is_err());
        assert!(library.create(descriptor(2, 2), vec![0; 15]).is_err());
        let huge = descriptor(u32::MAX, u32::MAX);
        assert!(library.create(huge, Vec::new()).is_err());
        let cube = TextureDescriptor {
            shape: TextureShape::Cube,
            ..descriptor(2, 1)
        };
        assert!(library.create_target(cube).is_err());

        assert!(library.destroy(id));
        assert!(!library.destroy(id));
        assert_eq!(library.unload(id), Err(TextureError::Unknown(id)));
        assert_eq!(library.size(id), None);
    }

    #[test]
    fn mipmaps_are_given_or_generated() {
        let mut library = TextureLibrary::default();
        let descriptor = TextureDescriptor {
            mip_level_count: 3,
            ..descriptor(4, 2)
        };
        let levels = vec![vec![0; 32], vec![0; 8], vec![0; 4]];
        let id = library
            .create_with_mipmaps(descriptor.clone(), levels)
            .unwrap();
        let last = TextureRegion {
            mip_level: 2,
            ..region(0, 0, 1, 1)
        };
        library.write(id, last, &[9; 4]).unwrap();
        assert!(library.create(descriptor.clone(), vec![0; 32]).is_err());

        let generated = TextureDescriptor {
            generate_mipmaps: true,
            ..descriptor
        };
        let id = library.create(generated, vec![0; 32]).unwrap();
        library.replace(id, 1, 1, vec![0; 4]).unwrap();
        assert_eq!(library.get(id).unwrap().descriptor().mip_level_count, 1);
    }

    #[test]
    fn compressed_textures_consist_of_blocks() {
        let mut library = TextureLibrary::default();
        let compressed = |width, height, mip_level_count| TextureDescriptor {
            format: TextureFormat::Astc {
                block: AstcBlock::B5x4,
                srgb: false,
            },
            mip_level_count,
            ..descriptor(width, height)
        };
        // 10x8, 5x4, 2x2 and 1x1 pixels
        let levels = [4, 1, 1, 1].map(|blocks| vec![0; blocks * 16]).to_vec();
        let id = library
            .create_with_mipmaps(compressed(10, 8, 4), levels)
            .unwrap();
        let block = [7; 16];
        library.write(id, region(5, 4, 5, 4), &block).unwrap();
        let source = library.get(id).unwrap();
        let TextureContent::Pixels(levels) = source.content() else {
            unreachable!();
        };
        assert_eq!(levels[0], [[0; 48].as_slice(), &block].concat());
        assert!(library.write(id, region(4, 4, 5, 4), &block).is_err());
        assert!(library.write(id, region(5, 4, 4, 4), &block).is_err());
        let small = TextureRegion {
            mip_level: 2,
            ..region(0, 0, 2, 2)
        };
        library.write(id, small, &block).unwrap();

        for (width, height) in [(9, 8), (10, 7), (1, 1)] {
            let result = library.create(compressed(width, height, 1), vec![0; 64]);
            assert!(matches!(result, Err(TextureError::Blocks { .. })));
        }
        // Nobody can compute the other levels.
        let generated = TextureDescriptor {
            generate_mipmaps: true,
            ..compressed(10, 8, 4)
        };
        assert_eq!(
            library.create(generated, vec![0; 64]),
            Err(TextureError::MipLevels {
                expected: 4,
                actual: 1
            })
        );
    }

    #[test]
    fn destroyed_textures_leave_their_size() {
        let mut library = TextureLibrary::default();
        let descriptor = TextureDescriptor {
            resolution: 2.0,
            ..descriptor(4, 2)
        };
        let id = library.create_target(descriptor.clone()).unwrap();
        library.resize_target(id, 8, 2).unwrap();
        assert_eq!(library.last_size(id), None);
        library.destroy(id);
        assert_eq!(library.size(id), None);
        assert_eq!(library.last_size(id), Some(Point::new(4.0, 1.0)));
        for remaining in (0..LastSizes::LIMIT).rev() {
            let next = library.create_target(descriptor.clone()).unwrap();
            assert_eq!(library.last_size(next), None);
            library.destroy(next);
            assert_eq!(library.last_size(next), Some(Point::new(2.0, 1.0)));
            assert_eq!(library.last_size(id).is_some(), remaining > 0);
        }
        assert_eq!(library.last_sizes.sizes.len(), LastSizes::LIMIT);
    }

    #[test]
    fn sizes_are_logical() {
        let mut library = TextureLibrary::default();
        let descriptor = TextureDescriptor {
            resolution: 2.0,
            ..descriptor(4, 2)
        };
        let id = library.create_target(descriptor).unwrap();
        assert_eq!(library.size(id), Some(Point::new(2.0, 1.0)));
        let layout = library.layout_revision();
        library.resize_target(id, 8, 2).unwrap();
        assert_eq!(library.size(id), Some(Point::new(4.0, 1.0)));
        assert!(library.layout_revision() > layout);
        assert_eq!(
            library.write(id, region(0, 0, 1, 1), &[0; 4]),
            Err(TextureError::NoPixels(id))
        );
    }
}
