//! Finds documents that would overflow the stack, which nothing could catch.

use std::collections::{HashMap, HashSet};

use resvg::usvg::roxmltree::{Document, Node, NodeId};
use svgtypes::IRI;

use super::colors;

/// Whether no path through the elements, what is in them and what they refer to is longer than `limit`.
/// resvg goes down all of them recursively.
///
/// Documents that refer to themselves are too deep as well. Links in style sheets could apply to any element,
/// so all of them are assumed to be on the longest path.
pub fn is_within(document: &Document, limit: u32) -> bool {
    let mut targets = HashMap::<_, Vec<_>>::new();
    let mut sheets = Vec::new();
    for node in document.descendants().filter(Node::is_element) {
        if let Some(id) = node.attribute("id") {
            targets.entry(id).or_default().push(node);
        }
        if node.tag_name().name() == "style" {
            sheets.push(colors::text(node));
        }
    }
    let is_drawn = |id: &&&str| {
        let mut nodes = targets.get(**id).into_iter().flatten();
        nodes.any(|node| !node.tag_name().name().ends_with("Gradient"))
    };
    let styled: HashSet<_> = sheets.iter().flat_map(|sheet| links(sheet)).collect();
    let styled = styled.iter().filter(is_drawn).count();
    let mut search = Search {
        targets,
        known: HashMap::new(),
        limit: limit / (styled as u32 + 1),
    };
    search.height(document.root_element(), 0).is_some()
}

struct Search<'a, 'input> {
    targets: HashMap<&'a str, Vec<Node<'a, 'input>>>,
    known: HashMap<NodeId, u32>,
    limit: u32,
}

impl<'a, 'input> Search<'a, 'input> {
    /// Length of the longest path from an element, which has `level` elements before it.
    fn height(&mut self, node: Node<'a, 'input>, level: u32) -> Option<u32> {
        if let Some(height) = self.known.get(&node.id()) {
            return (level + height <= self.limit).then_some(*height);
        }
        if level >= self.limit {
            return None;
        }
        let mut height = 0;
        for child in node.children().filter(Node::is_element) {
            height = height.max(self.height(child, level + 1)?);
        }
        for attribute in node.attributes() {
            let href = match (attribute.name(), node.tag_name().name()) {
                ("href", "use" | "feImage" | "pattern") => {
                    IRI::from_str(attribute.value()).ok().map(|link| link.0)
                }
                _ => None,
            };
            for id in links(attribute.value()).chain(href) {
                for target in self.targets.get(id).cloned().unwrap_or_default() {
                    height = height.max(self.height(target, level + 1)?);
                }
            }
        }
        self.known.insert(node.id(), height + 1);
        Some(height + 1)
    }
}

/// The names in all `url(#name)` of an attribute or a style sheet, and some that resvg does not accept. In
/// quotes they can have spaces.
fn links(text: &str) -> impl Iterator<Item = &str> {
    text.split("url(").skip(1).filter_map(|rest| {
        let rest = rest.trim_start();
        let link = match rest.chars().next()? {
            quote @ ('"' | '\'') => rest[1..].split(quote).next()?.trim(),
            _ => rest.split([' ', ')']).next()?,
        };
        link.strip_prefix('#')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depth(content: &str) -> u32 {
        let source = format!("<svg>{content}</svg>");
        let document = Document::parse(&source).unwrap();
        (1..100)
            .find(|limit| is_within(&document, *limit))
            .unwrap_or(100)
    }

    #[test]
    fn the_longest_path_counts() {
        for (content, expected) in [
            ("", 1),
            ("<g><g/></g><g><g><g/></g></g>", 4),
            // The document, the path, the mask and what is in it
            (
                r#"<path mask="url(#a)"/><mask id="a"><g><path/></g></mask>"#,
                5,
            ),
            (
                r#"<path style="x:y;fill:url( '#a' ) red"/><pattern id="a"><g/></pattern>"#,
                4,
            ),
            (r##"<use href="#a"/><g id="a"><g><g/></g></g>"##, 5),
            (r##"<use href=" #a "/><g id="a"/><g id="a"><g/></g>"##, 4),
            (
                r##"<a href="#a"/><g id="a"><g><path fill="#a"/></g></g>"##,
                4,
            ),
            (r#"<path mask="url(#b)"/><mask id="a"/>"#, 2),
            // Names with spaces need quotes.
            (
                r#"<path mask="url(' #a b ')"/><mask id="a b"><g/></mask>"#,
                4,
            ),
            (r#"<path mask="url(#a b)"/><mask id="a b"><g/></mask>"#, 3),
            // Only some spaces are none of the name.
            (
                "<use href=' #a\u{a0} '/><g id='a\u{a0}'><g/></g><g id='a'/>",
                4,
            ),
            // resvg reads all parts of a style sheet.
            (
                "<style>a{}<!-- -->a{mask:url(#a)}</style><mask id='a'><g/></mask>",
                6,
            ),
            // Two links that could apply anywhere
            (
                "<style>a{mask:url(#a)} b{mask:url(#b);fill:url(#c)}</style>\
                 <mask id='a'/><mask id='b'/><linearGradient id='c'/>",
                6,
            ),
            (r#"<mask id="a"><path mask="url(#a)"/></mask>"#, 100),
        ] {
            assert_eq!(depth(content), expected, "{content}");
        }
    }
}
