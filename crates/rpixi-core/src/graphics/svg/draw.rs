// Ported from PixiJS v8.24.0 src/scene/graphics/shared/svg/SVGParser.ts, parseSVGStyle.ts, parseSVGDefinitions.ts,
// parseSVGFloatAttribute.ts, utils/extractSvgUrlId.ts and utils/fillOperations.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! SVG as `GraphicsContext.svg` of PixiJS understands it.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use super::path_data::{estimated_area, subpaths};
use super::xml::Element;
use super::{Numbers, SvgDocument, SvgError, parse_path_data, to_number};
use crate::color::Color;
use crate::graphics::style::{default_fill_style, default_stroke_style, rounded};
use crate::graphics::{GraphicsContext, GraphicsInstruction, GraphicsPath};
use crate::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, Paint, StrokeStyle, TextureSpace,
};
use crate::math::Point;

/// Drawing ends after a shape that reaches this many points. Without a limit, a small file could use up the memory.
const MOST_POINTS: usize = 1 << 23;
/// Gradients after that many radial ones have small textures, for the same reason.
const MOST_RADIAL_GRADIENTS: usize = 1 << 10;
const SMALL_TEXTURE: u32 = 32;

type Gradients<'a> = HashMap<&'a str, Rc<Gradient>>;

pub(super) fn draw(document: &SvgDocument, context: &GraphicsContext) -> Result<(), SvgError> {
    let gradients = gradients(document)?;
    let drawing = Drawing {
        document,
        context,
        gradients,
        points: Cell::new(0),
    };
    let root = document.root();
    let styles = drawing.styles(root)?;
    for child in document.children(root) {
        if !child.is("defs") {
            drawing.draw(child, &styles)?;
        }
    }
    if drawing.is_full() {
        log::warn!("an SVG document has too many points to draw all of it");
    }
    Ok(())
}

pub(super) fn gradients(document: &SvgDocument) -> Result<Gradients<'_>, SvgError> {
    let mut gradients = Gradients::new();
    let mut radial_count = 0;
    let elements = document.descendants(document.root());
    let definitions = elements.filter(|element| element.is("defs"));
    for element in definitions.flat_map(|definitions| document.children(definitions)) {
        let is_radial = element.is("radialGradient");
        if is_radial || element.is("linearGradient") {
            radial_count += usize::from(is_radial);
            let is_small = radial_count > MOST_RADIAL_GRADIENTS;
            let gradient = gradient(document, element, is_radial, is_small)?;
            gradients.insert(element.attribute("id").unwrap_or(""), Rc::new(gradient));
        }
    }
    Ok(gradients)
}

fn gradient(
    document: &SvgDocument,
    element: &Element,
    is_radial: bool,
    is_small: bool,
) -> Result<Gradient, SvgError> {
    let value = |name, default| coordinate(element, name, default) as f32;
    let kind = if is_radial {
        let (cx, cy) = (value("cx", 0.5), value("cy", 0.5));
        let center = Point::new(value("fx", f64::from(cx)), value("fy", f64::from(cy)));
        GradientKind::Radial {
            center,
            inner_radius: value("fr", 0.0),
            outer_center: Point::new(cx, cy),
            outer_radius: value("r", 0.5),
            scale: 1.0,
            rotation: 0.0,
        }
    } else {
        GradientKind::Linear {
            start: Point::new(value("x1", 0.0), value("y1", 0.0)),
            end: Point::new(value("x2", 1.0), value("y2", 0.0)),
        }
    };
    let stops = document.children(element).map(|stop| {
        let color = stop.attribute("stop-color");
        let color = color.ok_or_else(|| missing(stop, "stop-color"))?;
        let [red, green, blue] = rounded(&Color::new(color)?);
        Ok(ColorStop {
            offset: coordinate(stop, "offset", 0.0) as f32,
            color: [red, green, blue, 1.0],
        })
    });
    let stops = stops.collect::<Result<_, SvgError>>()?;
    let units = element.attribute("gradientUnits").unwrap_or("");
    let is_local = units.is_empty() || units == "objectBoundingBox";
    let default = GradientOptions::default();
    let options = GradientOptions {
        texture_size: if is_small {
            SMALL_TEXTURE
        } else {
            default.texture_size
        },
        space: if is_local {
            TextureSpace::Local
        } else {
            TextureSpace::Global
        },
        ..default
    };
    Ok(Gradient::new(kind, stops, options))
}

fn missing(element: &Element, attribute: &'static str) -> SvgError {
    SvgError::MissingAttribute {
        element: element.name.clone(),
        attribute,
    }
}

/// A number or a percentage.
fn coordinate(element: &Element, name: &str, default: f64) -> f64 {
    let percentage = element.attribute(name).unwrap_or("").trim();
    match percentage.strip_suffix('%').map(to_number) {
        Some(percentage) if percentage.is_nan() => default,
        Some(percentage) => percentage / 100.0,
        None => number(element, name, default),
    }
}

fn number(element: &Element, name: &str, default: f64) -> f64 {
    match element.attribute(name) {
        None | Some("") => default,
        Some(value) => to_number(value),
    }
}

/// What an element says about its fill or stroke. The rest is inherited.
#[derive(Clone, Default)]
struct Style {
    color: Option<[f32; 3]>,
    /// Overrides every color. `Some(None)` is a reference that leads nowhere.
    gradient: Option<Option<Rc<Gradient>>>,
    alpha: Option<f32>,
    width: Option<f32>,
}

impl Style {
    fn over(self, inherited: &Self) -> Self {
        let inherited = inherited.clone();
        Self {
            color: self.color.or(inherited.color),
            gradient: self.gradient.or(inherited.gradient),
            alpha: self.alpha.or(inherited.alpha),
            width: self.width.or(inherited.width),
        }
    }

    fn over_default(&self, default: FillStyle) -> FillStyle {
        FillStyle {
            color: self.color.unwrap_or(default.color),
            alpha: self.alpha.unwrap_or(default.alpha),
            paint: match &self.gradient {
                Some(Some(gradient)) => Paint::Gradient(Rc::clone(gradient)),
                _ => default.paint,
            },
        }
    }

    fn fill(&self) -> FillStyle {
        self.over_default(default_fill_style())
    }

    fn stroke(&self) -> StrokeStyle {
        let default = default_stroke_style();
        StrokeStyle {
            fill: self.over_default(default.fill),
            width: self.width.unwrap_or(default.width),
            ..default
        }
    }
}

/// `None` if there is no fill or stroke.
#[derive(Clone, Default)]
struct Styles {
    fill: Option<Style>,
    stroke: Option<Style>,
}

struct Drawing<'a> {
    document: &'a SvgDocument,
    context: &'a GraphicsContext,
    gradients: Gradients<'a>,
    /// How many the paths have so far
    points: Cell<usize>,
}

impl Drawing<'_> {
    const fn is_full(&self) -> bool {
        self.points.get() >= MOST_POINTS
    }

    fn count(&self, path: &GraphicsPath) {
        self.points.update(|points| points + path.shapes().cost());
    }

    fn styles(&self, element: &Element) -> Result<Styles, SvgError> {
        const PROPERTIES: [&str; 6] = [
            "fill",
            "fill-opacity",
            "stroke",
            "stroke-width",
            "stroke-opacity",
            "opacity",
        ];
        let (mut fill, mut stroke) = (Style::default(), Style::default());
        let (mut has_fill, mut has_stroke) = (false, false);
        let mut set = |name: &str, value: &str| {
            let value = value.trim();
            let opacity = Some(to_number(value) as f32);
            match name {
                "fill" => has_fill |= self.paint(&mut fill, value)?,
                "stroke" => has_stroke |= self.paint(&mut stroke, value)?,
                "stroke-width" => stroke.width = opacity,
                "fill-opacity" => fill.alpha = opacity,
                "stroke-opacity" => stroke.alpha = opacity,
                "opacity" => {
                    fill.alpha = opacity;
                    stroke.alpha = opacity;
                }
                _ => {}
            }
            Ok::<_, SvgError>(())
        };
        for name in PROPERTIES {
            if let Some(value) = element.attribute(name).filter(|value| !value.is_empty()) {
                set(name, value)?;
            }
        }
        for property in element.attribute("style").unwrap_or("").split(';') {
            let mut parts = property.trim().split(':');
            if let (Some(name), Some(value)) = (parts.next(), parts.next()) {
                set(name, value)?;
            }
        }
        Ok(Styles {
            fill: has_fill.then_some(fill),
            stroke: has_stroke.then_some(stroke),
        })
    }

    /// Returns whether something is painted.
    fn paint(&self, style: &mut Style, value: &str) -> Result<bool, SvgError> {
        if value == "none" {
            return Ok(false);
        }
        if value.starts_with("url(") {
            style.gradient = Some(self.gradients.get(url_id(value)).cloned());
        } else {
            style.color = Some(rounded(&Color::new(value)?));
        }
        Ok(true)
    }

    fn draw(&self, element: &Element, inherited: &Styles) -> Result<(), SvgError> {
        if self.is_full() {
            return Ok(());
        }
        let own = self.styles(element)?;
        let merge = |own: Option<Style>, inherited: &Option<Style>| match (own, inherited) {
            (Some(own), Some(inherited)) => Some(own.over(inherited)),
            (own, inherited) => own.or_else(|| inherited.clone()),
        };
        let styles = Styles {
            fill: merge(own.fill, &inherited.fill),
            stroke: merge(own.stroke, &inherited.stroke),
        };

        let mut fill = styles.fill.as_ref().map(Style::fill);
        let stroke = styles.stroke.as_ref().map(Style::stroke);
        if fill.is_none() && stroke.is_none() {
            fill = Some(FillStyle {
                color: [0.0; 3],
                ..default_fill_style()
            });
        }
        self.draw_shape(element, fill.as_ref(), stroke.as_ref())?;
        for child in self.document.children(element) {
            self.draw(child, &styles)?;
        }
        Ok(())
    }

    fn draw_shape(
        &self,
        element: &Element,
        fill: Option<&FillStyle>,
        stroke: Option<&StrokeStyle>,
    ) -> Result<(), SvgError> {
        let context = self.context;
        let value = |name| number(element, name, 0.0) as f32;
        let points = || {
            let points = element.attribute("points").unwrap_or("");
            let points: Vec<_> = Numbers::new(points).map(|value| value as f32).collect();
            if points.is_empty() {
                Err(missing(element, "points"))
            } else {
                Ok(points)
            }
        };
        let mut fill = fill;
        match element.name.to_ascii_lowercase().as_str() {
            "path" => {
                let data = element.attribute("d");
                let data = data.ok_or_else(|| missing(element, "d"))?;
                return self.draw_path(element, data, fill, stroke);
            }
            "circle" => {
                let radius = value("r");
                context.ellipse(value("cx"), value("cy"), radius, radius);
            }
            "rect" => {
                let [x, y, width, height] = ["x", "y", "width", "height"].map(value);
                let mut radius = value("rx");
                if radius == 0.0 || radius.is_nan() {
                    radius = value("ry");
                }
                if radius == 0.0 || radius.is_nan() {
                    context.rect(x, y, width, height);
                } else {
                    context.round_rect(x, y, width, height, radius);
                }
            }
            "ellipse" => {
                context.begin_path();
                context.ellipse(value("cx"), value("cy"), value("rx"), value("ry"));
            }
            "line" => {
                context.begin_path();
                context.move_to(value("x1"), value("y1"));
                context.line_to(value("x2"), value("y2"));
                fill = None;
            }
            "polygon" => {
                context.poly(points()?, true);
            }
            "polyline" => {
                context.poly(points()?, false);
                fill = None;
            }
            "g" | "svg" => return Ok(()),
            name => {
                log::warn!("<{name}> is not supported in SVG");
                return Ok(());
            }
        }
        self.finish_path(fill, stroke);
        Ok(())
    }

    fn finish_path(&self, fill: Option<&FillStyle>, stroke: Option<&StrokeStyle>) {
        if let Some(fill) = fill {
            self.context.fill(fill);
        }
        if let Some(stroke) = stroke {
            self.context.stroke(stroke);
        }
        if let Some(
            GraphicsInstruction::Fill { path, .. } | GraphicsInstruction::Stroke { path, .. },
        ) = self.context.last_instruction()
        {
            self.count(&path);
        }
    }

    fn draw_path(
        &self,
        element: &Element,
        data: &str,
        fill: Option<&FillStyle>,
        stroke: Option<&StrokeStyle>,
    ) -> Result<(), SvgError> {
        let rule = element.attribute("fill-rule").unwrap_or("");
        let mut parts = subpaths(data);
        if rule != "evenodd" || parts.len() < 2 {
            let mut path = GraphicsPath::from_svg(data)?;
            path.check_for_holes = rule.is_empty() || rule == "evenodd";
            self.context.path(&path);
            self.finish_path(fill, stroke);
            return Ok(());
        }

        // The largest part is filled. The others are holes, or alternately filled and cut out if they seem to be
        // inside of each other.
        parts.sort_by(|a, b| estimated_area(b).total_cmp(&estimated_area(a)));
        let areas: Vec<_> = parts.iter().map(|part| estimated_area(part)).collect();
        let are_holes = parts.len() > 3 || !are_nested(&areas);
        for (index, part) in parts.into_iter().enumerate() {
            let mut path = GraphicsPath::new();
            path.check_for_holes = true;
            self.context.begin_path();
            parse_path_data(part, &mut path)?;
            self.context.path(&path);
            if index == 0 || (!are_holes && index % 2 == 0) {
                self.finish_path(fill, stroke);
            } else {
                self.count(&path);
                self.context.cut();
            }
            if self.is_full() {
                break;
            }
        }
        Ok(())
    }
}

/// Whether shapes with these areas, the largest first, are likely to be inside of each other.
pub(super) fn are_nested(areas: &[f64]) -> bool {
    match areas {
        [largest, second, .., smallest] => !(largest / second > 3.0 && second / smallest < 2.0),
        _ => true,
    }
}

/// The id in `url(#id)`.
fn url_id(url: &str) -> &str {
    let trim = |text: &'_ str| -> usize { text.len() - text.trim_start().len() };
    let start = url.find('(').map_or(url.len(), |start| start + 1);
    let mut rest = &url[start..];
    rest = &rest[trim(rest)..];
    rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest).trim_start();
    let Some(id) = rest.strip_prefix('#') else {
        return "";
    };
    let is_end = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')');
    id.split(is_end).next().unwrap_or("")
}
