//! Keeps the images that texts consist of in as few textures as possible.
//!
//! Glyphs are white and premultiplied, so that the color of the text can be applied to them. They share their pages with
//! color glyphs and with the finished pictures of texts, and are drawn with the same material as sprites.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

use rpixi_core::interface::{
    AlphaMode, Filter, FilterResolution, MaintainContext, SamplerStyle, SharedResource,
    TextureDescriptor, TextureId, TextureLibrary, TextureRegion,
};

use crate::font::FontLibrary;
use crate::picture::Painter;
use crate::raster::{GlyphContent, GlyphImage, GlyphKey, rasterize};

/// Transparent pixels around an image that are drawn with it, so that its edges are smooth between two pixels.
pub(crate) const BORDER: u32 = 1;
/// Transparent pixels beyond that, which filtering can reach.
const GAP: u32 = 1;
const FIRST_PAGE: u32 = 512;
const PAGE: u32 = 1024;
/// Larger images get a texture of their own.
const LARGEST_SHARED: u32 = PAGE / 2;
/// The longer side of a picture with filters, in pixels.
const MAX_FILTERED: f32 = 8192.0;
/// Unused glyphs may always take this many pixels.
const MAX_IDLE: u64 = PAGE as u64 * PAGE as u64 / 2;
/// Glyph images that are kept for painting pictures, in bytes.
const MAX_IMAGES: usize = 4 << 20;
/// Keys without an image that are remembered.
const MAX_EMPTY: usize = 4096;

/// Glyphs and pictures of all texts.
///
/// Images in use never move, except in `maintain`, which then changes the version. Glyphs that no text uses stay until
/// they take more room than those in use, and more than half a page.
#[derive(Debug, Default)]
pub struct GlyphAtlas {
    pages: Vec<Option<Page>>,
    entries: Vec<Entry>,
    /// Numbers of entries that can be used again.
    vacant: Vec<u32>,
    /// `None` if there is nothing to draw.
    known: HashMap<GlyphKey, Option<ImageId>, BuildHasherDefault<KeyHasher>>,
    empty: usize,
    /// Glyphs and kept pictures in the order in which they lost their last user, which may have got others since.
    idle: VecDeque<IdleImage>,
    /// Pictures that nothing can use again.
    dropped: Vec<ImageId>,
    /// In pixels.
    live_area: u64,
    idle_area: u64,
    version: u64,
    /// The area in use and that of the pages when everything was moved together. Nothing is gained by doing that again until
    /// much less is used, or there are more pages.
    compacted: Option<(u64, u64)>,
    rasterized: u32,
    images: HashMap<GlyphKey, Option<Rc<GlyphImage>>, BuildHasherDefault<KeyHasher>>,
    image_bytes: usize,
    buffer: Vec<u8>,
    pub(crate) painter: Painter,
    /// For the pixels of a picture.
    pub(crate) pixels: Vec<u8>,
    /// Pages whose filters have to be applied.
    unfiltered: Vec<u32>,
    filter_padding: Option<fn(&Filter) -> f32>,
}

/// A picture of a text whose style has filters, see [`GlyphAtlas::take_unfiltered`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct UnfilteredPicture {
    /// The text as it was painted.
    pub texture: TextureId,
    /// What the text shows. It has a resolution of its own and begins at the same corner.
    pub target: TextureId,
    pub filters: Rc<[Filter]>,
}

/// Number of an entry. Only valid while the text that got it counts as a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImageId(u32);

/// An image without users, as long as it is there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IdleImage {
    id: ImageId,
    stamp: u32,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    key: Option<GlyphKey>,
    page: u32,
    /// With the gap around it.
    region: Area,
    image: Placed,
    users: u32,
    /// Counts how often it lost its last user.
    stamp: u32,
}

#[derive(Debug, Clone, Copy, Default)]
struct Area {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// An image relative to the origin of its glyph, in pixels, with its border.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placed {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub content: GlyphContent,
}

/// How the texture of a picture differs from the pages, in which case it does not share one.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct PictureStyle {
    pub sampler: SamplerStyle,
    pub has_mipmaps: bool,
}

/// What is done to a picture, and how it is drawn then.
#[derive(Debug)]
pub(crate) struct Filters<'a> {
    pub filters: &'a Rc<[Filter]>,
    /// That of the picture before it.
    pub resolution: f32,
    pub style: PictureStyle,
}

#[derive(Debug)]
struct Page {
    texture: TextureId,
    width: u32,
    height: u32,
    /// For one image only. Has its style.
    single: Option<PictureStyle>,
    filtered: Option<Filtered>,
    shelves: Vec<Shelf>,
    /// Where the next shelf begins.
    bottom: u32,
    count: u32,
}

/// The picture of a text before its filters. What the page has is the result.
#[derive(Debug)]
struct Filtered {
    painted: TextureId,
    filters: Rc<[Filter]>,
    /// How many pixels of the page there are for one of `painted`.
    scale: f32,
    is_due: bool,
}

/// A row of images that are about equally high.
#[derive(Debug)]
struct Shelf {
    y: u32,
    height: u32,
    /// Start and end of what is free, from left to right.
    spans: Vec<(u32, u32)>,
}

impl SharedResource for GlyphAtlas {
    fn version(&self) -> u64 {
        self.version
    }

    fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
        for id in std::mem::take(&mut self.dropped) {
            self.remove(id, ctx.textures);
        }
        if self.idle_area > MAX_IDLE.max(self.live_area) {
            self.evict(MAX_IDLE.max(self.live_area) / 2, ctx.textures);
        } else if self.idle.len() > 2 * self.entries.len() + 64 {
            let entries = &self.entries;
            self.idle
                .retain(|image| entries[image.id.0 as usize].is_idle(image.stamp));
        }
        if self.is_scattered() {
            self.compact(ctx.textures);
        }
        for memory in [&mut self.buffer, &mut self.pixels] {
            if memory.capacity() > MAX_IMAGES {
                *memory = Vec::new();
            }
        }
        if self.empty > MAX_EMPTY {
            self.known.retain(|_, id| id.is_some());
            self.empty = 0;
        }
    }
}

impl GlyphAtlas {
    pub fn new() -> Self {
        Self::default()
    }

    /// The pictures whose filters have to be applied before the next frame is drawn. Whoever draws it has to do that: with
    /// `WgpuRenderer::filter_texture`, whose result belongs into the target.
    pub fn take_unfiltered(&mut self) -> Vec<UnfilteredPicture> {
        let pages = std::mem::take(&mut self.unfiltered).into_iter();
        let pictures = pages.filter_map(|index| {
            let page = self.pages[index as usize].as_mut()?;
            let filtered = page.filtered.as_mut().filter(|filtered| filtered.is_due)?;
            filtered.is_due = false;
            Some(UnfilteredPicture {
                texture: filtered.painted,
                target: page.texture,
                filters: Rc::clone(&filtered.filters),
            })
        });
        pictures.collect()
    }

    /// Makes [`GlyphAtlas::take_unfiltered`] return all pictures with filters again, after the device was lost.
    pub fn filter_again(&mut self) {
        for (index, page) in self.pages.iter_mut().enumerate() {
            if let Some(filtered) = page.as_mut().and_then(|page| page.filtered.as_mut())
                && !std::mem::replace(&mut filtered.is_due, true)
            {
                self.unfiltered.push(index as u32);
            }
        }
    }

    /// How to find the padding of filters. Without this, it is [`Filter::padding`], but some know better what they need.
    pub const fn set_filter_padding(&mut self, padding: fn(&Filter) -> f32) {
        self.filter_padding = Some(padding);
    }

    pub(crate) fn filter_padding(&self) -> fn(&Filter) -> f32 {
        self.filter_padding.unwrap_or(|filter| filter.padding)
    }

    /// Number of textures that are drawn.
    pub fn page_count(&self) -> usize {
        self.pages.iter().flatten().count()
    }

    /// The image of a glyph, which gets one more user. `None` if it has nothing to draw.
    pub(crate) fn glyph(
        &mut self,
        key: &GlyphKey,
        fonts: &mut FontLibrary,
        textures: &mut TextureLibrary,
    ) -> Option<ImageId> {
        if let Some(known) = self.known.get(key) {
            let id = (*known)?;
            self.retain(id);
            return Some(id);
        }
        self.rasterized += 1;
        let image = rasterize(fonts, key);
        let id = image.and_then(|image| {
            let (left, top) = (image.left - BORDER as i32, image.top - BORDER as i32);
            let placed = Placed {
                left,
                top,
                width: image.width + 2 * BORDER,
                height: image.height + 2 * BORDER,
                content: image.content,
            };
            let id = self.insert(Some(*key), placed, None, textures)?;
            let bytes = match image.content {
                GlyphContent::Mask => 1,
                GlyphContent::Color => 4,
            };
            let rows = image.data.chunks_exact(image.width as usize * bytes);
            self.store(id, BORDER, rows, image.content, textures);
            Some(id)
        });
        self.known.insert(*key, id);
        self.empty += usize::from(id.is_none());
        id
    }

    /// The image of a glyph for the painter.
    pub(crate) fn image(
        &mut self,
        key: &GlyphKey,
        fonts: &mut FontLibrary,
    ) -> Option<Rc<GlyphImage>> {
        if let Some(image) = self.images.get(key) {
            return image.clone();
        }
        self.rasterized += 1;
        let image = rasterize(fonts, key).map(Rc::new);
        let bytes = image.as_ref().map_or(0, |image| image.data.len()) + 64;
        if self.image_bytes + bytes > MAX_IMAGES {
            self.images.clear();
            self.image_bytes = 0;
        }
        self.image_bytes += bytes;
        self.images.insert(*key, image.clone());
        image
    }

    /// Adds the premultiplied pixels of a whole text, with a border. `old` is the picture that they replace, which is used
    /// again if it has enough room, and nobody else may use it.
    pub(crate) fn picture(
        &mut self,
        pixels: &[u8],
        placed: Placed,
        style: PictureStyle,
        old: Option<ImageId>,
        textures: &mut TextureLibrary,
    ) -> Option<ImageId> {
        let id = match old {
            Some(id) if self.can_hold(id, &placed, style) => {
                self.entries[id.0 as usize].image = placed;
                id
            }
            _ => {
                let own = (style != PictureStyle::default()).then_some(style);
                let id = self.insert(None, placed, own, textures);
                if let Some(old) = old {
                    self.release(old);
                }
                id?
            }
        };
        let rows = pixels.chunks_exact((placed.width as usize * 4).max(4));
        self.store(id, 0, rows, GlyphContent::Color, textures);
        Some(id)
    }

    /// Like `picture` for a style with filters. What the text shows then is the target of an [`UnfilteredPicture`].
    /// `pixels` have no border.
    pub(crate) fn filtered_picture(
        &mut self,
        pixels: &[u8],
        placed: Placed,
        &Filters {
            filters,
            resolution,
            style,
        }: &Filters<'_>,
        old: Option<ImageId>,
        textures: &mut TextureLibrary,
    ) -> Option<ImageId> {
        // The least sharp one decides, as in PixiJS.
        let enabled = filters.iter().filter(|filter| filter.enabled);
        let sharpness = enabled.map(|filter| match filter.resolution {
            FilterResolution::Fixed(own) if own.is_finite() && own > 0.0 => own,
            FilterResolution::Fixed(_) => 1.0,
            FilterResolution::Inherit => resolution,
        });
        let largest = MAX_FILTERED / placed.width.max(placed.height).max(1) as f32;
        let scale = (sharpness.fold(f32::INFINITY, f32::min) / resolution).min(largest);
        let size = |pixels: u32| ((pixels as f32 * scale - 1e-3).ceil() as u32).max(1);
        let (width, height) = (size(placed.width), size(placed.height));

        if let Some(id) = old
            && let Entry { page: index, .. } = self.entries[id.0 as usize]
            && let Some(page) = &mut self.pages[index as usize]
            && let Some(filtered) = &mut page.filtered
            && let Some(painted) = textures.get(filtered.painted)
            && (page.width, page.height, page.single) == (width, height, Some(style))
            && painted.descriptor().width == placed.width
            && painted.descriptor().height == placed.height
            && painted.descriptor().resolution == resolution
            && filtered.scale == scale
        {
            let all = TextureRegion {
                width: placed.width,
                height: placed.height,
                ..TextureRegion::default()
            };
            _ = textures.write(filtered.painted, all, pixels);
            filtered.filters = Rc::clone(filters);
            if !std::mem::replace(&mut filtered.is_due, true) {
                self.unfiltered.push(index);
            }
            self.entries[id.0 as usize].image = placed;
            return Some(id);
        }
        if let Some(old) = old {
            self.release(old);
        }

        let descriptor = TextureDescriptor {
            label: "text without its filters".to_owned(),
            alpha_mode: AlphaMode::Premultiplied,
            resolution,
            ..TextureDescriptor::new(placed.width, placed.height)
        };
        let painted = textures.create(descriptor, pixels.to_vec());
        let painted = painted.inspect_err(|error| log::warn!("a text cannot be filtered: {error}"));
        let painted = painted.ok()?;
        let Some(index) = self.add_page(
            width,
            height,
            Some(style),
            Some(resolution * scale),
            textures,
        ) else {
            textures.destroy(painted);
            return None;
        };
        if let Some(page) = &mut self.pages[index as usize] {
            page.filtered = Some(Filtered {
                painted,
                filters: Rc::clone(filters),
                scale,
                is_due: true,
            });
        }
        self.unfiltered.push(index);
        let region = Area {
            x: 0,
            y: 0,
            width,
            height,
        };
        Some(self.add_entry(None, placed, (index, region)))
    }

    pub(crate) fn is_picture(&self, id: ImageId) -> bool {
        self.entries[id.0 as usize].key.is_none()
    }

    fn can_hold(&self, id: ImageId, placed: &Placed, style: PictureStyle) -> bool {
        let entry = &self.entries[id.0 as usize];
        let Some(page) = self.pages[entry.page as usize].as_ref() else {
            return false;
        };
        let (width, height) = (placed.width + 2 * GAP, placed.height + 2 * GAP);
        let Area {
            width: room_x,
            height: room_y,
            ..
        } = entry.region;
        let is_wasteful =
            width * 2 < room_x.saturating_sub(64) || height * 2 < room_y.saturating_sub(64);
        page.single.unwrap_or_default() == style
            && page.filtered.is_none()
            && width <= room_x
            && height <= room_y
            && !is_wasteful
    }

    /// Where an image is relative to the origin of its glyph, and its part of a texture.
    pub(crate) fn get(&self, id: ImageId) -> (Placed, TextureId, [[f32; 2]; 4]) {
        let entry = &self.entries[id.0 as usize];
        let image = entry.image;
        let Some(page) = self.pages[entry.page as usize].as_ref() else {
            return (image, TextureId::default(), [[0.0; 2]; 4]);
        };
        let (x, y) = (entry.region.x + GAP, entry.region.y + GAP);
        if let Some(filtered) = &page.filtered {
            let end =
                |length: u32, page: u32| (length as f32 * filtered.scale / page as f32).min(1.0);
            let (right, bottom) = (end(image.width, page.width), end(image.height, page.height));
            let uvs = [[0.0, 0.0], [right, 0.0], [right, bottom], [0.0, bottom]];
            return (image, page.texture, uvs);
        }
        let (left, right) = (along(x, page.width), along(x + image.width, page.width));
        let (top, bottom) = (along(y, page.height), along(y + image.height, page.height));
        let uvs = [[left, top], [right, top], [right, bottom], [left, bottom]];
        (image, page.texture, uvs)
    }

    pub(crate) fn retain(&mut self, id: ImageId) {
        let entry = &mut self.entries[id.0 as usize];
        if entry.users == 0 {
            self.idle_area -= entry.region.size();
            self.live_area += entry.region.size();
        }
        entry.users += 1;
    }

    /// A glyph that loses its last user stays for others. A picture goes, see [`GlyphAtlas::keep`].
    pub(crate) fn release(&mut self, id: ImageId) {
        if let Some(image) = self.remove_user(id) {
            if self.is_picture(id) {
                self.dropped.push(id);
            } else {
                self.idle.push_back(image);
            }
        }
    }

    /// Releases a picture that its text may soon need again. It stays as long as a glyph without users would.
    pub(crate) fn keep(&mut self, id: ImageId) -> Option<IdleImage> {
        let image = self.remove_user(id)?;
        self.idle.push_back(image);
        Some(image)
    }

    /// Makes the text the user of a picture that it let go with `keep`. `None` if the picture had to make room.
    pub(crate) fn take_back(&mut self, image: IdleImage) -> Option<ImageId> {
        let entry = self.entries.get(image.id.0 as usize)?;
        entry.is_idle(image.stamp).then(|| {
            self.retain(image.id);
            image.id
        })
    }

    /// Returns the image if this was the last user.
    fn remove_user(&mut self, id: ImageId) -> Option<IdleImage> {
        let entry = self.entries.get_mut(id.0 as usize)?;
        entry.users = entry.users.checked_sub(1)?;
        if entry.users > 0 {
            return None;
        }
        self.live_area -= entry.region.size();
        self.idle_area += entry.region.size();
        entry.stamp = entry.stamp.wrapping_add(1);
        let stamp = entry.stamp;
        Some(IdleImage { id, stamp })
    }

    /// How many glyphs were rasterized since the last time.
    pub(crate) fn take_rasterized(&mut self) -> u32 {
        std::mem::take(&mut self.rasterized)
    }

    /// Finds room for an image with one user.
    fn insert(
        &mut self,
        key: Option<GlyphKey>,
        image: Placed,
        own: Option<PictureStyle>,
        textures: &mut TextureLibrary,
    ) -> Option<ImageId> {
        let (width, height) = (image.width + 2 * GAP, image.height + 2 * GAP);
        let place = if own.is_some() || width.max(height) > LARGEST_SHARED {
            self.single_page(width, height, own.unwrap_or_default(), textures)?
        } else {
            self.find_room(width, height, textures)?
        };
        Some(self.add_entry(key, image, place))
    }

    fn add_entry(
        &mut self,
        key: Option<GlyphKey>,
        image: Placed,
        (page, region): (u32, Area),
    ) -> ImageId {
        self.live_area += region.size();
        if let Some(page) = &mut self.pages[page as usize] {
            page.count += 1;
        }
        let entry = Entry {
            key,
            page,
            region,
            image,
            users: 1,
            stamp: 0,
        };
        match self.vacant.pop() {
            Some(index) => {
                let stamp = self.entries[index as usize].stamp;
                self.entries[index as usize] = Entry { stamp, ..entry };
                ImageId(index)
            }
            None => {
                self.entries.push(entry);
                ImageId(self.entries.len() as u32 - 1)
            }
        }
    }

    fn find_room(
        &mut self,
        width: u32,
        height: u32,
        textures: &mut TextureLibrary,
    ) -> Option<(u32, Area)> {
        for may_waste in [false, true] {
            let pages = self.pages.iter_mut().enumerate();
            let shared = pages.filter_map(|(index, page)| Some((index, page.as_mut()?)));
            for (index, page) in shared.filter(|(_, page)| page.single.is_none()) {
                if let Some((x, y)) = page.find_room(width, height, may_waste) {
                    let region = Area {
                        x,
                        y,
                        width,
                        height,
                    };
                    return Some((index as u32, region));
                }
            }
        }
        let has_pages = self
            .pages
            .iter()
            .flatten()
            .any(|page| page.single.is_none());
        let is_small = width.max(height) <= FIRST_PAGE / 2;
        let size = if has_pages || !is_small {
            PAGE
        } else {
            FIRST_PAGE
        };
        let index = self.add_page(size, size, None, None, textures)?;
        let page = self.pages[index as usize].as_mut()?;
        let (x, y) = page.find_room(width, height, true)?;
        Some((
            index,
            Area {
                x,
                y,
                width,
                height,
            },
        ))
    }

    /// A texture for a single image, with some room for larger ones.
    fn single_page(
        &mut self,
        width: u32,
        height: u32,
        style: PictureStyle,
        textures: &mut TextureLibrary,
    ) -> Option<(u32, Area)> {
        let (width, height) = (width.next_multiple_of(64), height.next_multiple_of(64));
        let index = self.add_page(width, height, Some(style), None, textures)?;
        let region = Area {
            x: 0,
            y: 0,
            width,
            height,
        };
        Some((index, region))
    }

    /// `target` is the resolution of a page that gets drawn by the renderer.
    fn add_page(
        &mut self,
        width: u32,
        height: u32,
        single: Option<PictureStyle>,
        target: Option<f32>,
        textures: &mut TextureLibrary,
    ) -> Option<u32> {
        let style = single.unwrap_or_default();
        let levels = if style.has_mipmaps {
            width.max(height).ilog2() + 1
        } else {
            1
        };
        let descriptor = TextureDescriptor {
            label: if single.is_some() { "text" } else { "glyphs" }.to_owned(),
            alpha_mode: AlphaMode::Premultiplied,
            mip_level_count: levels,
            generate_mipmaps: style.has_mipmaps,
            style: style.sampler,
            resolution: target.unwrap_or(1.0),
            ..TextureDescriptor::new(width, height)
        };
        let created = if target.is_some() {
            textures.create_target(descriptor)
        } else {
            let pixels = vec![0; width as usize * height as usize * 4];
            textures.create(descriptor, pixels)
        };
        let texture = match created {
            Ok(texture) => texture,
            Err(error) => {
                log::warn!("a texture for text could not be made: {error}");
                return None;
            }
        };
        let page = Page {
            texture,
            width,
            height,
            single,
            filtered: None,
            shelves: Vec::new(),
            bottom: 0,
            count: 0,
        };
        let index = self.pages.iter().position(Option::is_none);
        Some(match index {
            Some(index) => {
                self.pages[index] = Some(page);
                index as u32
            }
            None => {
                self.pages.push(Some(page));
                self.pages.len() as u32 - 1
            }
        })
    }

    /// Writes the pixels of an image and the empty ones around it. `border` is the part of the border that `rows` lacks.
    fn store<'a>(
        &mut self,
        id: ImageId,
        border: u32,
        rows: impl Iterator<Item = &'a [u8]>,
        content: GlyphContent,
        textures: &mut TextureLibrary,
    ) {
        let entry = &self.entries[id.0 as usize];
        let Some(page) = &self.pages[entry.page as usize] else {
            return;
        };
        // What is left of an older and larger picture would show up in mipmaps.
        let (width, height) = if page.single.is_some() {
            (page.width, page.height)
        } else {
            (entry.image.width + 2 * GAP, entry.image.height + 2 * GAP)
        };
        let stride = width as usize * 4;
        self.buffer.clear();
        self.buffer.resize(stride * height as usize, 0);
        let start = (GAP + border) as usize;
        let lines = self.buffer.chunks_exact_mut(stride).skip(start);
        for (to, from) in lines.zip(rows) {
            let to = &mut to[start * 4..];
            match content {
                GlyphContent::Mask => {
                    for (to, coverage) in to.as_chunks_mut::<4>().0.iter_mut().zip(from) {
                        *to = [*coverage; 4];
                    }
                }
                GlyphContent::Color => to[..from.len()].copy_from_slice(from),
            }
        }
        let region = TextureRegion {
            x: entry.region.x,
            y: entry.region.y,
            width,
            height,
            ..TextureRegion::default()
        };
        if let Err(error) = textures.write(page.texture, region, &self.buffer) {
            log::warn!("a part of a text could not be stored: {error}");
        }
    }

    /// Removes the images that were not used for the longest time, until the others take no more than `target` pixels.
    fn evict(&mut self, target: u64, textures: &mut TextureLibrary) {
        while self.idle_area > target
            && let Some(IdleImage { id, stamp }) = self.idle.pop_front()
        {
            if self.entries[id.0 as usize].is_idle(stamp) {
                self.remove(id, textures);
            }
        }
    }

    /// Removes an image without users.
    fn remove(&mut self, id: ImageId, textures: &mut TextureLibrary) {
        let entry = &mut self.entries[id.0 as usize];
        let Entry {
            key, page, region, ..
        } = *entry;
        // Whoever still knows it as idle does not mean what gets the number next.
        entry.stamp = entry.stamp.wrapping_add(1);
        entry.key = None;
        self.vacant.push(id.0);
        self.idle_area -= region.size();
        if let Some(key) = key {
            self.known.remove(&key);
        }
        let number = page as usize;
        let Some(page) = &mut self.pages[number] else {
            return;
        };
        page.count -= 1;
        page.free(&region);
        if page.count > 0 {
            return;
        }
        // One empty page stays, for the texts to come.
        let (texture, is_single) = (page.texture, page.single.is_some());
        let shared = self.pages.iter().flatten();
        let empty = shared.filter(|page| page.single.is_none() && page.count == 0);
        if is_single || empty.count() > 1 {
            textures.destroy(texture);
            let page = self.pages[number].take();
            if let Some(filtered) = page.and_then(|page| page.filtered) {
                textures.destroy(filtered.painted);
            }
        }
    }

    /// Number of the shared pages in use, and their area.
    fn capacity(&self) -> (usize, u64) {
        let pages = self.pages.iter().flatten();
        let used = pages.filter(|page| page.single.is_none() && page.count > 0);
        used.fold((0, 0), |(count, area), page| {
            (count + 1, area + u64::from(page.width * page.height))
        })
    }

    fn is_scattered(&self) -> bool {
        if self.pages.len() < 2 {
            return false;
        }
        let (count, capacity) = self.capacity();
        let is_worth_it = self
            .compacted
            .is_none_or(|(live, before)| capacity > before || self.live_area < live / 2);
        // Images with a texture of their own count as well, so this can only be too careful.
        count > 1 && is_worth_it && (self.live_area + self.idle_area) * 4 < capacity
    }

    /// Moves everything to new pages, which are fewer.
    fn compact(&mut self, textures: &mut TextureLibrary) {
        self.evict(0, textures);
        let is_shared =
            |page: &Option<Page>| page.as_ref().is_some_and(|page| page.single.is_none());
        let old: Vec<Option<Page>> = self
            .pages
            .iter_mut()
            .map(|page| if is_shared(page) { page.take() } else { None })
            .collect();
        let mut moved: Vec<u32> = (0..self.entries.len() as u32)
            .filter(|index| {
                let entry = &self.entries[*index as usize];
                entry.users > 0 && old[entry.page as usize].is_some()
            })
            .collect();
        moved.sort_by_key(|index| std::cmp::Reverse(self.entries[*index as usize].region.height));
        for index in moved {
            let Entry { page, region, .. } = self.entries[index as usize];
            let from = TextureRegion {
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
                ..TextureRegion::default()
            };
            let mut pixels = Vec::with_capacity(region.size() as usize * 4);
            if let Some(page) = &old[page as usize]
                && let Some(source) = textures.get(page.texture)
            {
                source
                    .rows(&from)
                    .for_each(|row| pixels.extend_from_slice(row));
            }
            let Some((page, region)) = self.find_room(region.width, region.height, textures) else {
                continue;
            };
            let to = TextureRegion {
                x: region.x,
                y: region.y,
                ..from
            };
            if let Some(page) = &mut self.pages[page as usize] {
                page.count += 1;
                _ = textures.write(page.texture, to, &pixels);
            }
            let entry = &mut self.entries[index as usize];
            (entry.page, entry.region) = (page, region);
        }
        for page in old.into_iter().flatten() {
            textures.destroy(page.texture);
        }
        self.version += 1;
        self.compacted = Some((self.live_area, self.capacity().1));
    }
}

impl Entry {
    /// Whether it had no user since `stamp`.
    const fn is_idle(&self, stamp: u32) -> bool {
        self.users == 0 && self.stamp == stamp
    }
}

impl Area {
    const fn size(&self) -> u64 {
        self.width as u64 * self.height as u64
    }
}

/// A pixel as texture coordinate.
fn along(pixel: u32, length: u32) -> f32 {
    pixel as f32 / length as f32
}

impl Page {
    /// Takes the lowest shelf that is high enough. Unless it `may_waste` room, images only go to shelves that are hardly
    /// higher than they are.
    fn find_room(&mut self, width: u32, height: u32, may_waste: bool) -> Option<(u32, u32)> {
        let mut best: Option<(usize, usize)> = None;
        for (index, shelf) in self.shelves.iter().enumerate() {
            let fits = shelf.height >= height
                && (may_waste
                    || shelf.height <= height + height / 4 + 4
                    || shelf.is_empty(self.width));
            let is_better = best.is_none_or(|(best, _)| shelf.height < self.shelves[best].height);
            if fits
                && is_better
                && let Some(span) = shelf.spans.iter().position(|span| span.1 - span.0 >= width)
            {
                best = Some((index, span));
            }
        }
        let needed = height.next_multiple_of(4);
        let (index, span) = match best {
            Some(best) => best,
            None => {
                let room = self.height - self.bottom;
                if width > self.width || height > room {
                    return None;
                }
                self.shelves.push(Shelf {
                    y: self.bottom,
                    height: needed.min(room),
                    spans: vec![(0, self.width)],
                });
                self.bottom += needed.min(room);
                (self.shelves.len() - 1, 0)
            }
        };
        let shelf = &mut self.shelves[index];
        let y = shelf.y;
        if shelf.is_empty(self.width) && shelf.height >= needed + 8 {
            let rest = Shelf {
                y: y + needed,
                height: shelf.height - needed,
                spans: vec![(0, self.width)],
            };
            shelf.height = needed;
            self.shelves.insert(index + 1, rest);
        }
        let spans = &mut self.shelves[index].spans;
        let x = spans[span].0;
        spans[span].0 += width;
        if spans[span].0 == spans[span].1 {
            spans.remove(span);
        }
        Some((x, y))
    }

    fn free(&mut self, area: &Area) {
        let found = self.shelves.binary_search_by_key(&area.y, |shelf| shelf.y);
        let Ok(mut index) = found else { return };
        let spans = &mut self.shelves[index].spans;
        let (start, end) = (area.x, area.x + area.width);
        let next = spans.partition_point(|span| span.0 < start);
        let touches_next = spans.get(next).is_some_and(|span| span.0 == end);
        let touches_last = next > 0 && spans[next - 1].1 == start;
        match (touches_last, touches_next) {
            (true, true) => spans[next - 1].1 = spans.remove(next).1,
            (true, false) => spans[next - 1].1 = end,
            (false, true) => spans[next].0 = start,
            (false, false) => spans.insert(next, (start, end)),
        }

        // Empty shelves next to each other become one, and the last one goes.
        let width = self.width;
        if !self.shelves[index].is_empty(width) {
            return;
        }
        if index > 0 && self.shelves[index - 1].is_empty(width) {
            index -= 1;
        }
        while self
            .shelves
            .get(index + 1)
            .is_some_and(|next| next.is_empty(width))
        {
            self.shelves[index].height += self.shelves.remove(index + 1).height;
        }
        if index + 1 == self.shelves.len() {
            self.bottom = self.shelves[index].y;
            self.shelves.pop();
        }
    }
}

impl Shelf {
    fn is_empty(&self, width: u32) -> bool {
        self.spans.first() == Some(&(0, width))
    }
}

/// Keys are made of few numbers, and nobody gains anything from choosing them so that they collide.
#[derive(Debug, Default)]
struct KeyHasher(u64);

impl KeyHasher {
    const fn add(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0xF135_7AEA_2E62_A9C5);
    }
}

impl Hasher for KeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.add(u64::from(*byte));
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.add(u64::from(value));
    }

    fn write_u16(&mut self, value: u16) {
        self.add(u64::from(value));
    }

    fn write_u32(&mut self, value: u32) {
        self.add(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.add(value);
    }

    fn write_usize(&mut self, value: usize) {
        self.add(value as u64);
    }

    fn write_isize(&mut self, value: isize) {
        self.add(value as u64);
    }

    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Random(u32);

    impl Random {
        fn below(&mut self, end: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 >> 7) % end
        }
    }

    fn page() -> Page {
        Page {
            texture: TextureId::default(),
            width: 512,
            height: 512,
            single: None,
            filtered: None,
            shelves: Vec::new(),
            bottom: 0,
            count: 0,
        }
    }

    #[test]
    fn areas_never_overlap_and_all_room_comes_back() {
        let mut random = Random(0x9E37_79B9);
        for _ in 0..20 {
            let mut page = page();
            let mut areas: Vec<Area> = Vec::new();
            let mut covered = vec![false; 512 * 512];
            let mut failures = 0;
            for _ in 0..3000 {
                if !areas.is_empty() && random.below(100) < 45 {
                    let area = areas.swap_remove(random.below(areas.len() as u32) as usize);
                    page.free(&area);
                    for y in area.y..area.y + area.height {
                        covered[(y * 512 + area.x) as usize..][..area.width as usize].fill(false);
                    }
                    continue;
                }
                let (width, height) = (1 + random.below(60), 1 + random.below(60));
                let may_waste = random.below(2) == 0;
                let Some((x, y)) = page.find_room(width, height, may_waste) else {
                    failures += 1;
                    continue;
                };
                assert!(x + width <= 512 && y + height <= 512);
                for y in y..y + height {
                    let row = &mut covered[(y * 512 + x) as usize..][..width as usize];
                    assert!(row.iter().all(|covered| !covered));
                    row.fill(true);
                }
                areas.push(Area {
                    x,
                    y,
                    width,
                    height,
                });
            }
            assert!(failures < 1500, "{failures}");
            for area in areas {
                page.free(&area);
            }
            assert!(page.shelves.is_empty() && page.bottom == 0);
        }
    }

    #[test]
    fn a_page_is_mostly_used() {
        let mut random = Random(7);
        let mut page = page();
        let mut area = 0;
        // About the sizes of letters.
        while let Some(size) = Some((8 + random.below(16), 18 + random.below(14)))
            && page.find_room(size.0, size.1, true).is_some()
        {
            area += size.0 * size.1;
        }
        assert!(area * 10 > 512 * 512 * 7, "{area}");
    }
}
