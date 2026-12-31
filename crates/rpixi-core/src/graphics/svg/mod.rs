//! SVG documents and paths.

mod draw;
mod image;
mod outline;
mod path_data;
mod reader;
mod sweep;
mod xml;

pub(super) use path_data::parse_path_data;
use xml::Element;

use super::GraphicsContext;
use crate::color::ColorError;
use crate::math::Point;

/// Why SVG could not be read.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum SvgError {
    #[error("there is no <svg> element")]
    NoDocument,
    #[error("malformed path data")]
    PathData,
    #[error("<{element}> needs the attribute {attribute}")]
    MissingAttribute {
        element: String,
        attribute: &'static str,
    },
    #[error(transparent)]
    Color(#[from] ColorError),
}

/// A parsed SVG document.
#[derive(Clone, Debug)]
pub struct SvgDocument {
    elements: Vec<Element>,
    root: usize,
}

impl SvgDocument {
    /// Finds the first `<svg>` element. As in a browser, mistakes in the markup are no errors.
    pub fn parse(text: &str) -> Result<Self, SvgError> {
        let elements = xml::parse(text);
        let is_root = |element: &Element| element.name.eq_ignore_ascii_case("svg");
        let root = elements.iter().position(is_root);
        root.map(|root| Self { elements, root })
            .ok_or(SvgError::NoDocument)
    }

    /// Draws the document like `GraphicsContext.svg` in PixiJS.
    ///
    /// That is much less than what a browser shows: transforms, the view box, dashes, line caps and joins, style
    /// sheets and text are ignored. What was drawn before an error stays.
    pub fn draw(&self, context: &GraphicsContext) -> Result<(), SvgError> {
        draw::draw(self, context)
    }

    /// Width and height in whole pixels when the document is used as an image, as `HTMLImageElement` has them.
    ///
    /// Without the attributes `width` and `height`, this is the largest size within 300 × 150 that has the ratio of
    /// the view box.
    pub fn size(&self) -> Point {
        let [width, height] = image::size(self);
        Point::new(width.round() as f32, height.round() as f32)
    }

    /// Draws the document like a browser does when it stretches the image to `width` × `height` pixels, to make a
    /// texture of it.
    ///
    /// In contrast to [`draw`](Self::draw), transforms, the view box, `preserveAspectRatio`, both fill rules, caps,
    /// joins, dashes, percentages, units, gradients with their transforms, nested documents and `<use>` have an
    /// effect. As in a browser, mistakes are skipped.
    ///
    /// Not supported are style sheets, text, images, clip paths, masks, filters, markers and patterns. A warning in the
    /// log names those that the document contains. The opacity of a group applies to each of its elements. What is
    /// outside of the image is not cut off.
    pub fn draw_image(&self, width: f32, height: f32) -> GraphicsContext {
        image::draw(self, [width, height].map(f64::from))
    }

    fn root(&self) -> &Element {
        &self.elements[self.root]
    }

    fn children(&self, element: &Element) -> impl Iterator<Item = &Element> {
        element.children.iter().map(|index| &self.elements[*index])
    }

    /// An element with everything inside, in the order of the document.
    fn descendants<'a>(&'a self, element: &'a Element) -> impl Iterator<Item = &'a Element> {
        let mut open = vec![element];
        std::iter::from_fn(move || {
            let next = open.pop()?;
            let first = open.len();
            open.extend(self.children(next));
            open[first..].reverse();
            Some(next)
        })
    }
}

/// Like `Number(text)` in JavaScript.
fn to_number(text: &str) -> f64 {
    let text = text.trim();
    if text.is_empty() {
        return 0.0;
    }
    match text.trim_start_matches(['+', '-']) {
        "Infinity" => {}
        digits if digits.starts_with(|first: char| first.is_ascii_alphabetic()) => return f64::NAN,
        _ => {}
    }
    text.parse().unwrap_or(f64::NAN)
}

/// Finds numbers wherever they are.
struct Numbers<'a> {
    text: &'a str,
    /// Whether a sign can be a plus.
    plus: bool,
    exponent: bool,
}

impl<'a> Numbers<'a> {
    /// The numbers of coordinates and path data.
    const fn new(text: &'a str) -> Self {
        Self {
            text,
            plus: false,
            exponent: true,
        }
    }

    /// Length of the number at the start.
    fn length(&self) -> Option<usize> {
        let bytes = self.text.as_bytes();
        let is_digit = |index: usize| bytes.get(index).is_some_and(u8::is_ascii_digit);
        let skip_digits = |mut index: usize| {
            while is_digit(index) {
                index += 1;
            }
            index
        };
        let has_sign = match bytes.first() {
            Some(b'-') => true,
            Some(b'+') => self.plus,
            _ => false,
        };
        let start = usize::from(has_sign);
        let mut end = skip_digits(start);
        if bytes.get(end) == Some(&b'.') && is_digit(end + 1) {
            end = skip_digits(end + 1);
        } else if end == start {
            return None;
        }
        if self.exponent && matches!(bytes.get(end), Some(b'e' | b'E')) {
            let has_sign = matches!(bytes.get(end + 1), Some(b'+' | b'-'));
            let digits = end + 1 + usize::from(has_sign);
            if is_digit(digits) {
                end = skip_digits(digits);
            }
        }
        Some(end)
    }
}

impl Iterator for Numbers<'_> {
    type Item = f64;

    fn next(&mut self) -> Option<f64> {
        while let Some(first) = self.text.chars().next() {
            if let Some(length) = self.length() {
                let (number, rest) = self.text.split_at(length);
                self.text = rest;
                return number.parse().ok();
            }
            self.text = &self.text[first.len_utf8()..];
        }
        None
    }
}

#[cfg(test)]
mod tests;
