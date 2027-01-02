//! A limited set of HTML tags laid out by the same text engine on the
//! desktop and the web. Markup is never inserted into a document.
//!
//! Supports bold (`b`, `strong`), italic (`i`, `em`), underline (`u`),
//! strike-through (`s`), paragraphs (`p`), line breaks (`br`) and `span`
//! with inline color, font-size, font-weight and font-family declarations.
//! Other tags are ignored. Use [`TextStyle::tag_styles`] to style a tag.

pub(crate) mod lines;
mod parse;
mod view;

pub use view::{HtmlText, default_auto_generate_mipmaps, set_default_auto_generate_mipmaps};

pub(crate) use parse::{Decoration, parse_html};

use crate::TextError;
use crate::font::FontLibrary;
use crate::layout::TextLayout;
use crate::style::TextStyle;

/// Measures and shapes HTML text. As for [`layout_text`](crate::layout::layout_text),
/// each line and span refers to the text without its tags.
pub fn layout_html_text(
    fonts: &mut FontLibrary,
    markup: &str,
    style: &TextStyle,
) -> Result<TextLayout, TextError> {
    let mut layout = TextLayout::default();
    layout.update_html(fonts, markup, style)?;
    Ok(layout)
}
