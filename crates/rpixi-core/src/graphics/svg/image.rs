//! SVG as a browser shows it in an image.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::SQRT_2;
use std::rc::Rc;

use super::draw::url_id;
use super::outline::{Contour, Outline};
use super::reader::{Reader, length};
use super::xml::Element;
use super::{SvgDocument, sweep};
use crate::color::Color;
use crate::graphics::affine::{Affine, Vertex};
use crate::graphics::build::line_triangles;
use crate::graphics::gradient::Circles;
use crate::graphics::{GraphicsContext, GraphicsPath, PathInstruction};
use crate::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, LineCap, LineJoin, Paint,
    StrokeStyle, TextureSpace, WrapMode,
};
use crate::math::Point;
use crate::shapes::Polygon;

/// Size of images that do not say how large they are.
const DEFAULT_SIZE: Vertex = [300.0, 150.0];
/// Elements that are drawn, including copies by `<use>`.
const MOST_ELEMENTS: usize = 100_000;
/// Copies inside of copies.
const DEEPEST_USE: usize = 16;
/// Gradients that take over attributes from others.
const LONGEST_CHAIN: usize = 16;
/// Points of all outlines together.
const MOST_POINTS: usize = 5_000_000;
/// Pixels of all textures of gradients. After that they are small.
const MOST_PIXELS: usize = 1 << 26;
/// Unsupported elements that a warning names.
const MOST_NAMES: usize = 20;
/// Lines with more dashes are drawn without them.
const MOST_DASHES: f64 = 100_000.0;

/// Width and height in pixels.
pub(super) fn size(document: &SvgDocument) -> Vertex {
    let root = document.root();
    let given = |name| {
        let text = root.attribute(name)?;
        let is_absolute = !text.trim_end().ends_with('%');
        length(text, 0.0).filter(|length| is_absolute && *length >= 0.0)
    };
    let ratio = view_box(root).map(|[_, _, width, height]| width / height);
    match (given("width"), given("height"), ratio) {
        (Some(width), Some(height), _) => [width, height],
        (Some(width), None, Some(ratio)) => [width, width / ratio],
        (None, Some(height), Some(ratio)) => [height * ratio, height],
        (None, None, Some(ratio)) => {
            let [width, height] = DEFAULT_SIZE;
            [width.min(height * ratio), height.min(width / ratio)]
        }
        (width, height, None) => [
            width.unwrap_or(DEFAULT_SIZE[0]),
            height.unwrap_or(DEFAULT_SIZE[1]),
        ],
    }
}

/// The kinds of elements that a browser would show, but not this.
pub(super) fn unsupported(document: &SvgDocument) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    let mut open = vec![document.root()];
    while let Some(element) = open.pop() {
        for child in document.children(element) {
            match child.name.as_str() {
                "a" | "circle" | "defs" | "ellipse" | "g" | "line" | "linearGradient" | "path"
                | "polygon" | "polyline" | "radialGradient" | "rect" | "stop" | "svg"
                | "switch" | "symbol" | "use" => open.push(child),
                // Not visible in a browser either, like those of other namespaces
                "desc" | "metadata" | "script" | "title" => {}
                name if name.contains(':') => {}
                name => _ = names.insert(name),
            }
        }
    }
    names
}

/// Draws a document that is stretched to `size`.
pub(super) fn draw(document: &SvgDocument, size: Vertex) -> GraphicsContext {
    let unsupported = unsupported(document);
    if !unsupported.is_empty() {
        let names: Vec<_> = unsupported.into_iter().take(MOST_NAMES).collect();
        let names = names.join(">, <");
        log::warn!("an image is drawn without the SVG elements that are not supported: <{names}>");
    }
    let mut ids = HashMap::new();
    let mut parents = vec![0; document.elements.len()];
    for (index, element) in document.elements.iter().enumerate() {
        for child in &element.children {
            parents[*child] = index;
        }
        if let Some(id) = element.attribute("id") {
            ids.entry(id).or_insert(index);
        }
    }
    let mut image = Image {
        document,
        context: GraphicsContext::new(),
        ids,
        parents,
        ramps: HashMap::new(),
        points: 0,
        pixels: 0,
    };
    let own_size = self::size(document);
    let scale = [size[0] / own_size[0], size[1] / own_size[1]];
    let root = document.root();
    let (view, viewport) = viewport(root, own_size);
    let style = Style {
        transform: view.then(&Affine::scaling(scale[0], scale[1])),
        viewport,
        ..Style::default()
    };
    let style = style.inherit(root);
    image.draw_all(root, &Rc::new(style));
    image.context
}

/// The attribute `viewBox` if it has an area.
fn view_box(element: &Element) -> Option<[f64; 4]> {
    let mut numbers = Reader::new(element.attribute("viewBox")?);
    let mut next = || numbers.next();
    let numbers = [next()?, next()?, next()?, next()?];
    (numbers[2] > 0.0 && numbers[3] > 0.0).then_some(numbers)
}

/// How the content of an element with a view box is laid out, and the size that percentages refer to inside.
fn viewport(element: &Element, size: Vertex) -> (Affine, Vertex) {
    let Some([x, y, width, height]) = view_box(element) else {
        return (Affine::IDENTITY, size);
    };
    let ratio = element.attribute("preserveAspectRatio").unwrap_or("");
    let mut ratio = ratio
        .split_ascii_whitespace()
        .skip_while(|word| *word == "defer");
    let align = ratio.next().unwrap_or("xMidYMid");
    let mut scale = [size[0] / width, size[1] / height];
    if align != "none" {
        let is_slice = ratio.next() == Some("slice");
        let [a, b] = scale;
        scale = [if is_slice { a.max(b) } else { a.min(b) }; 2];
    }
    let place = |min: &str, max: &str| match () {
        () if align.contains(min) => 0.0,
        () if align.contains(max) => 1.0,
        () => 0.5,
    };
    let rest = [size[0] - (width * scale[0]), size[1] - (height * scale[1])];
    let transform = Affine::translation(-x, -y)
        .then(&Affine::scaling(scale[0], scale[1]))
        .then(&Affine::translation(
            rest[0] * place("xMin", "xMax"),
            rest[1] * place("YMin", "YMax"),
        ));
    (transform, [width, height])
}

/// The attribute `transform`. A mistake anywhere makes it invalid.
fn transform(text: &str) -> Option<Affine> {
    let mut reader = Reader::new(text);
    let mut all = Affine::IDENTITY;
    loop {
        reader.skip_separator();
        if reader.rest().is_empty() {
            return Some(all);
        }
        let (name, numbers) = reader.function()?;
        let numbers: Vec<f64> = numbers.collect();
        let next = match (name, &numbers[..]) {
            ("matrix", &[a, b, c, d, x, y]) => Affine::new(a, b, c, d, x, y),
            ("translate", &[x]) => Affine::translation(x, 0.0),
            ("translate", &[x, y]) => Affine::translation(x, y),
            ("scale", &[scale]) => Affine::scaling(scale, scale),
            ("scale", &[x, y]) => Affine::scaling(x, y),
            ("rotate", &[angle]) => Affine::rotation(angle.to_radians()),
            ("rotate", &[angle, x, y]) => Affine::translation(-x, -y)
                .then(&Affine::rotation(angle.to_radians()))
                .then(&Affine::translation(x, y)),
            ("skewX", &[angle]) => Affine::new(1.0, 0.0, angle.to_radians().tan(), 1.0, 0.0, 0.0),
            ("skewY", &[angle]) => Affine::new(1.0, angle.to_radians().tan(), 0.0, 1.0, 0.0, 0.0),
            _ => return None,
        };
        all = next.then(&all);
    }
}

/// What the attribute `style` says, or an attribute with this name.
fn property<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    let declarations = element.attribute("style").unwrap_or("").rsplit(';');
    let mut declarations = declarations.filter_map(|declaration| declaration.split_once(':'));
    let declared = declarations.find(|(other, _)| other.trim().eq_ignore_ascii_case(name));
    let value = declared.map(|(_, value)| value.split('!').next().unwrap_or(""));
    let value = value.or_else(|| element.attribute(name))?.trim();
    (!value.is_empty() && value != "inherit").then_some(value)
}

fn opacity(text: &str) -> Option<f32> {
    length(text, 1.0).map(|value| value.clamp(0.0, 1.0) as f32)
}

fn color(text: &str) -> Option<[f32; 4]> {
    Color::new(text).ok().map(|color| color.to_array())
}

/// What shapes and lines are painted with.
#[derive(Clone, Copy, Debug)]
enum Ink<'a> {
    None,
    /// The property `color`
    Current,
    Color([f32; 4]),
    Reference {
        id: &'a str,
        fallback: Option<[f32; 4]>,
    },
}

impl<'a> Ink<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        if text == "none" {
            Some(Self::None)
        } else if text.eq_ignore_ascii_case("currentColor") {
            Some(Self::Current)
        } else if text.starts_with("url(") {
            let fallback = text.split_once(')').map_or("", |(_, rest)| rest);
            Some(Self::Reference {
                id: url_id(text),
                fallback: color(fallback.trim()),
            })
        } else {
            color(text).map(Self::Color)
        }
    }
}

/// What elements take over from those around them.
#[derive(Clone)]
struct Style<'a> {
    /// From the coordinates of the element to pixels
    transform: Affine,
    /// The size that percentages refer to
    viewport: Vertex,
    color: [f32; 4],
    fill: Ink<'a>,
    fill_opacity: f32,
    is_evenodd: bool,
    stroke: Ink<'a>,
    stroke_opacity: f32,
    width: f64,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f64,
    dashes: Rc<[f64]>,
    dash_offset: f64,
    /// That of the elements around is included.
    opacity: f32,
    is_visible: bool,
    /// The elements `<use>` that the element is a copy by, from the outside to the inside
    uses: Rc<[usize]>,
}

impl Default for Style<'_> {
    fn default() -> Self {
        Self {
            transform: Affine::IDENTITY,
            viewport: DEFAULT_SIZE,
            color: [0.0, 0.0, 0.0, 1.0],
            fill: Ink::Color([0.0, 0.0, 0.0, 1.0]),
            fill_opacity: 1.0,
            is_evenodd: false,
            stroke: Ink::None,
            stroke_opacity: 1.0,
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dashes: Rc::new([]),
            dash_offset: 0.0,
            opacity: 1.0,
            is_visible: true,
            uses: Rc::new([]),
        }
    }
}

impl<'a> Style<'a> {
    /// The style of an element inside.
    fn inherit(&self, element: &'a Element) -> Self {
        let mut style = self.clone();
        let whole = style.diagonal();
        let property = |name| property(element, name);
        if let Some(color) = property("color").and_then(color) {
            style.color = color;
        }
        style.fill = property("fill").and_then(Ink::parse).unwrap_or(style.fill);
        style.stroke = property("stroke")
            .and_then(Ink::parse)
            .unwrap_or(style.stroke);
        let alpha = |name| property(name).and_then(opacity);
        style.fill_opacity = alpha("fill-opacity").unwrap_or(style.fill_opacity);
        style.stroke_opacity = alpha("stroke-opacity").unwrap_or(style.stroke_opacity);
        style.opacity *= alpha("opacity").unwrap_or(1.0);
        match property("fill-rule") {
            Some("evenodd") => style.is_evenodd = true,
            Some("nonzero") => style.is_evenodd = false,
            _ => {}
        }
        let size = |name| property(name).and_then(|text| length(text, whole));
        style.width = size("stroke-width")
            .filter(|width| *width >= 0.0)
            .unwrap_or(style.width);
        style.dash_offset = size("stroke-dashoffset").unwrap_or(style.dash_offset);
        style.miter_limit = size("stroke-miterlimit")
            .filter(|limit| *limit >= 1.0)
            .unwrap_or(style.miter_limit);
        style.cap = match property("stroke-linecap") {
            Some("butt") => LineCap::Butt,
            Some("round") => LineCap::Round,
            Some("square") => LineCap::Square,
            _ => style.cap,
        };
        style.join = match property("stroke-linejoin") {
            Some("miter") => LineJoin::Miter,
            Some("round") => LineJoin::Round,
            Some("bevel") => LineJoin::Bevel,
            _ => style.join,
        };
        if let Some(dashes) = property("stroke-dasharray") {
            style.dashes = parse_dashes(dashes, whole);
        }
        match property("visibility") {
            Some("visible") => style.is_visible = true,
            Some("hidden" | "collapse") => style.is_visible = false,
            _ => {}
        }
        if let Some(own) = element.attribute("transform").and_then(transform) {
            style.transform = own.then(&style.transform);
        }
        style
    }

    /// What percentages of lengths that are neither horizontal nor vertical refer to.
    fn diagonal(&self) -> f64 {
        let [width, height] = self.viewport;
        (((width * width) + (height * height)) / 2.0).sqrt()
    }

    fn translate(&mut self, x: f64, y: f64) {
        self.transform = Affine::translation(x, y).then(&self.transform);
    }
}

/// Dashes and gaps in turn. Nothing if the list is `none` or invalid.
fn parse_dashes(text: &str, whole: f64) -> Rc<[f64]> {
    let items = text.split(|c: char| c == ',' || c.is_ascii_whitespace());
    let items = items.filter(|item| !item.is_empty());
    let lengths = items.map(|item| length(item, whole).filter(|length| *length >= 0.0));
    let mut dashes: Vec<f64> = lengths.collect::<Option<_>>().unwrap_or_default();
    if dashes.len() % 2 == 1 {
        dashes.extend_from_within(..);
    }
    dashes.into()
}

/// A style whose gradient is laid out in a space of its own.
struct Painted {
    style: FillStyle,
    /// From the space of the gradient to pixels
    frame: Option<Affine>,
    is_opaque: bool,
}

impl Painted {
    fn solid([red, green, blue, alpha]: [f32; 4], opacity: f32) -> Self {
        Self {
            style: FillStyle {
                color: [red, green, blue],
                alpha: alpha * opacity,
                paint: Paint::Solid,
            },
            frame: None,
            is_opaque: alpha * opacity >= 1.0,
        }
    }

    /// Adds points to a path so that the gradient ends up where it belongs.
    fn add_polygon(
        &self,
        path: &mut GraphicsPath,
        points: impl IntoIterator<Item = Vertex>,
        closed: bool,
    ) {
        let to_frame = self.frame.map(|frame| frame.inverse());
        let points = points.into_iter().flat_map(|point| {
            let point = to_frame.map_or(point, |matrix| matrix.apply(point));
            point.map(|value| value as f32)
        });
        let mut polygon = Polygon::new(points.collect::<Vec<_>>());
        polygon.close_path = closed;
        path.push(PathInstruction::Poly {
            polygon,
            transform: self.frame.as_ref().map(Into::into),
        });
    }
}

/// A gradient of size 1 at the origin.
struct Ramp {
    stops: Vec<ColorStop>,
    wrap: WrapMode,
    /// The circle where a radial gradient starts. It ends in one with a radius of 1.
    circle: Option<(Vertex, f64)>,
    /// To the coordinates of the document, or to the bounds of an element
    frame: Affine,
    is_local: bool,
    /// By the size of the texture and how far it reaches
    gradients: RefCell<Vec<(u32, u32, Rc<Gradient>)>>,
}

impl Ramp {
    fn is_opaque(&self) -> bool {
        self.stops.iter().all(|stop| stop.color[3] >= 1.0)
    }

    /// The gradient for something with these corners. `frame` leads to pixels.
    fn gradient(&self, frame: &Affine, corners: [Vertex; 4], pixels: &mut usize) -> Rc<Gradient> {
        let mut length = frame.a.hypot(frame.b);
        if self.circle.is_some() {
            length = length.max(frame.c.hypot(frame.d)) * 2.0;
        }
        let mut reach = 1;
        if let Some((focus, radius)) = self.circle
            && !(self.wrap == WrapMode::ClampToEdge && self.is_opaque())
        {
            // Outside of the texture there is only the last color, on top of itself. So it has to cover everything.
            let to_frame = frame.inverse();
            let circles = Circles {
                start: focus,
                offset: focus.map(|value| -value),
                radius,
                growth: 1.0 - radius,
            };
            let positions = corners.map(|corner| circles.position(to_frame.apply(corner)));
            let last = positions.into_iter().flatten().fold(1.0, f64::max);
            reach = ((last * 1.05).ceil().min(64.0) as u32).next_power_of_two();
        }
        let largest = if *pixels > MOST_PIXELS { 64.0 } else { 1024.0 };
        let size = (length * f64::from(reach)).clamp(64.0, largest) as u32;
        let size = size.next_power_of_two();
        let gradients = &mut *self.gradients.borrow_mut();
        let known = gradients
            .iter()
            .find(|(own_size, own_reach, _)| (*own_size, *own_reach) == (size, reach));
        if let Some((_, _, gradient)) = known {
            return Rc::clone(gradient);
        }
        let gradient = Rc::new(self.build(size, reach));
        let height = if self.circle.is_some() { size } else { 1 };
        *pixels += (size * height) as usize;
        gradients.push((size, reach, Rc::clone(&gradient)));
        gradient
    }

    fn build(&self, texture_size: u32, reach: u32) -> Gradient {
        let mut options = GradientOptions {
            space: TextureSpace::Global,
            wrap: self.wrap,
            texture_size,
        };
        let Some((focus, inner_radius)) = self.circle else {
            let kind = GradientKind::Linear {
                start: Point::ZERO,
                end: Point::new(1.0, 0.0),
            };
            return Gradient::new(kind, self.stops.clone(), options);
        };
        // Only linear gradients can repeat with the help of a sampler.
        options.wrap = WrapMode::ClampToEdge;
        let mut stops = self.stops.clone();
        let last = stops.last().map_or([0.0; 4], |stop| stop.color);
        if reach > 1 || last[3] < 1.0 {
            let period = std::mem::take(&mut stops);
            let is_clamped = self.wrap == WrapMode::ClampToEdge;
            for index in 0..if is_clamped { 1 } else { reach } {
                let is_mirrored = self.wrap == WrapMode::MirrorRepeat && index % 2 == 1;
                let mut add = |stop: &ColorStop| {
                    let offset = if is_mirrored {
                        1.0 - stop.offset
                    } else {
                        stop.offset
                    };
                    stops.push(ColorStop {
                        offset: (index as f32 + offset) / reach as f32,
                        color: stop.color,
                    });
                };
                if is_mirrored {
                    period.iter().rev().for_each(&mut add);
                } else {
                    period.iter().for_each(&mut add);
                }
            }
            let end = stops.last().map_or(last, |stop| stop.color);
            stops.extend([end, [0.0; 4]].map(|color| ColorStop { offset: 1.0, color }));
        }
        let reach = f64::from(reach);
        let center = focus.map(|value| (value * (1.0 - reach)) as f32);
        let kind = GradientKind::Radial {
            center: Point::new(focus[0] as f32, focus[1] as f32),
            inner_radius: inner_radius as f32,
            outer_center: Point::new(center[0], center[1]),
            outer_radius: (inner_radius + ((1.0 - inner_radius) * reach)) as f32,
            scale: 1.0,
            rotation: 0.0,
        };
        Gradient::new(kind, stops, options)
    }
}

struct Image<'a> {
    document: &'a SvgDocument,
    context: GraphicsContext,
    ids: HashMap<&'a str, usize>,
    parents: Vec<usize>,
    /// By element and the size that percentages refer to
    ramps: HashMap<(usize, [u64; 2]), Rc<Ramp>>,
    /// How many points were drawn
    points: usize,
    /// How many pixels the textures have
    pixels: usize,
}

impl<'a> Image<'a> {
    /// Draws everything inside of `root`. This does not call itself, because elements can be nested deeply.
    fn draw_all(&mut self, root: &'a Element, style: &Rc<Style<'a>>) {
        let mut open = Vec::new();
        self.open_children(&mut open, root, style);
        let mut remaining = MOST_ELEMENTS;
        while let Some((index, inherited, used_size)) = open.pop() {
            if remaining == 0 || self.points > MOST_POINTS {
                log::warn!("an SVG document is too large to draw all of it");
                return;
            }
            remaining -= 1;
            let element = &self.document.elements[index];
            if property(element, "display") == Some("none") {
                continue;
            }
            let mut style = inherited.inherit(element);
            let is_flat = style.transform.determinant() == 0.0;
            if is_flat || style.opacity == 0.0 {
                continue;
            }
            match element.name.as_str() {
                "g" | "a" | "switch" => self.open_children(&mut open, element, &Rc::new(style)),
                "svg" | "symbol" => {
                    let is_symbol = element.name == "symbol";
                    if is_symbol && used_size.is_none() {
                        continue;
                    }
                    let around = style.viewport;
                    let axis = |name, axis: usize| coordinate(element, name, around[axis]);
                    if !is_symbol {
                        let [x, y] = [axis("x", 0), axis("y", 1)].map(|value| value.unwrap_or(0.0));
                        style.translate(x, y);
                    }
                    let used = used_size.unwrap_or_default();
                    let size = [
                        used[0].or_else(|| axis("width", 0)),
                        used[1].or_else(|| axis("height", 1)),
                    ];
                    let size = [0, 1].map(|axis| size[axis].unwrap_or(around[axis]));
                    let (view, viewport) = viewport(element, size);
                    style.transform = view.then(&style.transform);
                    style.viewport = viewport;
                    self.open_children(&mut open, element, &Rc::new(style));
                }
                "use" => {
                    let axis = |name, axis: usize| coordinate(element, name, style.viewport[axis]);
                    let size = [axis("width", 0), axis("height", 1)];
                    let (x, y) = (axis("x", 0), axis("y", 1));
                    style.translate(x.unwrap_or(0.0), y.unwrap_or(0.0));
                    let uses = style.uses.iter().copied().chain([index]);
                    style.uses = uses.collect();
                    if let Some(target) = self.target(element)
                        && style.uses.len() <= DEEPEST_USE
                        && !style
                            .uses
                            .iter()
                            .any(|index| self.is_inside(*index, target))
                    {
                        open.push((target, Rc::new(style), Some(size)));
                    }
                }
                _ => self.draw_shape(element, &style),
            }
        }
    }

    fn open_children(&self, open: &mut Vec<Open<'a>>, element: &Element, style: &Rc<Style<'a>>) {
        let children = element.children.iter().rev();
        open.extend(children.map(|index| (*index, Rc::clone(style), None)));
    }

    /// Whether an element is `other` or somewhere inside of it.
    fn is_inside(&self, mut index: usize, other: usize) -> bool {
        // Elements come after those that they are inside of.
        while index > other {
            index = self.parents[index];
        }
        index == other
    }

    /// The element that `href` refers to.
    fn target(&self, element: &Element) -> Option<usize> {
        let link = element
            .attribute("href")
            .or_else(|| element.attribute("xlink:href"))?;
        self.ids.get(link.trim().strip_prefix('#')?).copied()
    }

    fn draw_shape(&mut self, element: &'a Element, style: &Style<'a>) {
        let mut outline = Outline::new(style.transform);
        let [width, height] = style.viewport;
        let whole = |name: &str| match name.as_bytes().last() {
            Some(b'x' | b'1' | b'2') if name.starts_with(['x', 'c']) => width,
            Some(b'y' | b'1' | b'2') if name.starts_with(['y', 'c']) => height,
            _ => style.diagonal(),
        };
        let value = |name| coordinate(element, name, whole(name)).unwrap_or(0.0);
        let mut has_fill = true;
        match element.name.as_str() {
            "path" => outline.path(element.attribute("d").unwrap_or("")),
            "rect" => {
                let size = [
                    coordinate(element, "width", width).unwrap_or(0.0),
                    coordinate(element, "height", height).unwrap_or(0.0),
                ];
                if size.iter().any(|size| *size <= 0.0) {
                    return;
                }
                let rx = coordinate(element, "rx", width).filter(|radius| *radius >= 0.0);
                let ry = coordinate(element, "ry", height).filter(|radius| *radius >= 0.0);
                let radii = [rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0)];
                let radii = [radii[0].min(size[0] / 2.0), radii[1].min(size[1] / 2.0)];
                outline.rect([value("x"), value("y")], size, radii);
            }
            "circle" | "ellipse" => {
                let radii = if element.name == "circle" {
                    [value("r"); 2]
                } else {
                    let rx = coordinate(element, "rx", width);
                    let ry = coordinate(element, "ry", height);
                    [rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0)]
                };
                if radii.iter().any(|radius| *radius <= 0.0) {
                    return;
                }
                outline.ellipse([value("cx"), value("cy")], radii);
            }
            "line" => {
                outline.move_to([value("x1"), value("y1")]);
                outline.line_to([value("x2"), value("y2")]);
                has_fill = false;
            }
            "polyline" | "polygon" => {
                let numbers = Reader::new(element.attribute("points").unwrap_or(""));
                let numbers: Vec<f64> = numbers.collect();
                let (points, _) = numbers.as_chunks::<2>();
                let Some((first, others)) = points.split_first() else {
                    return;
                };
                outline.move_to(*first);
                for point in others {
                    outline.line_to(*point);
                }
                if element.name == "polygon" {
                    outline.close();
                }
            }
            _ => return,
        }
        outline.finish(false);
        self.points += outline.points.len();
        if !style.is_visible || outline.contours.is_empty() {
            return;
        }
        if has_fill {
            let paint = self.paint(style.fill, style.fill_opacity, style, &outline, 0.0);
            if let Some(paint) = paint {
                self.fill(&outline, &paint, style.is_evenodd);
            }
        }
        if style.width > 0.0 {
            let margin = style.width * style.miter_limit.max(SQRT_2) / 2.0;
            let paint = self.paint(style.stroke, style.stroke_opacity, style, &outline, margin);
            if let Some(paint) = paint {
                self.stroke(&outline, &paint, style);
            }
        }
    }

    /// `None` if there is nothing to see. Lines go beyond the outline by `margin`.
    fn paint(
        &mut self,
        ink: Ink<'a>,
        opacity: f32,
        style: &Style<'a>,
        outline: &Outline,
        margin: f64,
    ) -> Option<Painted> {
        let opacity = opacity * style.opacity;
        let paint = match ink {
            Ink::None => return None,
            Ink::Current => Painted::solid(style.color, opacity),
            Ink::Color(color) => Painted::solid(color, opacity),
            Ink::Reference { id, fallback } => {
                let index = self.ids.get(id).copied();
                let Some(ramp) = index.and_then(|index| self.ramp(index, style)) else {
                    return (opacity > 0.0).then_some(Painted::solid(fallback?, opacity));
                };
                let last = ramp.stops.last()?.color;
                let mut frame = ramp.frame;
                let to_element = style.transform.inverse();
                let points = outline.points.iter();
                let [low, high] = bounds(points.map(|point| to_element.apply(*point)));
                let (width, height) = (high[0] - low[0], high[1] - low[1]);
                if ramp.is_local {
                    // Not exactly 0 after the way to pixels and back
                    if width < 1.0e-9 || height < 1.0e-9 {
                        return None;
                    }
                    frame = frame
                        .then(&Affine::scaling(width, height))
                        .then(&Affine::translation(low[0], low[1]));
                }
                let frame = frame.then(&style.transform);
                let [left, top] = low.map(|value| value - margin);
                let [right, bottom] = high.map(|value| value + margin);
                let corners = [[left, top], [right, top], [right, bottom], [left, bottom]]
                    .map(|corner| style.transform.apply(corner));
                let inverse = frame.inverse();
                if ramp.stops.len() == 1
                    || !(inverse.a + inverse.b + inverse.c + inverse.d).is_finite()
                {
                    Painted::solid(last, opacity)
                } else {
                    Painted {
                        style: FillStyle {
                            alpha: opacity,
                            paint: Paint::Gradient(ramp.gradient(
                                &frame,
                                corners,
                                &mut self.pixels,
                            )),
                            ..FillStyle::default()
                        },
                        frame: Some(frame),
                        is_opaque: opacity >= 1.0 && ramp.is_opaque(),
                    }
                }
            }
        };
        (paint.style.alpha > 0.0).then_some(paint)
    }

    /// `None` if the element is no gradient.
    fn ramp(&mut self, index: usize, style: &Style<'a>) -> Option<Rc<Ramp>> {
        let key = (index, style.viewport.map(f64::to_bits));
        if let Some(known) = self.ramps.get(&key) {
            return Some(Rc::clone(known));
        }
        let element = &self.document.elements[index];
        let is_radial = element.name == "radialGradient";
        if !is_radial && element.name != "linearGradient" {
            return None;
        }
        let mut chain = vec![element];
        while let Some(next) = chain.last().and_then(|last| self.target(last))
            && chain.len() < LONGEST_CHAIN
        {
            chain.push(&self.document.elements[next]);
        }
        let attribute = |name: &str| chain.iter().find_map(|element| element.attribute(name));
        let mut stops = chain.iter().map(|element| self.stops(element));
        let mut stops = stops.find(|stops| !stops.is_empty()).unwrap_or_default();

        let is_local = attribute("gradientUnits") != Some("userSpaceOnUse");
        let [width, height] = if is_local { [1.0; 2] } else { style.viewport };
        let diagonal = if is_local { 1.0 } else { style.diagonal() };
        let value = |name, whole: f64| attribute(name).and_then(|text| length(text, whole));
        let (circle, frame, has_length) = if is_radial {
            let radius = value("r", diagonal).unwrap_or(diagonal / 2.0);
            let center = [
                value("cx", width).unwrap_or(width / 2.0),
                value("cy", height).unwrap_or(height / 2.0),
            ];
            let focus = [value("fx", width), value("fy", height)];
            let mut focus =
                [0, 1].map(|axis| (focus[axis].unwrap_or(center[axis]) - center[axis]) / radius);
            // As browsers do, the focus is moved into the circle.
            let distance = focus[0].hypot(focus[1]);
            if distance > 0.99 {
                focus = focus.map(|value| value / distance * 0.99);
            }
            let start = value("fr", diagonal).unwrap_or(0.0) / radius;
            let frame =
                Affine::scaling(radius, radius).then(&Affine::translation(center[0], center[1]));
            (Some((focus, start.clamp(0.0, 0.99))), frame, radius > 0.0)
        } else {
            let x = value("x1", width).unwrap_or(0.0);
            let y = value("y1", height).unwrap_or(0.0);
            let dx = value("x2", width).unwrap_or(width) - x;
            let dy = value("y2", height).unwrap_or(0.0) - y;
            let frame = Affine::new(dx, dy, -dy, dx, x, y);
            (None, frame, dx != 0.0 || dy != 0.0)
        };
        if !has_length && stops.len() > 1 {
            // Only the last color is visible.
            stops.drain(..stops.len() - 1);
        }
        let own = attribute("gradientTransform").and_then(transform);
        let ramp = Rc::new(Ramp {
            stops,
            wrap: match attribute("spreadMethod") {
                Some("reflect") => WrapMode::MirrorRepeat,
                Some("repeat") => WrapMode::Repeat,
                _ => WrapMode::ClampToEdge,
            },
            circle,
            frame: frame.then(&own.unwrap_or(Affine::IDENTITY)),
            is_local,
            gradients: RefCell::default(),
        });
        self.ramps.insert(key, Rc::clone(&ramp));
        Some(ramp)
    }

    fn stops(&self, gradient: &Element) -> Vec<ColorStop> {
        let children = self.document.children(gradient);
        let mut last = 0.0;
        let stops = children.filter(|child| child.name == "stop").map(|stop| {
            let offset = stop.attribute("offset").and_then(opacity).unwrap_or(0.0);
            // Offsets do not go back.
            last = f32::max(last, offset);
            let [red, green, blue, alpha] = match property(stop, "stop-color") {
                Some(text) if text.eq_ignore_ascii_case("currentColor") => {
                    property(stop, "color").and_then(color)
                }
                Some(text) => color(text),
                None => None,
            }
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let opacity = property(stop, "stop-opacity").and_then(opacity);
            ColorStop {
                offset: last,
                color: [red, green, blue, alpha * opacity.unwrap_or(1.0)],
            }
        });
        stops.collect()
    }

    fn fill(&self, outline: &Outline, paint: &Painted, is_evenodd: bool) {
        let contours = || {
            let contours = outline.contours.iter();
            contours.map(|contour| outline.contour(contour))
        };
        self.fill_areas(contours, paint, is_evenodd);
    }

    /// Fills everything once, even if the contours overlap.
    fn fill_areas<'b, I: Iterator<Item = &'b [Vertex]>>(
        &self,
        contours: impl Fn() -> I,
        paint: &Painted,
        is_evenodd: bool,
    ) {
        let mut path = GraphicsPath::new();
        if let Some(areas) = sweep::areas(contours(), is_evenodd) {
            for area in areas {
                paint.add_polygon(&mut path, area, true);
            }
        } else {
            log::warn!("a shape in SVG is too complex to apply its fill rule");
            for contour in contours() {
                paint.add_polygon(&mut path, contour.iter().copied(), true);
            }
        }
        if !path.instructions().is_empty() {
            self.context.path(&path).fill(&paint.style);
        }
    }

    fn stroke(&self, outline: &Outline, paint: &Painted, style: &Style<'_>) {
        // Lines are drawn in a space with the size of pixels in which they are equally wide everywhere.
        let scale = style.transform.determinant().abs().sqrt();
        let to_image = Affine::scaling(1.0 / scale, 1.0 / scale).then(&style.transform);
        let Affine { a, b, c, d, .. } = to_image;
        let is_even =
            ((a * a) + (b * b) - 1.0).abs() < 1.0e-3 && ((a * c) + (b * d)).abs() < 1.0e-3;
        let to_line = to_image.inverse();
        let line = StrokeStyle {
            fill: paint.style.clone(),
            width: (style.width * scale) as f32,
            cap: style.cap,
            join: style.join,
            miter_limit: style.miter_limit as f32,
            ..StrokeStyle::default()
        };
        let mut path = GraphicsPath::new();
        let mut triangles = Vec::new();
        let mut add = |points: &[Vertex], closed| {
            if is_even && paint.is_opaque {
                paint.add_polygon(&mut path, points.iter().copied(), closed);
                return;
            }
            for mut triangle in line_triangles(points, &line, closed) {
                if !is_even {
                    triangle = triangle.map(|point| to_image.apply(point));
                }
                let [[x0, y0], [x1, y1], [x2, y2]] = triangle;
                // All in the same direction, so that they do not cancel each other out
                if ((x1 - x0) * (y2 - y0)) - ((y1 - y0) * (x2 - x0)) < 0.0 {
                    triangle.reverse();
                }
                triangles.push(triangle);
            }
        };
        let dashes: Vec<f64> = style.dashes.iter().map(|length| length * scale).collect();
        for contour in &outline.contours {
            let mut points = outline.contour(contour).to_vec();
            if !is_even {
                for point in &mut points {
                    *point = to_line.apply(*point);
                }
            }
            if let [[x, y]] = points[..] {
                // Only the caps are visible.
                if style.cap != LineCap::Butt {
                    add(&[[x - 0.005, y], [x + 0.005, y]], false);
                }
            } else if let Some(parts) = dashed(&points, contour, &dashes, style.dash_offset * scale)
            {
                for part in parts {
                    add(&part, false);
                }
            } else {
                add(&points, contour.closed);
            }
        }
        if !path.instructions().is_empty() {
            self.context.path(&path).stroke(line);
        }
        if !triangles.is_empty() {
            self.fill_areas(
                || triangles.iter().map(|triangle| &triangle[..]),
                paint,
                false,
            );
        }
    }
}

/// An element with the style around it and the size that `<use>` gives it.
type Open<'a> = (usize, Rc<Style<'a>>, Option<[Option<f64>; 2]>);

fn coordinate(element: &Element, name: &str, whole: f64) -> Option<f64> {
    length(property(element, name)?, whole)
}

/// The lowest and the highest coordinates.
fn bounds(points: impl Iterator<Item = Vertex>) -> [Vertex; 2] {
    let nothing = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    points.fold(nothing, |[low, high], point| {
        [
            [0, 1].map(|axis| low[axis].min(point[axis])),
            [0, 1].map(|axis| high[axis].max(point[axis])),
        ]
    })
}

/// Divides a line into dashes. `None` if it has none.
fn dashed(
    points: &[Vertex],
    contour: &Contour,
    dashes: &[f64],
    offset: f64,
) -> Option<Vec<Vec<Vertex>>> {
    let total: f64 = dashes.iter().sum();
    let ends = points.iter().skip(1).chain(points.first());
    let edge_count = points.len() - usize::from(!contour.closed);
    let edges = points.iter().zip(ends).take(edge_count);
    let length_of = |a: &Vertex, b: &Vertex| (b[0] - a[0]).hypot(b[1] - a[1]);
    let length: f64 = edges.clone().map(|(a, b)| length_of(a, b)).sum();
    let count = length / total * dashes.len() as f64;
    // Not a number if there are no dashes
    if !(total > 0.0 && offset.is_finite() && count < MOST_DASHES) {
        return None;
    }

    let mut index = 0;
    let mut rest = offset.rem_euclid(total);
    while rest >= dashes[index] {
        rest -= dashes[index];
        index = (index + 1) % dashes.len();
    }
    // How long the current dash or gap still is
    let mut rest = dashes[index] - rest;
    let mut parts = Vec::new();
    let mut part = Vec::new();
    if index % 2 == 0 {
        part.push(points[0]);
    }
    for (a, b) in edges {
        let edge = length_of(a, b);
        let mut done = 0.0;
        while edge - done > rest {
            done += rest;
            let at = [0, 1].map(|axis| a[axis] + ((b[axis] - a[axis]) * done / edge));
            if index % 2 == 0 {
                part.push(at);
                parts.push(std::mem::take(&mut part));
            } else {
                part = vec![at];
            }
            index = (index + 1) % dashes.len();
            rest = dashes[index];
        }
        rest -= edge - done;
        if index % 2 == 0 {
            part.push(*b);
        }
    }
    if part.len() > 1 {
        parts.push(part);
    }
    Some(parts)
}
