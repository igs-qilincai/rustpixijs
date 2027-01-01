// Ported from PixiJS v8.24.0: src/scene/text/canvas/utils/parseTaggedText.ts
//! Text with tags such as `<name>…</name>`, whose styles are in `TextStyle::tag_styles`.

use std::borrow::Cow;

use crate::style::{TagStyle, TextStyle};

/// A piece of tagged text with the style of the tags around it.
#[derive(Debug, Clone, PartialEq)]
pub struct TaggedRun<'a> {
    pub text: &'a str,
    pub style: Cow<'a, TextStyle>,
}

/// Whether `text` has to be parsed. Nothing is a tag without styles for tags.
pub fn has_tags(text: &str, style: &TextStyle) -> bool {
    !tags(style).is_empty() && text.contains('<')
}

/// Splits `text` at its tags. Tags without a style, closing tags that do not match the last open one and single angle
/// brackets are ordinary text. Tags may be nested, and may stay open.
pub fn parse_tagged_text<'a>(text: &'a str, style: &'a TextStyle) -> Vec<TaggedRun<'a>> {
    let mut styles = vec![Cow::Borrowed(style)];
    let mut runs = Vec::new();
    if !has_tags(text, style) {
        let style = Cow::Borrowed(style);
        return vec![TaggedRun { text, style }];
    }
    parse(text, tags(style), |event| match event {
        TagEvent::Open { parent, tag, .. } => {
            let mut merged = styles[parent].clone().into_owned();
            merged.apply(tag);
            styles.push(Cow::Owned(merged));
        }
        TagEvent::Text { text, style } => runs.push(TaggedRun {
            text,
            style: styles[style].clone(),
        }),
    });
    runs
}

/// What is left without the tags.
pub fn plain_text<'a>(text: &'a str, style: &TextStyle) -> Cow<'a, str> {
    if !has_tags(text, style) {
        return Cow::Borrowed(text);
    }
    let mut plain = String::with_capacity(text.len());
    parse(text, tags(style), |event| {
        if let TagEvent::Text { text, .. } = event {
            plain.push_str(text);
        }
    });
    Cow::Owned(plain)
}

pub(crate) enum TagEvent<'a, 's> {
    /// Adds a style: 1 for the first event, 2 for the next and so on. 0 is the style of the text.
    Open {
        /// Number of the style it changes.
        parent: usize,
        /// Position in `TextStyle::tag_styles`.
        index: usize,
        tag: &'s TagStyle,
    },
    /// Never empty if there are styles for tags.
    Text { text: &'a str, style: usize },
}

fn tags(style: &TextStyle) -> &[(String, TagStyle)] {
    style.tag_styles.as_deref().unwrap_or_default()
}

pub(crate) fn parse<'a, 's>(
    text: &'a str,
    tags: &'s [(String, TagStyle)],
    mut handle: impl FnMut(TagEvent<'a, 's>),
) {
    if tags.is_empty() {
        handle(TagEvent::Text { text, style: 0 });
        return;
    }
    // Name and number of the style for every open tag.
    let mut open: Vec<(&str, usize)> = Vec::new();
    let mut styles = 1;
    let mut run_start = 0;
    let mut at = 0;

    while let Some(found) = text[at..].find(['<', '>']) {
        let start = at + found;
        at = start + 1;
        if text.as_bytes()[start] == b'>' {
            continue;
        }
        // Another opening bracket before the closing one makes this one a character.
        let Some(length) = text[at..].find(['<', '>']) else {
            break;
        };
        let end = at + length;
        if text.as_bytes()[end] == b'<' {
            at = end;
            continue;
        }

        let content = &text[at..end];
        at = end + 1;
        let current = open.last().map_or(0, |tag| tag.1);
        let mut flush = |handle: &mut dyn FnMut(TagEvent<'a, 's>)| {
            if run_start < start {
                let text = &text[run_start..start];
                handle(TagEvent::Text {
                    text,
                    style: current,
                });
            }
            run_start = end + 1;
        };
        if let Some(name) = content.strip_prefix('/') {
            if open.last().is_some_and(|tag| tag.0 == name.trim()) {
                flush(&mut handle);
                open.pop();
            }
        } else {
            let name = content.trim();
            // As in a JavaScript object, the last of several with the same name counts.
            let Some(index) = tags.iter().rposition(|tag| tag.0 == name) else {
                continue;
            };
            flush(&mut handle);
            handle(TagEvent::Open {
                parent: current,
                index,
                tag: &tags[index].1,
            });
            open.push((name, styles));
            styles += 1;
        }
    }

    if run_start < text.len() {
        handle(TagEvent::Text {
            text: &text[run_start..],
            style: open.last().map_or(0, |tag| tag.1),
        });
    }
}
