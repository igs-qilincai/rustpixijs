// The tag subset of PixiJS v8.24.0 src/scene/text-html (MIT, see THIRD_PARTY_NOTICES.md).
use std::borrow::Cow;

use rpixi_core::color::Color;

use crate::style::{FillStyle, FontStyle, TagStyle, TextStyle, parse_font_families};
use crate::tagged::TagEvent;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Decoration {
    pub underline: bool,
    pub strike: bool,
}

struct Open {
    name: String,
    index: usize,
    size: f32,
}

/// Emits the same style indices as the tagged text parser. Decoded text
/// never goes back through the scanner, including literal angle brackets.
pub(crate) fn parse_html(
    mut rest: &str,
    base: &TextStyle,
    mut visit: impl FnMut(TagEvent<'_, '_>),
) -> Vec<Decoration> {
    let mut stack: Vec<Open> = Vec::new();
    let mut decorations = vec![Decoration::default()];
    let mut line_has_text = false;
    let mut paragraph_ended = false;
    while !rest.is_empty() {
        let parent = stack.last().map_or(0, |open| open.index);
        let Some(after) = rest.strip_prefix('<') else {
            let end = rest.find('<').unwrap_or(rest.len());
            let text = decode(&rest[..end]);
            rest = &rest[end..];
            if paragraph_ended {
                visit(TagEvent::Text {
                    text: "\n",
                    style: parent,
                });
                paragraph_ended = false;
            }
            let text = if base.white_space.collapses_newlines() && text.contains(['\r', '\n']) {
                Cow::Owned(text.replace("\r\n", " ").replace(['\r', '\n'], " "))
            } else {
                text
            };
            visit(TagEvent::Text {
                text: &text,
                style: parent,
            });
            line_has_text = !text.ends_with(['\r', '\n']);
            continue;
        };
        // A second opening bracket ends a broken tag. An incomplete one at
        // the end of the input is discarded.
        let Some(end) = tag_boundary(after) else {
            break;
        };
        if after.as_bytes()[end] == b'<' {
            rest = &after[end..];
            continue;
        }
        let tag = after[..end].trim();
        rest = &after[end + 1..];
        if let Some(closing) = tag.strip_prefix('/') {
            if stack
                .last()
                .is_some_and(|open| open.name.eq_ignore_ascii_case(closing.trim()))
            {
                stack.pop();
                if closing.trim().eq_ignore_ascii_case("p") {
                    paragraph_ended = line_has_text;
                }
            }
            continue;
        }
        let body = tag.trim_end_matches('/').trim_end();
        let (name, attributes) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
        let name = name.to_ascii_lowercase();
        match name.as_str() {
            "br" => {
                visit(TagEvent::Text {
                    text: "\n",
                    style: parent,
                });
                line_has_text = false;
                paragraph_ended = false;
                continue;
            }
            "p" => paragraph_ended = line_has_text,
            "b" | "strong" | "i" | "em" | "u" | "s" | "span" => {}
            _ => continue,
        }
        if tag.ends_with('/') {
            continue;
        }
        let mut style = base.tag_style(&name).cloned().unwrap_or_default();
        let mut decoration = decorations[parent];
        let size = stack.last().map_or(base.font_size, |open| open.size);
        match name.as_str() {
            "b" | "strong" => {
                style.font_weight.get_or_insert(700);
            }
            "i" | "em" => {
                style.font_style.get_or_insert(FontStyle::Italic);
            }
            "u" => decoration.underline = true,
            "s" => decoration.strike = true,
            "span" => inline(&mut style, attributes, size),
            _ => {}
        }
        let index = decorations.len();
        visit(TagEvent::Open {
            parent,
            index: index - 1,
            tag: &style,
        });
        decorations.push(decoration);
        stack.push(Open {
            name,
            index,
            size: style.font_size.unwrap_or(size),
        });
    }
    decorations
}

// An unescaped '<' starts recovery from a broken tag even if the preceding
// attribute never closed. A '>' in a quoted value is ordinary text.
fn tag_boundary(after: &str) -> Option<usize> {
    let mut quote = None;
    for (offset, byte) in after.bytes().enumerate() {
        match byte {
            b'<' => return Some(offset),
            b'>' if quote.is_none() => return Some(offset),
            b'"' | b'\'' if quote.is_none() => quote = Some(byte),
            _ if quote == Some(byte) => quote = None,
            _ => {}
        }
    }
    None
}

/// Recognize a quoted style attribute even when it follows unrelated attributes.
fn inline(style: &mut TagStyle, mut rest: &str, size: f32) {
    while !rest.trim_start().is_empty() {
        rest = rest.trim_start();
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let name = &rest[..end];
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let Some(quote @ ('\'' | '"')) = value.chars().next() else {
            rest = value
                .split_once(char::is_whitespace)
                .map_or("", |(_, tail)| tail);
            continue;
        };
        let Some((css, tail)) = value[1..].split_once(quote) else {
            break;
        };
        rest = tail;
        if name.eq_ignore_ascii_case("style") {
            for declaration in decode(css).split(';') {
                let Some((property, value)) = declaration.split_once(':') else {
                    continue;
                };
                apply(style, property.trim(), value.trim(), size);
            }
        }
    }
}

fn apply(style: &mut TagStyle, property: &str, value: &str, size: f32) {
    match property.to_ascii_lowercase().as_str() {
        "color" => {
            if let Ok(color) = Color::new(value) {
                style.fill = Some(FillStyle {
                    color: color.to_rgb_array(),
                    alpha: color.alpha(),
                    ..FillStyle::default()
                });
            }
        }
        "font-family" => {
            let families = parse_font_families(value);
            if !families.is_empty() {
                style.font_family = Some(families)
            }
        }
        "font-size" => {
            let value = value.to_ascii_lowercase();
            let (number, scale) = if let Some(em) = value.strip_suffix("em") {
                (em, size)
            } else if let Some(pct) = value.strip_suffix('%') {
                (pct, size / 100.)
            } else {
                (value.strip_suffix("px").unwrap_or(&value), 1.)
            };
            if let Ok(n) = number.trim().parse::<f32>()
                && (n * scale).is_finite()
                && n > 0.
            {
                style.font_size = Some(n * scale);
            }
        }
        "font-weight" => {
            let weight = match value.to_ascii_lowercase().as_str() {
                "bold" => Some(700),
                "normal" => Some(400),
                _ => value.parse::<u16>().ok().filter(|n| (1..=1000).contains(n)),
            };
            if weight.is_some() {
                style.font_weight = weight
            }
        }
        _ => {}
    }
}

fn decode(text: &str) -> Cow<'_, str> {
    let Some((first, mut rest)) = text.split_once('&') else {
        return Cow::Borrowed(text);
    };
    let mut decoded = first.to_owned();
    loop {
        // A malformed entity cannot consume the next one. Limit the search
        // to keep runs of ampersands linear.
        let entity = rest
            .as_bytes()
            .iter()
            .take(12)
            .position(|&b| b == b';')
            .and_then(|end| character(&rest[..end]).map(|c| (c, end)));
        if let Some((c, end)) = entity {
            decoded.push(c);
            rest = &rest[end + 1..];
        } else {
            decoded.push('&');
        }
        let Some((part, more)) = rest.split_once('&') else {
            break;
        };
        decoded.push_str(part);
        rest = more;
    }
    decoded.push_str(rest);
    Cow::Owned(decoded)
}

fn character(code: &str) -> Option<char> {
    match code {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ if code.eq_ignore_ascii_case("nbsp") => Some('\u{a0}'),
        _ => {
            let number = code.strip_prefix('#')?;
            let value = if let Some(hex) = number.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                number.parse().ok()?
            };
            char::from_u32(value)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_underline_and_strike_end_independently() {
        let mut runs = Vec::new();
        let styles = parse_html(
            "<u>a<s>b</s><b>c</b></u>d<s>e</s>",
            &TextStyle::default(),
            |event| {
                if let TagEvent::Text { style, .. } = event {
                    runs.push(style)
                }
            },
        );
        let flags: Vec<_> = runs
            .into_iter()
            .map(|i| (styles[i].underline, styles[i].strike))
            .collect();
        assert_eq!(
            flags,
            [
                (true, false),
                (true, true),
                (true, false),
                (false, false),
                (false, true)
            ]
        );
    }

    #[test]
    fn incomplete_tags_and_entities_do_not_stop_later_text() {
        let mut visible = String::new();
        parse_html(
            "<broken<again<span style='color:blue'>λ&amp;中 &#x1f573; &#xD800; &other;&lt;i&gt;</span><end",
            &TextStyle::default(),
            |event| {
                if let TagEvent::Text { text, .. } = event {
                    visible.push_str(text)
                }
            },
        );
        assert_eq!(visible, "λ&中 \u{1f573} &#xD800; &other;<i>");
    }
}
