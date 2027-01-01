//! SVG documents and paths.

mod draw;
mod export;
mod path_data;
mod xml;

pub(super) use path_data::parse_path_data;
use xml::Element;

use super::GraphicsContext;
use crate::color::ColorError;

/// Why an SVG document could not be read or exported.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum SvgError {
    #[error("SVG precision must be between 0 and 100 decimal places")]
    Precision,
    #[error("SVG export requires finite coordinates and styles and at most 128 MiB of output")]
    Export,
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
    /// sheets and text are ignored. What was drawn before an error stays. For everything else, load the document as a
    /// texture.
    pub fn draw(&self, context: &GraphicsContext) -> Result<(), SvgError> {
        draw::draw(self, context)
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
    exponent: bool,
}

impl<'a> Numbers<'a> {
    /// The numbers of coordinates and path data.
    const fn new(text: &'a str) -> Self {
        Self {
            text,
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
        let has_sign = bytes.first() == Some(&b'-');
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
