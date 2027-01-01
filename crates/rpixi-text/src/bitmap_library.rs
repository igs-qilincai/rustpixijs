// Ported from PixiJS v8.24.0: src/scene/text-bitmap/BitmapFontManager.ts, src/scene/text-bitmap/BitmapFont.ts and the
// parts of src/scene/text-bitmap/DynamicBitmapFont.ts about textures
//! The bitmap fonts of a scene, with their pages.

use std::collections::HashMap;
#[cfg(feature = "text")]
use std::rc::Rc;

use rpixi_core::interface::{
    MaintainContext, SharedResource, Texture, TextureFrame, TextureLibrary,
};
use rpixi_core::shapes::Rectangle;

#[cfg(feature = "text")]
use rpixi_core::interface::{AlphaMode, SamplerStyle, TextureDescriptor, TextureRegion};
#[cfg(feature = "text")]
use rpixi_core::math::Point;

#[cfg(feature = "text")]
use crate::TextError;
use crate::bitmap_font::{BitmapFace, BitmapFontData, BitmapGlyph};
#[cfg(feature = "text")]
use crate::dynamic_font::{
    ALPHANUMERIC, CharacterSet, DynamicBitmapFont, DynamicFontKey, DynamicFontOptions, GlyphCell,
    page_gradient, resolve_characters,
};
#[cfg(feature = "text")]
use crate::font::FontLibrary;
#[cfg(feature = "text")]
use crate::picture::{Options, Painter, Target};
#[cfg(feature = "text")]
use crate::raster::rasterize;
#[cfg(feature = "text")]
use crate::style::TextStyle;

/// Fonts that were made for a style and that no text uses. More of them are freed.
#[cfg(feature = "text")]
const MAX_UNUSED: usize = 8;

/// From this number of fonts on, PixiJS warns that they should be installed.
#[cfg(feature = "text")]
const MANY_FONTS: usize = 50;

/// Identifies a font of a [`BitmapFontLibrary`]. It stays invalid after the font was removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BitmapFontId(u64);

/// What to make a font of. See [`BitmapFontLibrary::install`].
///
/// The letters are drawn at the size of `style`. For large ones, and for scripts with many characters such as Chinese,
/// increase `drawing.page_size`, so that fewer textures are needed.
#[cfg(feature = "text")]
#[derive(Debug, Clone)]
pub struct BitmapFontInstallOptions<'a> {
    /// The family under which texts find the font.
    pub name: &'a str,
    pub style: TextStyle,
    /// The characters that are drawn at once. Others follow when a text needs them.
    pub chars: &'a [CharacterSet<'a>],
    /// How the glyphs are drawn. `is_tintable` is `dynamicFill` of PixiJS.
    pub drawing: DynamicFontOptions,
    /// How the pages are sampled.
    pub texture_style: SamplerStyle,
}

#[cfg(feature = "text")]
impl<'a> BitmapFontInstallOptions<'a> {
    /// Letters, digits and a space at one pixel per unit.
    pub fn new(name: &'a str, style: TextStyle) -> Self {
        Self {
            name,
            style,
            chars: &ALPHANUMERIC,
            drawing: DynamicFontOptions::default(),
            texture_style: SamplerStyle::default(),
        }
    }
}

#[derive(Debug)]
enum Source {
    /// From a file. Its pages belong to whoever loaded them.
    Loaded(Box<BitmapFace>),
    /// Gets glyphs when a text needs them.
    #[cfg(feature = "text")]
    Dynamic {
        font: Box<DynamicBitmapFont>,
        texture_style: SamplerStyle,
    },
}

/// A font with its pages.
#[derive(Debug)]
pub struct InstalledBitmapFont {
    source: Source,
    pages: Vec<Texture>,
}

impl InstalledBitmapFont {
    pub fn face(&self) -> &BitmapFace {
        match &self.source {
            Source::Loaded(face) => face,
            #[cfg(feature = "text")]
            Source::Dynamic { font, .. } => font.face(),
        }
    }

    /// The textures with the glyphs, with a resolution that makes them as large as the units of the face.
    pub fn pages(&self) -> &[Texture] {
        &self.pages
    }

    /// The image of a character, for example for a sprite. `None` if it has none, or if its page is gone.
    pub fn glyph_texture(&self, text: &str, textures: &TextureLibrary) -> Option<Texture> {
        let number = self.face().find(text)?;
        let (page, frame) = self.face().glyphs().get(number as usize)?.image?;
        let page = self.pages.get(page)?;
        Some(Self::glyph_on(page, &textures.layout(page)?.frame, &frame))
    }

    pub(crate) fn glyph_on(page: &Texture, around: &Rectangle, frame: &Rectangle) -> Texture {
        let rotate = page.frame().rotate;
        let frame = TextureFrame {
            frame: Some(rotate.transform_rect_coords(frame, around)),
            orig: Some(Rectangle::new(0.0, 0.0, frame.width, frame.height)),
            trim: None,
            rotate,
        };
        Texture::new(page.source(), frame)
    }

    /// Whether its letters look the same in any order. Nothing is known about the colors of a file.
    pub(crate) fn has_one_color(&self) -> bool {
        match &self.source {
            Source::Loaded(face) => face.metrics().distance_field.is_some(),
            #[cfg(feature = "text")]
            Source::Dynamic { font, .. } => font.has_one_color(),
        }
    }

    /// Whether it can draw characters that it does not have yet.
    pub fn is_dynamic(&self) -> bool {
        !matches!(self.source, Source::Loaded(_))
    }
}

#[derive(Debug)]
struct Entry {
    id: BitmapFontId,
    font: InstalledBitmapFont,
    /// The families under which texts find it.
    names: Vec<String>,
    /// For a font that was made for the style of a text.
    #[cfg(feature = "text")]
    made_for: Option<MadeFor>,
}

#[cfg(feature = "text")]
#[derive(Debug)]
struct MadeFor {
    key: DynamicFontKey,
    /// Version of the vector fonts. With others, it would look different.
    fonts: u64,
    /// Number of texts.
    users: u32,
}

/// The bitmap fonts of a scene: loaded ones, installed ones, and those that were made for the styles of texts.
///
/// It is a shared resource, so [`BitmapText`](crate::bitmap_text::BitmapText) finds its fonts there.
#[derive(Debug, Default)]
pub struct BitmapFontLibrary {
    /// Sorted by id.
    entries: Vec<Entry>,
    names: HashMap<String, BitmapFontId>,
    last_id: u64,
    version: u64,
    #[cfg(feature = "text")]
    painter: Painter,
}

/// Adding and removing named fonts lets texts run again.
impl SharedResource for BitmapFontLibrary {
    fn version(&self) -> u64 {
        self.version
    }

    fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
        #[cfg(feature = "text")]
        self.free_unused(ctx.textures);
        #[cfg(not(feature = "text"))]
        let _ = ctx;
    }
}

impl BitmapFontLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a font from a file, whose pages have the order of `BitmapFontData::pages`. Texts find it under each of the
    /// names. A font that loses its last name by this is removed.
    ///
    /// The library does not destroy the textures of such a font.
    pub fn add<S: Into<String>>(
        &mut self,
        names: impl IntoIterator<Item = S>,
        data: &BitmapFontData,
        pages: Vec<Texture>,
        textures: &mut TextureLibrary,
    ) -> BitmapFontId {
        let font = InstalledBitmapFont {
            source: Source::Loaded(Box::new(BitmapFace::from(data))),
            pages,
        };
        let id = self.insert(font);
        for name in names {
            self.name(id, name.into(), textures);
        }
        id
    }

    /// Removes the font of a family and destroys the textures that were made for it.
    pub fn uninstall(&mut self, name: &str, textures: &mut TextureLibrary) -> bool {
        match self.names.get(name) {
            Some(id) => self.remove(*id, textures),
            None => false,
        }
    }

    /// Removes a font with all of its names, and destroys the textures that were made for it.
    pub fn remove(&mut self, id: BitmapFontId, textures: &mut TextureLibrary) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let entry = self.entries.remove(index);
        self.names.retain(|_, named| *named != id);
        self.version += 1;
        if entry.font.is_dynamic() {
            for page in &entry.font.pages {
                textures.destroy(page.source());
            }
        }
        true
    }

    pub fn get(&self, id: BitmapFontId) -> Option<&InstalledBitmapFont> {
        self.index_of(id).map(|index| &self.entries[index].font)
    }

    /// The font under a name.
    pub fn find(&self, name: &str) -> Option<BitmapFontId> {
        self.names.get(name).copied()
    }

    /// The font under the name of a family, or under all of them separated by commas, as in PixiJS.
    pub(crate) fn find_family(&self, families: &[String]) -> Option<BitmapFontId> {
        match families {
            [family] => self.find(family),
            _ if self.names.is_empty() => None,
            _ => self.find(&families.join(",")),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn index_of(&self, id: BitmapFontId) -> Option<usize> {
        self.entries
            .binary_search_by_key(&id, |entry| entry.id)
            .ok()
    }

    fn insert(&mut self, font: InstalledBitmapFont) -> BitmapFontId {
        self.last_id += 1;
        let id = BitmapFontId(self.last_id);
        self.entries.push(Entry {
            id,
            font,
            names: Vec::new(),
            #[cfg(feature = "text")]
            made_for: None,
        });
        id
    }

    fn name(&mut self, id: BitmapFontId, name: String, textures: &mut TextureLibrary) {
        self.version += 1;
        let previous = self.names.insert(name.clone(), id);
        if let Some(previous) = previous.filter(|previous| *previous != id)
            && let Some(index) = self.index_of(previous)
        {
            let names = &mut self.entries[index].names;
            names.retain(|other| *other != name);
            if names.is_empty() {
                self.remove(previous, textures);
            }
        }
        if let Some(index) = self.index_of(id) {
            let names = &mut self.entries[index].names;
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
}

#[cfg(feature = "text")]
impl BitmapFontLibrary {
    /// Makes a bitmap font from a vector font, like `BitmapFont.install`. It replaces one with the same name.
    ///
    /// Without [`is_tintable`](DynamicFontOptions::is_tintable), texts of such a font have the colors of `style`, unless
    /// these are plain white.
    pub fn install(
        &mut self,
        options: &BitmapFontInstallOptions<'_>,
        fonts: &mut FontLibrary,
        textures: &mut TextureLibrary,
    ) -> Result<BitmapFontId, TextError> {
        let characters = resolve_characters(options.chars)?;
        let font = DynamicBitmapFont::for_size(fonts, &options.style, options.drawing.clone())?;
        let id = self.insert(InstalledBitmapFont {
            source: Source::Dynamic {
                font: Box::new(font),
                texture_style: options.texture_style,
            },
            pages: Vec::new(),
        });
        if let Err(error) = self.ensure_characters(id, &characters, fonts, textures) {
            self.remove(id, textures);
            return Err(error);
        }
        self.name(id, options.name.to_owned(), textures);
        Ok(id)
    }

    /// The font for a style that names no installed one. `current` is what the text used until now. Fonts that were made
    /// before other vector fonts were loaded are not used any more.
    pub(crate) fn font_for(
        &mut self,
        style: &TextStyle,
        current: Option<BitmapFontId>,
        fonts: &mut FontLibrary,
    ) -> Result<BitmapFontId, TextError> {
        let version = fonts.version();
        let is_match = |entry: &Entry| {
            let made_for = entry.made_for.as_ref();
            made_for
                .is_some_and(|made_for| made_for.fonts == version && made_for.key.matches(style))
        };
        let current = current.and_then(|id| self.index_of(id));
        if let Some(entry) = current.map(|index| &self.entries[index])
            && is_match(entry)
        {
            return Ok(entry.id);
        }
        if let Some(entry) = self.entries.iter().find(|entry| is_match(entry)) {
            return Ok(entry.id);
        }
        let key = DynamicFontKey::new(style);
        let font = key.create(fonts)?;
        let id = self.insert(InstalledBitmapFont {
            source: Source::Dynamic {
                font: Box::new(font),
                texture_style: SamplerStyle::default(),
            },
            pages: Vec::new(),
        });
        if let Some(entry) = self.entries.last_mut() {
            entry.made_for = Some(MadeFor {
                key,
                fonts: version,
                users: 0,
            });
        }
        let made = self.entries.iter().filter(|entry| entry.made_for.is_some());
        let made = made.count();
        if made == MANY_FONTS + 1 {
            log::warn!(
                "{made} bitmap fonts were made for the styles of texts, which takes time and memory. Texts that only \
                 differ in size or color share a font if they have neither stroke nor shadow. Others should use fonts \
                 that were installed with BitmapFontLibrary::install"
            );
        }
        Ok(id)
    }

    /// Draws the characters of `text` that a font does not have yet, and returns the number of new images.
    pub(crate) fn ensure_characters(
        &mut self,
        id: BitmapFontId,
        text: &str,
        fonts: &mut FontLibrary,
        textures: &mut TextureLibrary,
    ) -> Result<u32, TextError> {
        let Some(index) = self.index_of(id) else {
            return Ok(0);
        };
        let InstalledBitmapFont { source, pages } = &mut self.entries[index].font;
        let Source::Dynamic {
            font,
            texture_style,
        } = source
        else {
            return Ok(0);
        };
        let cells = font.ensure_characters(fonts, text)?;
        while pages.len() < font.page_count() {
            match new_page(font, *texture_style, textures) {
                Some(page) => pages.push(page),
                // The size is limited, so this does not happen.
                None => return Ok(0),
            }
        }
        let size = font.page_pixels();
        let mut images = 0;
        for cell in &cells {
            let Some(page) = pages.get(cell.page) else {
                continue;
            };
            let region = TextureRegion {
                x: cell.x,
                y: cell.y,
                width: cell.width.min(size.saturating_sub(cell.x)),
                height: cell.height.min(size.saturating_sub(cell.y)),
                ..TextureRegion::default()
            };
            if region.width == 0 || region.height == 0 {
                continue;
            }
            images += 1;
            let pixels = self.painter.cell(cell, font, &region, fonts, textures);
            if let Err(error) = textures.write(page.source(), region, &pixels) {
                log::warn!("a glyph of a bitmap font could not be drawn: {error}");
            }
        }
        Ok(images)
    }

    /// A text begins to use a font that was made for its style.
    pub(crate) fn retain(&mut self, id: BitmapFontId) {
        if let Some(made_for) = self.made_for(id) {
            made_for.users += 1;
        }
    }

    pub(crate) fn release(&mut self, id: BitmapFontId) {
        if let Some(made_for) = self.made_for(id) {
            made_for.users = made_for.users.saturating_sub(1);
        }
    }

    fn made_for(&mut self, id: BitmapFontId) -> Option<&mut MadeFor> {
        let index = self.index_of(id)?;
        self.entries[index].made_for.as_mut()
    }

    fn free_unused(&mut self, textures: &mut TextureLibrary) {
        let is_unused = |entry: &Entry| entry.made_for.as_ref().is_some_and(|made| made.users == 0);
        let unused = self.entries.iter().filter(|entry| is_unused(entry)).count();
        let mut excess = unused.saturating_sub(MAX_UNUSED);
        if excess == 0 {
            return;
        }
        self.entries.retain(|entry| {
            let goes = excess > 0 && is_unused(entry);
            if goes {
                excess -= 1;
                for page in &entry.font.pages {
                    textures.destroy(page.source());
                }
            }
            !goes
        });
    }
}

#[cfg(feature = "text")]
fn new_page(
    font: &DynamicBitmapFont,
    style: SamplerStyle,
    textures: &mut TextureLibrary,
) -> Option<Texture> {
    let size = font.page_pixels();
    let has_mipmaps = font.face().metrics().distance_field.is_none();
    let descriptor = TextureDescriptor {
        label: "bitmap font".to_owned(),
        resolution: font.page_resolution(),
        alpha_mode: AlphaMode::Premultiplied,
        mip_level_count: if has_mipmaps { size.ilog2() + 1 } else { 1 },
        generate_mipmaps: has_mipmaps,
        style,
        ..TextureDescriptor::new(size, size)
    };
    let pixels = vec![0; size as usize * size as usize * 4];
    match textures.create(descriptor, pixels) {
        Ok(page) => Some(page.into()),
        Err(error) => {
            log::warn!("a page of a bitmap font could not be made: {error}");
            None
        }
    }
}

#[cfg(feature = "text")]
impl Painter {
    /// The pixels of `region`, which is the cell or a part of it.
    fn cell(
        &mut self,
        cell: &GlyphCell,
        font: &DynamicBitmapFont,
        region: &TextureRegion,
        fonts: &mut FontLibrary,
        textures: &TextureLibrary,
    ) -> Vec<u8> {
        let (width, height) = (region.width as usize, region.height as usize);
        let empty = || vec![0; width * height * 4];
        #[cfg(feature = "distance-fields")]
        if let Some(field) = font.face().metrics().distance_field {
            let pixels = cell.distance_field(fonts, field).unwrap_or_default();
            let rows = pixels.chunks_exact((cell.width as usize * 4).max(4));
            let mut part = empty();
            for (to, from) in part.chunks_exact_mut(width * 4).zip(rows) {
                to.copy_from_slice(&from[..width * 4]);
            }
            return part;
        }
        let mut pixels = empty();
        let scale = font.face().metrics().size / font.face().metrics().rendered_size;
        let result = self.paint(
            &mut Target {
                pixels: &mut pixels,
                width,
                height,
                left: region.x as i32,
                top: region.y as i32,
            },
            cell.draws(),
            &Options {
                resolution: font.page_resolution() * scale,
                pattern_origin: Point::ZERO,
                textures,
            },
            |key| rasterize(fonts, key).map(Rc::new),
            |_, gradient| page_gradient(gradient),
        );
        if let Err(error) = result {
            log::warn!("a glyph of a bitmap font is not complete: {error}");
        }
        pixels
    }
}

/// For [`BitmapText`](crate::bitmap_text::BitmapText).
impl InstalledBitmapFont {
    pub(crate) fn image_of<'a>(&self, glyph: &'a BitmapGlyph) -> Option<&'a (usize, Rectangle)> {
        glyph
            .image
            .as_ref()
            .filter(|(page, _)| *page < self.pages.len())
    }
}
