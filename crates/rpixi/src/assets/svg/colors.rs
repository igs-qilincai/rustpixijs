//! Rewrites colors that browsers understand and resvg does not. It draws them black, whereas browsers ignore
//! what they cannot read.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::str::FromStr;

use resvg::usvg::roxmltree::{Document, Node};
use svgtypes::{Color, Paint};

/// How many variables may be used through each other.
const MAX_DEPTH: u32 = 32;
/// How much text all variables together may put into a document.
const MAX_TEXT: usize = 1 << 24;

/// The document with other colors, or `None` if all of them can stay.
///
/// Variables have one value in the whole document, the first one, and selectors do not count.
pub fn rewrite(document: &Document) -> Option<String> {
    let nodes = || document.descendants().filter(Node::is_element);
    let mut variables = Variables {
        values: HashMap::new(),
        text_left: Cell::new(MAX_TEXT),
    };
    for node in nodes().filter(|node| node.tag_name().name() == "style") {
        variables.collect(&text(node));
    }
    for node in nodes() {
        variables.collect(node.attribute("style").unwrap_or_default());
    }
    let mut changes = Vec::new();
    for node in nodes() {
        for attribute in node.attributes() {
            if attribute.name() == "style" {
                if let Some(style) = variables.rewrite(attribute.value()) {
                    changes.push((attribute.range_value(), escape(&style)));
                }
                continue;
            }
            // They are no properties, and links can contain whole documents.
            if matches!(attribute.name(), "id" | "class" | "href") {
                continue;
            }
            match variables.read(attribute.name(), attribute.value()) {
                Value::Same => {}
                Value::Other(value) => changes.push((attribute.range_value(), escape(&value))),
                Value::Ignored => changes.push((attribute.range(), String::new())),
            }
        }
        if node.tag_name().name() == "style"
            && let Some(sheet) = variables.rewrite(&text(node))
            && let Some(range) = content(node)
        {
            changes.push((range, escape(&sheet)));
        }
    }
    (!changes.is_empty()).then(|| replace(document.input_text(), changes))
}

/// All text in an element, as resvg reads style sheets.
pub fn text(node: Node) -> String {
    let parts = node.children().filter(Node::is_text);
    parts.filter_map(|part| part.text()).collect()
}

/// Where the content of an element is. The ranges of its text can lack some.
fn content(node: Node) -> Option<Range<usize>> {
    let source = node.document().input_text();
    let Range { start, end } = node.range();
    let attributes = node.attributes().map(|attribute| attribute.range().end);
    let start = attributes.max().unwrap_or(start);
    let start = start + source.get(start..end)?.find('>')? + 1;
    let end = start + source.get(start..end)?.rfind("</")?;
    Some(start..end)
}

fn replace(source: &str, mut changes: Vec<(Range<usize>, String)>) -> String {
    changes.sort_by_key(|(range, _)| range.start);
    let mut result = String::with_capacity(source.len());
    let mut end = 0;
    for (range, value) in changes {
        // What comes from an entity can be there several times.
        if range.start >= end {
            result += &source[end..range.start];
            result += &value;
            end = range.end;
        }
    }
    result + &source[end..]
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[derive(Debug, PartialEq)]
enum Value {
    Same,
    Other(String),
    /// As if it was not there.
    Ignored,
}

struct Variables {
    values: HashMap<String, String>,
    text_left: Cell<usize>,
}

impl Variables {
    fn collect(&mut self, css: &str) {
        for declaration in declarations(css) {
            let name = &css[declaration.name];
            if name.starts_with("--") {
                let value = css[declaration.value].to_owned();
                self.values.entry(name.to_owned()).or_insert(value);
            }
        }
    }

    /// Changes a style sheet or attribute.
    fn rewrite(&self, css: &str) -> Option<String> {
        // resvg ignores everything after an empty declaration.
        const NOTHING: &str = "x:0";
        let mut changes = Vec::new();
        for declaration in declarations(css) {
            let name = &css[declaration.name.clone()];
            let value = without_comments(&css[declaration.value.clone()]);
            let whole = declaration.name.start..declaration.end;
            match self.read(name, &value) {
                // resvg ignores everything after a variable, too.
                _ if name.starts_with("--") => changes.push((whole, NOTHING.to_owned())),
                Value::Same => {}
                Value::Other(value) => changes.push((declaration.value, value)),
                Value::Ignored => changes.push((whole, NOTHING.to_owned())),
            }
        }
        (!changes.is_empty()).then(|| replace(css, changes))
    }

    /// What resvg has to see as the value of a property.
    fn read(&self, name: &str, value: &str) -> Value {
        let initial = match name {
            "fill" | "color" | "stop-color" | "flood-color" => "black",
            "stroke" => "none",
            "lighting-color" => "white",
            _ if !value.contains("var(") => return Value::Same,
            _ => return self.insert(value, 0).map_or(Value::Ignored, Value::Other),
        };
        let is_inherited = matches!(name, "fill" | "color" | "stroke");
        let unset = if is_inherited { "inherit" } else { initial };
        let is_paint = matches!(name, "fill" | "stroke");
        let mut result = Cow::Borrowed(value);
        if value.contains("var(") {
            // Without a value of its own, a variable takes the place of what else applies.
            result = Cow::Owned(self.insert(value, 0).unwrap_or_else(|| unset.to_owned()));
        }
        // After a link comes what applies if there is nothing with that name.
        let (link, text) = match result.split_once(')') {
            Some((link, text)) if is_paint && link.trim_start().starts_with("url(") => (link, text),
            _ => ("", &*result),
        };
        let text = text.trim();
        // resvg reads percentages only if all parts are some.
        let is_mixed = text.contains("rgb") && text.contains('%');
        let is_known = match text {
            "" => !link.is_empty(),
            "inherit" | "currentColor" => true,
            _ if is_paint => !is_mixed && Paint::from_str(&result).is_ok(),
            _ => !is_mixed && Color::from_str(text).is_ok(),
        };
        if !is_known {
            let color = match text.to_ascii_lowercase().as_str() {
                "initial" => initial.to_owned(),
                "unset" | "revert" | "revert-layer" => unset.to_owned(),
                "currentcolor" => "currentColor".to_owned(),
                "inherit" => "inherit".to_owned(),
                other
                    if is_paint && matches!(other, "none" | "context-fill" | "context-stroke") =>
                {
                    other.to_owned()
                }
                other => match color(other) {
                    Some(color) => color,
                    None if value.contains("var(") => unset.to_owned(),
                    None => return Value::Ignored,
                },
            };
            result = Cow::Owned(match link {
                "" => color,
                link => format!("{link}) {color}"),
            });
        }
        match result {
            Cow::Borrowed(_) => Value::Same,
            Cow::Owned(value) => Value::Other(value),
        }
    }

    /// Puts in the values of variables. `None` if there is one without a value.
    fn insert(&self, text: &str, depth: u32) -> Option<String> {
        if depth > MAX_DEPTH {
            return None;
        }
        let text_left = self.text_left.get().checked_sub(text.len())?;
        self.text_left.set(text_left);
        let mut result = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once("var(") {
            let mut open = 1;
            let end = after.find(|c| {
                open += i32::from(c == '(') - i32::from(c == ')');
                open == 0
            })?;
            let (name, fallback) = match after[..end].split_once(',') {
                Some((name, fallback)) => (name, Some(fallback)),
                None => (&after[..end], None),
            };
            let value = self.values.get(name.trim());
            let value = value.and_then(|value| self.insert(value, depth + 1));
            let value = value.or_else(|| self.insert(fallback?, depth + 1))?;
            result += before;
            result += value.trim();
            rest = &after[end + 1..];
        }
        Some(result + rest)
    }
}

/// Where the parts of a declaration are in the text.
struct Declaration {
    name: Range<usize>,
    value: Range<usize>,
    /// After `!important`
    end: usize,
}

/// The declarations in a style sheet or attribute, without those in rules such as `@media`, which resvg
/// ignores.
fn declarations(css: &str) -> impl Iterator<Item = Declaration> {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < css.len() {
            let start = skip_spaces(css, at);
            let end = part_end(css, start);
            at = end + 1;
            let part = &css[start..end];
            if css[end..].starts_with('{') {
                if part.starts_with('@') {
                    at = block_end(css, at);
                }
                continue;
            }
            let is_after_name = |c: char| c.is_whitespace() || matches!(c, ':' | '/');
            let name_end = start + part.find(is_after_name).unwrap_or(part.len());
            // What starts a comment there can be a part of a text here, so nothing after the end counts.
            let css = &css[..end];
            let colon = skip_spaces(css, name_end);
            let Some(value) = css[colon..].strip_prefix(':') else {
                continue;
            };
            let value = match value.rsplit_once('!') {
                Some((value, word))
                    if without_comments(word)
                        .trim()
                        .eq_ignore_ascii_case("important") =>
                {
                    value
                }
                _ => value,
            };
            let value_start = skip_spaces(css, colon + 1);
            let value_end = colon + 1 + value.trim_end().len();
            return Some(Declaration {
                name: start..name_end,
                value: value_start..value_end.max(value_start),
                end: start + part.trim_end().len(),
            });
        }
        None
    })
}

/// Skips comments as well.
fn skip_spaces(css: &str, mut at: usize) -> usize {
    loop {
        at = css.len() - css[at..].trim_start().len();
        if !css[at..].starts_with("/*") {
            return at;
        }
        at = comment_end(css, at);
    }
}

fn comment_end(css: &str, at: usize) -> usize {
    css[at + 2..]
        .find("*/")
        .map_or(css.len(), |end| at + end + 4)
}

/// The next `;`, `{` or `}` that is in no comment, text or parentheses.
fn part_end(css: &str, mut at: usize) -> usize {
    let mut depth = 0;
    let mut quote = None;
    while let Some(byte) = css.as_bytes().get(at) {
        match (byte, quote) {
            (b'\\', Some(_)) => at += 1,
            (_, Some(end)) if *byte == end => quote = None,
            (_, Some(_)) => {}
            (b'"' | b'\'', None) => quote = Some(*byte),
            (b'/', None) if css.as_bytes().get(at + 1) == Some(&b'*') => {
                at = comment_end(css, at);
                continue;
            }
            (b'(', None) => depth += 1,
            (b')', None) => depth -= 1,
            (b';' | b'{' | b'}', None) if depth <= 0 => return at,
            _ => {}
        }
        at += 1;
    }
    css.len()
}

/// After the `}` that belongs to the `{` before.
fn block_end(css: &str, mut at: usize) -> usize {
    let mut depth = 1;
    while depth > 0 && at < css.len() {
        let end = part_end(css, at);
        match css.as_bytes().get(end) {
            Some(b'{') => depth += 1,
            Some(b'}') => depth -= 1,
            _ => {}
        }
        at = end + 1;
    }
    at.min(css.len())
}

fn without_comments(value: &str) -> Cow<'_, str> {
    if !value.contains("/*") {
        return Cow::Borrowed(value);
    }
    let mut result = String::new();
    let mut at = 0;
    while let Some(start) = value[at..].find("/*") {
        result += &value[at..at + start];
        at = comment_end(value, at + start);
    }
    Cow::Owned(result + &value[at..])
}

/// Colors in notations that resvg cannot read, as `#rrggbbaa`. Browsers cut off what sRGB does not have.
fn color(text: &str) -> Option<String> {
    if text == "rebeccapurple" {
        return Some("#663399".to_owned());
    }
    let (function, rest) = text.split_once('(')?;
    let rest = rest.strip_suffix(')')?;
    let (values, alpha) = match rest.split_once('/') {
        Some((values, alpha)) => (values, Some(alpha.trim())),
        None => (rest, None),
    };
    let is_rgb = matches!(function, "rgb" | "rgba");
    let is_separator = |c: char| c.is_whitespace() || (is_rgb && c == ',');
    let mut values = values.split(is_separator).filter(|value| !value.is_empty());
    let space = if function == "color" {
        values.next()?
    } else {
        ""
    };
    let values: Vec<&str> = values.collect();
    let (a, b, c, alpha) = match (values.as_slice(), alpha) {
        ([a, b, c], _) => (*a, *b, *c, alpha),
        ([a, b, c, alpha], None) if is_rgb => (*a, *b, *c, Some(*alpha)),
        _ => return None,
    };
    let [red, green, blue] = match (function, space) {
        ("rgb" | "rgba", _) => {
            let part = |text| Some(number(text, 255.0)? / 255.0);
            [part(a)?, part(b)?, part(c)?]
        }
        ("oklab", _) => oklab(number(a, 1.0)?, number(b, 0.4)?, number(c, 0.4)?),
        ("oklch", _) => {
            let (chroma, hue) = (number(b, 0.4)?.max(0.0), angle(c)?);
            oklab(number(a, 1.0)?, chroma * hue.cos(), chroma * hue.sin())
        }
        ("color", "srgb") => [number(a, 1.0)?, number(b, 1.0)?, number(c, 1.0)?],
        ("color", "srgb-linear") => {
            [number(a, 1.0)?, number(b, 1.0)?, number(c, 1.0)?].map(from_linear)
        }
        ("color", "display-p3") => {
            let values = [number(a, 1.0)?, number(b, 1.0)?, number(c, 1.0)?];
            let [r, g, b] = values.map(to_linear);
            [
                1.224_940_176 * r - 0.224_940_176 * g,
                -0.042_056_955 * r + 1.042_056_955 * g,
                -0.019_637_555 * r - 0.078_636_046 * g + 1.098_273_600 * b,
            ]
            .map(from_linear)
        }
        _ => return None,
    };
    let alpha = alpha.map_or(Some(1.0), |alpha| number(alpha, 1.0))?;
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(red),
        byte(green),
        byte(blue),
        byte(alpha)
    ))
}

/// `whole` is what 100% stands for.
fn number(text: &str, whole: f64) -> Option<f64> {
    if text == "none" {
        return Some(0.0);
    }
    let value: f64 = match text.strip_suffix('%') {
        Some(part) => part.parse::<f64>().ok()? / 100.0 * whole,
        None => text.parse().ok()?,
    };
    value.is_finite().then_some(value)
}

/// In radians
fn angle(text: &str) -> Option<f64> {
    use std::f64::consts::TAU;
    // `grad` ends with `rad`.
    let units = [("deg", 360.0), ("grad", 400.0), ("rad", TAU), ("turn", 1.0)];
    let mut units = units.into_iter();
    let (value, whole) = units
        .find_map(|(unit, whole)| Some((text.strip_suffix(unit)?, whole)))
        .unwrap_or((text, 360.0));
    Some(number(value, f64::NAN)? / whole * TAU)
}

/// The matrices are those of CSS Color 4.
fn oklab(lightness: f64, a: f64, b: f64) -> [f64; 3] {
    let lightness = lightness.clamp(0.0, 1.0);
    let l = (lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b).powi(3);
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
    .map(from_linear)
}

fn to_linear(value: f64) -> f64 {
    let size = value.abs();
    let linear = if size <= 0.040_45 {
        size / 12.92
    } else {
        ((size + 0.055) / 1.055).powf(2.4)
    };
    linear.copysign(value)
}

fn from_linear(value: f64) -> f64 {
    let size = value.abs();
    let encoded = if size <= 0.003_130_8 {
        size * 12.92
    } else {
        1.055 * size.powf(1.0 / 2.4) - 0.055
    };
    encoded.copysign(value)
}

#[cfg(test)]
mod tests {
    use resvg::usvg::roxmltree::ParsingOptions;

    use super::*;

    fn rewritten(source: &str) -> Option<String> {
        let options = ParsingOptions {
            allow_dtd: true,
            ..ParsingOptions::default()
        };
        rewrite(&Document::parse_with_options(source, options).unwrap())
    }

    #[test]
    fn what_can_be_read_stays() {
        for source in [
            "<svg fill='red' stroke='none' color='#123'/>",
            "<svg fill='url(#a)' stroke='url(#a) red'/>",
            "<svg fill='inherit' stroke='currentColor' stop-color='currentColor'/>",
            "<svg fill='hsl(120, 50%, 50%)' flood-color='rgb(1, 2, 3)' id='nothing'/>",
            "<svg style='fill:red;/* a */ stroke : none !important'/>",
            "<svg><style>@font-face { color: nothing } a, b { fill: red }</style></svg>",
            "<svg id='var(--a)' class='var(' href='data:,var(--a)'/>",
            "<svg><style/><style>}}{;:</style><g style=':;}(\"'/></svg>",
            "<svg style='\"/*\";*/:nothing'/>",
        ] {
            assert_eq!(rewritten(source), None, "{source}");
        }
    }

    #[test]
    fn only_colors_change() {
        for (source, expected) in [
            ("<svg fill='a'  width='1'/>", "<svg   width='1'/>"),
            (
                "<svg style='fill:a;stroke:rgb(1 2 3 / 50%)!important; x: y'/>",
                "<svg style='x:0;stroke:#01020380!important; x: y'/>",
            ),
            (
                "<svg style='--a:red;fill:var(--a)'><g style='--a:blue'/></svg>",
                "<svg style='x:0;fill:red'><g style='x:0'/></svg>",
            ),
            (
                "<svg style='--a: &quot;;&quot;; b: var(--a) var( --c , &lt;)'/>",
                "<svg style='x:0; b: &quot;;&quot; &lt;'/>",
            ),
            (
                "<svg style='--a: &quot;&amp;lt;&quot;; b: var(--a)'/>",
                "<svg style='x:0; b: &quot;&amp;lt;&quot;'/>",
            ),
            (
                "<svg stroke='initial'  fill='unset'  lighting-color='unset'/>",
                "<svg stroke='none'  fill='inherit'  lighting-color='white'/>",
            ),
            (
                "<svg fill='url(#a) color(srgb 1 0 0)'  stroke='url(#a) initial'/>",
                "<svg fill='url(#a) #ff0000ff'  stroke='url(#a) none'/>",
            ),
            (
                "<svg style='/*;*/fill/*:*/:/*;*/INITIAL/*;*/;/*fill:a*/x:y'/>",
                "<svg style='/*;*/fill/*:*/:/*;*/black;/*fill:a*/x:y'/>",
            ),
            (
                "<svg style='fill:INITIAL !Important/*a*/;stroke:INITIAL!important /*b*/'/>",
                "<svg style='fill:black !Important/*a*/;stroke:none!important /*b*/'/>",
            ),
            (
                "<svg><style>a{fill:a}<!-- --><![CDATA[b>c{fill:INITIAL}]]></style></svg>",
                "<svg><style>a{x:0}b&gt;c{fill:black}</style></svg>",
            ),
            (
                "<svg><style id='>'>a{<![CDATA[fill:]]>a}</style ></svg>",
                "<svg><style id='>'>a{x:0}</style ></svg>",
            ),
            (
                "<!DOCTYPE svg [<!ENTITY e 'fill:a;'><!ENTITY f \"<g fill='a'/>\">]>
                    <svg><style>a{&e;b:c}</style>&f;&f;<g style='&e;'/></svg>",
                "<!DOCTYPE svg [<!ENTITY e 'fill:a;'><!ENTITY f \"<g />\">]>
                    <svg><style>a{x:0;b:c}</style>&f;&f;<g style='x:0;'/></svg>",
            ),
            (
                "<svg><style>@media x { a { fill: a } } a { fill: a; }</style></svg>",
                "<svg><style>@media x { a { fill: a } } a { x:0; }</style></svg>",
            ),
        ] {
            assert_eq!(rewritten(source).as_deref(), Some(expected), "{source}");
        }
    }

    #[test]
    fn variables_have_limits() {
        let sheet = |variables: String| {
            let source = format!("<svg><style>a{{{variables}}}</style><g fill='var(--a0)'/></svg>");
            rewritten(&source).unwrap()
        };
        // They would become 2^60 values, or never end.
        let twice = |at| format!("--a{at}:var(--a{}) var(--a{});", at + 1, at + 1);
        assert!(sheet((0..60).map(twice).collect()).contains("fill='inherit'"));
        assert!(sheet((0..30).map(twice).collect::<String>() + "--a30:red").len() < 2000);
        assert!(sheet("--a0:var(--a0)".to_owned()).contains("fill='inherit'"));
        let once = |at| format!("--a{at}:var(--a{});", at + 1);
        let chain = (0..30).map(once).collect::<String>() + "--a30:red";
        assert!(sheet(chain).contains("fill='red'"));
    }

    #[test]
    fn angles_have_units() {
        let expected = color("oklch(0.6 0.2 90)");
        assert!(expected.is_some());
        for angle in ["90deg", "100grad", "0.25turn", "1.5707963rad"] {
            assert_eq!(
                color(&format!("oklch(0.6 0.2 {angle})")),
                expected,
                "{angle}"
            );
        }
        for text in [
            "oklch(0.6 0.2 90%)",
            "oklch(0.6 0.2)",
            "oklch(1, 2, 3)",
            "rgb(1 2 3 4 5)",
            "rgb(a b c)",
            "rgb(1 2 inf)",
            "color(srgb)",
            "color()",
            "oklab(",
            "",
        ] {
            assert_eq!(color(text), None, "{text}");
        }
    }
}
