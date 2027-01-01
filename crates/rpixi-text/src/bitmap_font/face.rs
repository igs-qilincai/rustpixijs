use std::collections::HashMap;

use rpixi_core::interface::Revision;
use rpixi_core::shapes::Rectangle;

use super::{BitmapFontData, DistanceField};

/// A character of a [`BitmapFace`], in the units of the font.
#[derive(Debug, Clone, PartialEq)]
pub struct BitmapGlyph {
    /// What it stands for. That can be several code points, such as a letter with accents.
    pub text: Box<str>,
    /// Number of the page, and where the image is there. `None` if there is nothing to draw.
    pub image: Option<(usize, Rectangle)>,
    /// From the pen to the top left corner of the image.
    pub x_offset: f32,
    pub y_offset: f32,
    pub x_advance: f32,
}

/// Sizes of a [`BitmapFace`], and how its images are drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BitmapMetrics {
    /// Font size that positions and advances are meant for.
    pub size: f32,
    /// Font size of the images. Differs from `size` if they were drawn larger or smaller.
    pub rendered_size: f32,
    /// Height of the letters, which a larger line height is centered around.
    pub font_height: f32,
    pub line_height: f32,
    pub base_line_offset: f32,
    pub distance_field: Option<DistanceField>,
    /// Whether the images take the color of the text. Others have their own colors.
    pub is_tintable: bool,
}

impl BitmapMetrics {
    /// Everything as large as the font size.
    pub const fn new(size: f32) -> Self {
        Self {
            size,
            rendered_size: size,
            font_height: size,
            line_height: size,
            base_line_offset: 0.0,
            distance_field: None,
            is_tintable: true,
        }
    }
}

/// What laying out and drawing bitmap text needs to know about a font, prepared for quick access.
///
/// Glyphs have numbers, in the order of [`glyphs`](Self::glyphs). They never change, so textures can be kept in a list
/// of the same order.
#[derive(Debug, Clone)]
pub struct BitmapFace {
    /// Changes whenever the face does.
    id: Revision,
    metrics: BitmapMetrics,
    glyphs: Vec<BitmapGlyph>,
    /// Numbers of the glyphs for single ASCII characters, or `MISSING`.
    ascii: [u32; 128],
    others: HashMap<Box<str>, u32>,
    /// By the numbers of the glyph before and of the glyph itself.
    kerning: HashMap<(u32, u32), f32>,
}

const MISSING: u32 = u32::MAX;

impl BitmapFace {
    /// A face without glyphs.
    pub fn new(metrics: BitmapMetrics) -> Self {
        Self {
            id: Revision::next(),
            metrics,
            glyphs: Vec::new(),
            ascii: [MISSING; 128],
            others: HashMap::new(),
            kerning: HashMap::new(),
        }
    }

    /// The same for an unchanged face.
    pub fn id(&self) -> Revision {
        self.id
    }

    pub fn metrics(&self) -> &BitmapMetrics {
        &self.metrics
    }

    pub fn glyphs(&self) -> &[BitmapGlyph] {
        &self.glyphs
    }

    pub fn find(&self, text: &str) -> Option<u32> {
        match *text.as_bytes() {
            [byte] if byte < 128 => Some(self.ascii[usize::from(byte)]).filter(|at| *at != MISSING),
            _ => self.others.get(text).copied(),
        }
    }

    /// Extra advance between two glyphs.
    pub fn kerning(&self, previous: u32, next: u32) -> f32 {
        if self.kerning.is_empty() {
            return 0.0;
        }
        self.kerning.get(&(previous, next)).copied().unwrap_or(0.0)
    }

    /// Adds a glyph, or replaces the one for the same text, and returns its number.
    pub fn insert(&mut self, glyph: BitmapGlyph) -> u32 {
        self.id = Revision::next();
        if let Some(number) = self.find(&glyph.text) {
            self.glyphs[number as usize] = glyph;
            return number;
        }
        let number = self.glyphs.len() as u32;
        match *glyph.text.as_bytes() {
            [byte] if byte < 128 => self.ascii[usize::from(byte)] = number,
            _ => {
                self.others.insert(glyph.text.clone(), number);
            }
        }
        self.glyphs.push(glyph);
        number
    }

    pub fn set_kerning(&mut self, previous: u32, next: u32, amount: f32) {
        self.id = Revision::next();
        if amount == 0.0 {
            self.kerning.remove(&(previous, next));
        } else {
            self.kerning.insert((previous, next), amount);
        }
    }

    /// Width of the distance range in pixels of the screen, for the shader that draws distance fields. `world_scale` is
    /// the mean scale of the text.
    pub fn screen_distance(&self, font_size: f32, world_scale: f32) -> f32 {
        let range = self.metrics.distance_field.map_or(0.0, |field| field.range);
        world_scale * range * font_size / self.metrics.rendered_size
    }
}

impl From<&BitmapFontData> for BitmapFace {
    fn from(data: &BitmapFontData) -> Self {
        let mut face = Self::new(BitmapMetrics {
            line_height: data.line_height,
            base_line_offset: data.base_line_offset,
            distance_field: data.distance_field,
            ..BitmapMetrics::new(data.font_size)
        });
        let mut chars: Vec<_> = data.chars.iter().collect();
        chars.sort_unstable_by_key(|(text, _)| *text);
        // Kerning refers to ids, which several characters can share if the file is odd.
        let mut by_id: HashMap<u32, Vec<u32>> = HashMap::new();
        for (text, char) in &chars {
            let frame = Rectangle::new(char.x, char.y, char.width, char.height);
            let is_empty = char.width == 0.0 || char.height == 0.0;
            let number = face.insert(BitmapGlyph {
                text: text.as_str().into(),
                image: (!is_empty).then_some((char.page, frame)),
                x_offset: char.x_offset,
                y_offset: char.y_offset,
                x_advance: char.x_advance,
            });
            by_id.entry(char.id).or_default().push(number);
        }
        for (number, (_, char)) in chars.iter().enumerate() {
            for (id, amount) in &char.kerning {
                for previous in by_id.get(id).into_iter().flatten() {
                    face.set_kerning(*previous, number as u32, *amount);
                }
            }
        }
        face
    }
}
