// Ported from PixiJS v8.24.0: src/scene/text-bitmap/asset/bitmapFontTextParser.ts

use super::{Attributes, BitmapFontData, Builder};

struct Line<'a>(Vec<(&'a str, &'a str)>);

impl Attributes for Line<'_> {
    fn get(&self, name: &str) -> Option<&str> {
        // The last one wins when a name is repeated.
        let found = self.0.iter().rev().find(|(key, _)| *key == name);
        found.map(|(_, value)| *value)
    }
}

/// Reads `name=value` and `name="value"` pairs, skipping anything else.
fn attributes(mut rest: &str) -> Line<'_> {
    let mut pairs = Vec::new();
    while let Some(equals) = rest.find('=') {
        let before = &rest[..equals];
        let name_start = before
            .rfind(|c: char| !c.is_ascii_alphabetic())
            .map_or(0, |at| {
                at + before[at..].chars().next().map_or(1, char::len_utf8)
            });
        let name = &before[name_start..];
        let after = &rest[equals + 1..];

        let (value, end) = if let Some(quoted) = after.strip_prefix('"') {
            // A quote is itself a valid letter: letter=""".
            let closing = if quoted.starts_with("\"\"") {
                Some(1)
            } else {
                quoted.find('"')
            };
            match closing {
                Some(end) => (&quoted[..end], end + 2),
                None => (quoted.trim_end(), after.len()),
            }
        } else {
            let end = after.find(char::is_whitespace).unwrap_or(after.len());
            (&after[..end], end)
        };
        if !name.is_empty() {
            pairs.push((name, value));
        }
        rest = &after[end..];
    }
    Line(pairs)
}

pub(super) fn parse(data: &str) -> Result<BitmapFontData, String> {
    let mut font = Builder::default();
    let (mut has_info, mut has_common, mut has_distance_field) = (false, false, false);

    for line in data.split(['\n', '\r']) {
        let line = line.trim_start();
        let Some((name, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let node = attributes(rest);
        match name {
            "info" if !has_info => {
                font.info(&node)?;
                has_info = true;
            }
            "common" if !has_common => {
                font.common(&node)?;
                has_common = true;
            }
            "distanceField" if !has_distance_field => {
                font.distance_field(&node);
                has_distance_field = true;
            }
            "page" => font.page(&node),
            "char" => font.char(&node),
            "kerning" => font.kerning(&node),
            _ => {}
        }
    }

    if !has_info || !has_common {
        return Err("info or common line is missing".to_owned());
    }
    font.finish()
}
