//! What the player needs of `tests/demos.toml`, whose header explains all fields. The page gets the same as JSON.

use rpixi_text::font::FontDescriptor;
use rpixi_text::style::FontStyle;
use serde::Deserialize;

use crate::player::input::InputEvent;

#[derive(Debug, Deserialize)]
pub struct List {
    pub demo: Vec<Entry>,
    pub font: Vec<Font>,
}

#[derive(Debug, Deserialize)]
pub struct Entry {
    pub id: String,
    pub group: String,
    /// Steps.
    pub shots: Vec<u32>,
    pub input: Vec<InputEvent>,
    /// Names of families.
    pub fonts: Vec<String>,
    /// Files below `reference`.
    #[serde(default)]
    pub rasterized: Vec<String>,
    pub p_gpu: String,
    pub r_n: String,
}

/// Families that share their files.
#[derive(Debug, Deserialize)]
pub struct Font {
    pub families: Vec<String>,
    pub faces: Vec<FontFace>,
}

#[derive(Debug, Deserialize)]
pub struct FontFace {
    /// Below `reference`.
    pub file: String,
    /// One number, or the first and the last one of a variable font.
    pub weight: String,
    pub style: Option<String>,
    /// The characters it is used for, if not all.
    pub range: Option<String>,
}

impl List {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.demo.iter().find(|entry| entry.id == id)
    }

    /// The font files of a demo, below `reference`, and what they are registered as.
    pub fn fonts_of(&self, entry: &Entry) -> Vec<(&str, FontDescriptor)> {
        let families = entry.fonts.iter();
        let faces = families.flat_map(|family| {
            let fonts = self.font.iter();
            let fonts = fonts.filter(move |font| font.families.contains(family));
            fonts
                .flat_map(|font| &font.faces)
                .map(move |face| (family, face))
        });
        faces
            .map(|(family, face)| {
                // The library has no ranges. It takes characters that the font of a text lacks from every other family, so
                // a name that no text asks for has the same effect.
                let family = match face.range {
                    Some(_) => format!("{} for {family}", face.file),
                    None => family.clone(),
                };
                let descriptor = FontDescriptor {
                    family: Some(family),
                    weight: face.weight.parse().ok(),
                    style: face.style.as_deref().map(|style| match style {
                        "italic" => FontStyle::Italic,
                        "oblique" => FontStyle::Oblique,
                        _ => FontStyle::Normal,
                    }),
                };
                (face.file.as_str(), descriptor)
            })
            .collect()
    }
}
