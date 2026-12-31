// Ported from PixiJS v8.24.0: src/scene/text-bitmap/asset/bitmapFontXMLParser.ts and
// bitmapFontXMLStringParser.ts

use roxmltree::{Document, Node};

use super::{Attributes, BitmapFontData, Builder};

impl Attributes for Node<'_, '_> {
    fn get(&self, name: &str) -> Option<&str> {
        self.attribute(name)
    }
}

pub(super) fn parse(data: &str) -> Result<BitmapFontData, String> {
    let document = Document::parse(data.trim_start()).map_err(|error| error.to_string())?;
    let first = |name: &str| {
        let mut nodes = document.descendants();
        nodes.find(|node| node.has_tag_name(name))
    };

    let mut font = Builder::default();
    font.info(&first("info").ok_or("no info element")?)?;
    font.common(&first("common").ok_or("no common element")?)?;
    if let Some(node) = first("distanceField") {
        font.distance_field(&node);
    }
    for node in document.descendants() {
        match node.tag_name().name() {
            "page" => font.page(&node),
            "char" => font.char(&node),
            "kerning" => font.kerning(&node),
            _ => {}
        }
    }
    font.finish()
}
