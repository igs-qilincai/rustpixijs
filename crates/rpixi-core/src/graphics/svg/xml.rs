//! A parser that accepts everything, as those for HTML do.

/// Elements that are nested deeper become siblings, as in Chrome.
const DEEPEST_ELEMENT: usize = 512;
/// References to characters are not longer, without `&` and `;`.
const LONGEST_ENTITY: usize = 32;

#[derive(Clone, Debug)]
pub(super) struct Element {
    pub name: String,
    attributes: Vec<(String, String)>,
    /// Indices of elements.
    pub children: Vec<usize>,
}

impl Element {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        let mut attributes = self.attributes.iter();
        let attribute = attributes.find(|(other, _)| other.eq_ignore_ascii_case(name));
        attribute.map(|(_, value)| value.as_str())
    }

    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
}

/// All elements in the order in which they start.
pub(super) fn parse(text: &str) -> Vec<Element> {
    let mut elements: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut rest = text;
    let mut has_unknown_entities = false;
    while let Some((_, tag)) = rest.split_once('<') {
        rest = if let Some(comment) = tag.strip_prefix("!--") {
            after(comment, "-->")
        } else if let Some(text) = tag.strip_prefix("![CDATA[") {
            after(text, "]]>")
        } else if tag.starts_with('!') {
            let end = tag.find(['[', '>']).unwrap_or(tag.len());
            let has_entities = tag[end..].starts_with('[');
            after(if has_entities { after(tag, "]") } else { tag }, ">")
        } else if tag.starts_with('?') {
            after(tag, ">")
        } else if let Some(tag) = tag.strip_prefix('/') {
            let (name, rest) = tag.split_once('>').unwrap_or((tag, ""));
            let is_closed = |index: &usize| elements[*index].is(name.trim_end());
            if let Some(position) = open.iter().rposition(is_closed) {
                open.truncate(position);
            }
            rest
        } else if tag.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_') {
            let Some((element, is_empty, rest)) = parse_tag(tag, &mut has_unknown_entities) else {
                break;
            };
            let index = elements.len();
            elements.push(element);
            if let Some(parent) = open.last() {
                elements[*parent].children.push(index);
            }
            if !is_empty && open.len() < DEEPEST_ELEMENT {
                open.push(index);
            }
            rest
        } else {
            tag
        };
    }
    if has_unknown_entities {
        log::warn!("entities that SVG defines itself are not supported");
    }
    elements
}

fn after<'a>(text: &'a str, end: &str) -> &'a str {
    text.split_once(end).map_or("", |(_, rest)| rest)
}

/// Returns the element, whether it is empty, and what follows. `None` if the tag does not end.
fn parse_tag<'a>(
    tag: &'a str,
    has_unknown_entities: &mut bool,
) -> Option<(Element, bool, &'a str)> {
    let is_end = |c: char| c.is_ascii_whitespace() || c == '/' || c == '>';
    let (name, mut rest) = tag.split_at(tag.find(is_end)?);
    let mut element = Element {
        name: name.to_owned(),
        attributes: Vec::new(),
        children: Vec::new(),
    };
    let mut is_empty = false;
    loop {
        rest = rest.trim_ascii_start();
        if let Some(rest) = rest.strip_prefix('>') {
            return Some((element, is_empty, rest));
        }
        is_empty = rest.starts_with('/');
        if is_empty {
            rest = &rest[1..];
            continue;
        }
        // An attribute can start with the character that would end it, so there is always progress.
        let first = rest.chars().next()?.len_utf8();
        let length = rest[first..].find(|c: char| is_end(c) || c == '=')?;
        let (name, after_name) = rest.split_at(first + length);
        rest = after_name.trim_ascii_start();
        let mut value = "";
        if let Some(after_sign) = rest.strip_prefix('=') {
            let after_sign = after_sign.trim_ascii_start();
            let quote = after_sign.chars().next()?;
            (value, rest) = if quote == '"' || quote == '\'' {
                after_sign[1..].split_once(quote)?
            } else {
                after_sign.split_at(after_sign.find(|c: char| c.is_ascii_whitespace() || c == '>')?)
            };
        }
        let value = replace_entities(value, has_unknown_entities);
        element.attributes.push((name.to_owned(), value));
    }
}

fn replace_entities(mut text: &str, has_unknown: &mut bool) -> String {
    let mut replaced = String::with_capacity(text.len());
    while let Some((before, entity)) = text.split_once('&') {
        replaced.push_str(before);
        text = entity;
        let mut bytes = entity.bytes().take(LONGEST_ENTITY + 1);
        let character = bytes.position(|byte| byte == b';').and_then(|end| {
            let (name, rest) = (&entity[..end], &entity[end + 1..]);
            let character = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let Some(number) = name.strip_prefix('#') else {
                        *has_unknown |= name.starts_with(char::is_alphabetic);
                        return None;
                    };
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(number) => u32::from_str_radix(number, 16),
                        None => number.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((character, rest))
        });
        match character {
            Some((character, rest)) => {
                replaced.push(character);
                text = rest;
            }
            None => replaced.push('&'),
        }
    }
    replaced.push_str(text);
    replaced
}
