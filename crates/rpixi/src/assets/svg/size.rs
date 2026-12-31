//! How large Chrome draws an SVG file.

use std::ops::Range;

use crate::assets::url::parse_float;

const DEFAULT: (f32, f32) = (300.0, 150.0);

/// What the start of a document says about its size.
pub struct Layout<'a> {
    source: &'a str,
    root: Root<'a>,
    /// Width and height, if they are neither missing nor in percent.
    fixed: (Option<f32>, Option<f32>),
    has_view_box: bool,
    /// The size in which everything has its place, in CSS pixels. It is stretched to that of the image.
    pub exact: (f32, f32),
    /// The size of the image if nothing else is asked for, in CSS pixels.
    pub width: f32,
    pub height: f32,
    /// Whether an empty `viewBox` hides everything.
    pub is_blank: bool,
}

impl<'a> Layout<'a> {
    /// Lengths in percent do not count. If width or height is missing, it follows from the other one and the
    /// proportions of `viewBox`. If both are missing, the image is as large as fits into 300 x 150.
    pub fn new(source: &'a str) -> Self {
        let root = Root::find(source);
        let fixed = (
            root.get("width").and_then(length),
            root.get("height").and_then(length),
        );
        let is_stretched = root
            .get("preserveAspectRatio")
            .is_some_and(|value| value.split_whitespace().next() == Some("none"));
        let view_box = root.get("viewBox").and_then(view_box_size);
        let ratio = view_box
            .map(|(width, height)| (width / height) as f32)
            .filter(|ratio| ratio.is_finite() && *ratio > 0.0);
        let (width, height) = match (fixed.0, fixed.1, ratio) {
            (Some(width), Some(height), _) => (width, height),
            _ if is_stretched => DEFAULT,
            (Some(width), None, Some(ratio)) => (width, width / ratio),
            (None, Some(height), Some(ratio)) => (height * ratio, height),
            (None, None, Some(ratio)) if ratio > DEFAULT.0 / DEFAULT.1 => {
                (DEFAULT.0, DEFAULT.0 / ratio)
            }
            (None, None, Some(ratio)) => (DEFAULT.1 * ratio, DEFAULT.1),
            (width, height, None) => (width.unwrap_or(DEFAULT.0), height.unwrap_or(DEFAULT.1)),
        };
        Self {
            source,
            root,
            fixed,
            has_view_box: view_box.is_some(),
            exact: (width, height),
            width: width.round(),
            height: height.round(),
            is_blank: view_box.is_some_and(|(width, height)| width == 0.0 || height == 0.0),
        }
    }

    /// The document that resvg has to draw in the exact size, for an image with this many pixels.
    ///
    /// Without a `viewBox`, what is missing or in percent refers to the pixels, and the content does not grow
    /// with them.
    pub fn document(&self, pixels: (f32, f32)) -> String {
        let Self { root, fixed, .. } = self;
        let mut attributes = format!(r#" width="{}" height="{}""#, self.exact.0, self.exact.1);
        if !self.has_view_box {
            let part = |name| root.get(name).and_then(percentage).unwrap_or(1.0);
            attributes += &format!(
                r#" viewBox="0 0 {} {}" preserveAspectRatio="none""#,
                fixed.0.unwrap_or_else(|| pixels.0 * part("width")),
                fixed.1.unwrap_or_else(|| pixels.1 * part("height")),
            );
        }
        root.with(self.source, &attributes, |name| match name {
            "width" | "height" => true,
            "viewBox" | "preserveAspectRatio" => !self.has_view_box,
            _ => false,
        })
    }
}

/// The start tag of the first element, if that is `svg`.
#[derive(Default)]
struct Root<'a> {
    name_end: usize,
    attributes: Vec<Attribute<'a>>,
}

struct Attribute<'a> {
    name: &'a str,
    value: &'a str,
    /// Where it is in the document.
    range: Range<usize>,
}

impl<'a> Root<'a> {
    fn find(source: &'a str) -> Self {
        Self::read(source).unwrap_or_default()
    }

    fn get(&self, name: &str) -> Option<&'a str> {
        let mut attributes = self.attributes.iter();
        attributes
            .find(|attribute| attribute.name == name)
            .map(|attribute| attribute.value)
    }

    /// The document with other attributes instead of some that it has.
    fn with(&self, source: &str, attributes: &str, is_replaced: impl Fn(&str) -> bool) -> String {
        let mut result = source[..self.name_end].to_owned();
        if self.name_end > 0 {
            result += attributes;
        }
        let mut end = self.name_end;
        for attribute in self.attributes.iter().filter(|one| is_replaced(one.name)) {
            result += &source[end..attribute.range.start];
            end = attribute.range.end;
        }
        result + &source[end..]
    }

    fn read(source: &'a str) -> Option<Self> {
        // Skips the declaration, comments and the document type.
        let mut at = 0;
        let start = loop {
            at += source[at..].find('<')? + 1;
            let rest = &source[at..];
            let end = if rest.starts_with("!--") {
                "-->"
            } else if rest.starts_with(['!', '?']) {
                ">"
            } else {
                break at;
            };
            at += rest.find(end)? + end.len();
        };
        let tag = &source[start..];
        let name = &tag[..tag.find(|c: char| c.is_whitespace() || c == '>' || c == '/')?];
        if name != "svg" && !name.ends_with(":svg") {
            return None;
        }
        let name_end = start + name.len();
        let mut attributes = Vec::new();
        let mut at = name_end;
        while let Some((attribute, end)) = Attribute::read(source, at) {
            attributes.push(attribute);
            at = end;
        }
        Some(Self {
            name_end,
            attributes,
        })
    }
}

impl<'a> Attribute<'a> {
    /// The next attribute and where it ends.
    fn read(source: &'a str, at: usize) -> Option<(Self, usize)> {
        let start = source.len() - source[at..].trim_start().len();
        let (name, rest) = source[start..].split_once('=')?;
        if name.contains(['>', '<']) {
            return None;
        }
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, rest) = rest[1..].split_once(quote)?;
        let end = source.len() - rest.len();
        let attribute = Self {
            name: name.trim(),
            value,
            range: start..end,
        };
        Some((attribute, end))
    }
}

/// A length in CSS pixels, at the default font size. `None` for percentages and mistakes.
fn length(text: &str) -> Option<f32> {
    let text = text.trim();
    let number = parse_float(text)?;
    let unit = text.trim_start_matches(|c: char| c.is_ascii_digit() || "+-.".contains(c));
    let unit = match unit.strip_prefix(['e', 'E']) {
        // An exponent, unless it is the unit `em` or `ex`.
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit() || "+-".contains(c)) => {
            rest.trim_start_matches(|c: char| c.is_ascii_digit() || "+-".contains(c))
        }
        _ => unit,
    };
    let pixels = match unit.to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 101.6,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "em" | "rem" => 16.0,
        "ex" => 8.296_875,
        "vw" | "vh" | "vmin" | "vmax" => 0.0,
        _ => return None,
    };
    let value = (number * pixels) as f32;
    value.is_finite().then_some(value.max(0.0))
}

/// The part of the whole that a length in percent stands for.
fn percentage(text: &str) -> Option<f32> {
    text.trim_end().strip_suffix('%')?;
    Some(parse_float(text)?.max(0.0) as f32 / 100.0)
}

/// `None` if Chrome ignores the attribute.
fn view_box_size(text: &str) -> Option<(f64, f64)> {
    let mut numbers = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|part| !part.is_empty())
        .map(parse_float);
    let (_, _) = (numbers.next()??, numbers.next()??);
    let (width, height) = (numbers.next()??, numbers.next()??);
    (width >= 0.0 && height >= 0.0).then_some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The sizes themselves are tested in tests/assets/svg.rs, on the web as well.

    #[test]
    fn only_the_first_element_changes() {
        for (source, expected) in [
            (
                r#"<!-- <svg width="1"> --><svg a='1' width = '3' b="2"><svg width="5"/></svg>"#,
                r#"<!-- <svg width="1"> --><svg width="3" height="150" viewBox="0 0 3 150" preserveAspectRatio="none" a='1'  b="2"><svg width="5"/></svg>"#,
            ),
            (
                r#"<s:svg height="10" viewBox="0 0 4 2" preserveAspectRatio="xMinYMin"/>"#,
                r#"<s:svg width="20" height="10"  viewBox="0 0 4 2" preserveAspectRatio="xMinYMin"/>"#,
            ),
            (
                r#"<svg viewBox="0 0 1226 349"/>"#,
                r#"<svg width="300" height="85.39967" viewBox="0 0 1226 349"/>"#,
            ),
            (
                r#"<!DOCTYPE svg [<!ENTITY a "b">]><svg viewBox="0 0 5"></svg>"#,
                r#"<!DOCTYPE svg [<!ENTITY a "b">]><svg width="300" height="150" viewBox="0 0 300 150" preserveAspectRatio="none" ></svg>"#,
            ),
        ] {
            let layout = Layout::new(source);
            assert_eq!(layout.document((layout.width, layout.height)), expected);
        }
    }

    #[test]
    fn anything_has_a_size() {
        for source in [
            "",
            "<",
            "<svg",
            "<!--",
            "<html width='5'>",
            "<svg a",
            "<svg a=",
            "<svg a='",
            "<svg width=\"é",
            "<svg width>='5'",
        ] {
            let layout = Layout::new(source);
            assert_eq!((layout.width, layout.height), DEFAULT, "{source}");
            layout.document(DEFAULT);
        }
    }
}
