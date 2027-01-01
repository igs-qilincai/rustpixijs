//! Reader for AngelCode BMFont files in the text and XML flavors.

mod face;
mod text;
mod xml;

use std::collections::HashMap;

use crate::error::TextError;

pub use face::{BitmapFace, BitmapGlyph, BitmapMetrics};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistanceFieldKind {
    /// Distance in every channel.
    Sdf,
    /// Three distances, one per color channel.
    Msdf,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistanceField {
    pub kind: DistanceFieldKind,
    /// Width of the encoded distance range, in texture pixels.
    pub range: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BitmapChar {
    pub id: u32,
    /// Position of the page in `BitmapFontData::pages`, not its id.
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    pub x_advance: f32,
    /// Extra advance keyed by the `id` of the preceding character.
    pub kerning: HashMap<u32, f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitmapFontPage {
    pub id: u32,
    /// Image path relative to the font file.
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BitmapFontData {
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    /// `line_height - base`, or 0 when the file has no base.
    pub base_line_offset: f32,
    pub distance_field: Option<DistanceField>,
    pub pages: Vec<BitmapFontPage>,
    /// Keyed by grapheme cluster, because the format lets a glyph name its own text.
    pub chars: HashMap<String, BitmapChar>,
}

impl BitmapFontData {
    /// Whether `data` looks like a bitmap font, judged by its first bytes only.
    pub fn is_bitmap_font(data: &str) -> bool {
        is_text(data) || is_xml(data)
    }

    pub fn parse(data: &str) -> Result<Self, TextError> {
        let data = data.trim_start_matches('\u{FEFF}');
        let font = if is_text(data) {
            text::parse(data)
        } else if is_xml(data) {
            xml::parse(data)
        } else {
            Err("neither BMFont text nor XML".to_owned())
        };
        font.map_err(TextError::InvalidBitmapFont)
    }
}

fn is_text(data: &str) -> bool {
    data.trim_start_matches('\u{FEFF}')
        .trim_start()
        .strip_prefix("info")
        .is_some_and(|rest| rest.starts_with([' ', '\t']))
}

fn is_xml(data: &str) -> bool {
    data.trim_start_matches('\u{FEFF}')
        .trim_start()
        .starts_with('<')
        && data.match_indices("<font").any(|(at, tag)| {
            data[at + tag.len()..].starts_with(|c: char| c == '>' || c.is_whitespace())
        })
}

/// Attributes of one element, whatever the file flavor.
trait Attributes {
    fn get(&self, name: &str) -> Option<&str>;

    /// Reads the leading integer like `parseInt`, so `"12.5"` and `"12px"` are 12.
    fn int(&self, name: &str) -> Option<i32> {
        let value = self.get(name)?.trim();
        let digits = value.strip_prefix(['-', '+']).unwrap_or(value);
        let end = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        let number: i32 = digits[..end].parse().ok()?;
        Some(if value.starts_with('-') {
            -number
        } else {
            number
        })
    }

    fn number(&self, name: &str) -> f32 {
        self.int(name).unwrap_or(0) as f32
    }
}

#[derive(Default)]
struct Builder {
    font: BitmapFontData,
    /// Character id to key in `chars`.
    letters: HashMap<u32, String>,
    kernings: Vec<(u32, u32, f32)>,
}

impl Builder {
    fn info(&mut self, node: &impl Attributes) -> Result<(), String> {
        self.font.font_family = node.get("face").ok_or("info has no face")?.to_owned();
        self.font.font_size = node.int("size").ok_or("info has no size")? as f32;
        Ok(())
    }

    fn common(&mut self, node: &impl Attributes) -> Result<(), String> {
        let line_height = node.int("lineHeight").ok_or("common has no lineHeight")?;
        self.font.line_height = line_height as f32;
        self.font.base_line_offset = node
            .int("base")
            .map_or(0.0, |base| line_height as f32 - base as f32);
        Ok(())
    }

    fn page(&mut self, node: &impl Attributes) {
        self.font.pages.push(BitmapFontPage {
            id: unsigned(node, "id").unwrap_or(0),
            file: node.get("file").unwrap_or_default().to_owned(),
        });
    }

    fn distance_field(&mut self, node: &impl Attributes) {
        let kind = match node.get("fieldType") {
            Some("sdf") => DistanceFieldKind::Sdf,
            Some("msdf") => DistanceFieldKind::Msdf,
            Some("none") | None => return,
            Some(other) => {
                log::warn!("ignoring unknown distance field type {other:?}");
                return;
            }
        };
        let range = node.number("distanceRange");
        self.font.distance_field = Some(DistanceField { kind, range });
    }

    fn char(&mut self, node: &impl Attributes) {
        // BMFont writes id -1 for the glyph that stands in for missing characters.
        let Some(id) = unsigned(node, "id") else {
            return;
        };
        let letter = match node.get("letter").or_else(|| node.get("char")) {
            Some("space") => " ".to_owned(),
            Some(letter) => letter.to_owned(),
            None => match char::from_u32(id) {
                Some(c) => c.to_string(),
                None => return,
            },
        };
        self.letters.insert(id, letter.clone());
        self.font.chars.insert(
            letter,
            BitmapChar {
                id,
                page: unsigned(node, "page").unwrap_or(0) as usize,
                x: node.number("x"),
                y: node.number("y"),
                width: node.number("width"),
                height: node.number("height"),
                x_offset: node.number("xoffset"),
                y_offset: node.number("yoffset"),
                x_advance: node.number("xadvance"),
                kerning: HashMap::new(),
            },
        );
    }

    fn kerning(&mut self, node: &impl Attributes) {
        if let (Some(first), Some(second)) = (unsigned(node, "first"), unsigned(node, "second")) {
            self.kernings.push((first, second, node.number("amount")));
        }
    }

    fn finish(mut self) -> Result<BitmapFontData, String> {
        for (first, second, amount) in self.kernings {
            let (Some(first), Some(second)) = (self.letters.get(&first), self.letters.get(&second))
            else {
                continue;
            };
            // Several ids can name the same letter, of which `chars` keeps the last.
            let first = self.font.chars.get(first).map(|char| char.id);
            if let (Some(first), Some(char)) = (first, self.font.chars.get_mut(second)) {
                char.kerning.insert(first, amount);
            }
        }
        if self.font.pages.is_empty() {
            return Err("no page".to_owned());
        }
        Ok(self.font)
    }
}

fn unsigned(node: &impl Attributes, name: &str) -> Option<u32> {
    node.int(name).and_then(|value| u32::try_from(value).ok())
}

#[cfg(test)]
mod tests;
