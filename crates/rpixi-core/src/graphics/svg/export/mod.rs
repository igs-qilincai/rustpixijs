// Ported from PixiJS v8.24.0 src/scene/graphics/shared/svg/{SVGExporter,buildSVGStyle,buildSVGDefinitions}.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

mod path;
#[cfg(test)]
mod tests;

use std::fmt::{self, Write};

use super::{GraphicsContext, SvgError};
use crate::color::Color;
use crate::graphics::GraphicsInstruction;
use crate::interface::{
    FillStyle, Gradient, GradientKind, LineCap, LineJoin, Paint, StrokeStyle, TextureSpace,
};

impl GraphicsContext {
    /// Exports the drawing as an SVG document, keeping two decimal places in path coordinates.
    /// See [`Self::to_svg_with_precision`] for limitations.
    pub fn to_svg(&self) -> Result<String, SvgError> {
        self.to_svg_with_precision(2)
    }

    /// Exports solid and gradient fills and strokes, including holes. The precision
    /// is the number of decimal places in coordinates and the view box (0 to 100).
    ///
    /// As in PixiJS, texture instructions are skipped, texture and pattern paints
    /// fall back to a solid color and strokes are centered. Gradient stops lose
    /// alpha. A radial gradient exports the outer circle and focus only. Export
    /// does not change the drawing. Non-finite coordinates and documents over
    /// 128 MiB are rejected.
    pub fn to_svg_with_precision(&self, precision: u8) -> Result<String, SvgError> {
        if precision > 100 {
            return Err(SvgError::Precision);
        }
        let mut out = Document {
            text: String::new(),
            precision,
            limit: 128 << 20,
        };
        out.draw(self).map_err(|_| SvgError::Export)?;
        Ok(out.text)
    }
}

// Nested paths can share their inputs. Limit the expanded document as it is written.
struct Document {
    text: String,
    precision: u8,
    limit: usize,
}

impl Write for Document {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > self.limit - self.text.len() {
            return Err(fmt::Error);
        }
        self.text.try_reserve(text.len()).map_err(|_| fmt::Error)?;
        self.text.push_str(text);
        Ok(())
    }
}

impl Document {
    fn draw(&mut self, context: &GraphicsContext) -> fmt::Result {
        let bounds = context.bounds();
        let [x, y, right, bottom] =
            [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y].map(f64::from);
        let [x, y, width, height] = [x, y, right - x, bottom - y].map(|n| self.number(n));
        let (x, y, width, height) = (x?, y?, width?, height?);
        write!(
            self,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="{x} {y} {width} {height}">"#
        )?;
        let instructions = context.instructions();
        let mut count = 0;
        for instruction in &instructions {
            let style = match instruction {
                GraphicsInstruction::Fill { style, .. } => style,
                GraphicsInstruction::Stroke { style, .. } => &style.fill,
                GraphicsInstruction::Texture(_) => continue,
            };
            if let Paint::Gradient(gradient) = &style.paint {
                if count == 0 {
                    self.write_str("<defs>")?;
                }
                self.gradient(count, gradient)?;
                count += 1;
            }
        }
        if count != 0 {
            self.write_str("</defs>")?;
        }
        let mut next = 0;
        for instruction in instructions {
            let (path, hole, fill, stroke) = match &instruction {
                GraphicsInstruction::Fill { path, style, hole } => (path, hole, style, None),
                GraphicsInstruction::Stroke { path, style, hole } => {
                    (path, hole, &style.fill, Some(style))
                }
                GraphicsInstruction::Texture(_) => continue,
            };
            self.write_str(r#"<path d=""#)?;
            self.path(path, false)?;
            if let Some(hole) = hole {
                self.path(hole, true)?;
            }
            self.write_char('"')?;
            self.style(fill, stroke, &mut next)?;
            if hole.is_some() && stroke.is_none() {
                self.write_str(r#" fill-rule="evenodd""#)?;
            }
            self.write_str("/>")?;
        }
        self.write_str("</svg>")
    }

    // JavaScript toFixed rounds exact ties away from zero. Rust's fixed
    // formatting rounds them to even. A decimal tie has one extra binary digit.
    fn number(&self, n: f64) -> Result<String, fmt::Error> {
        if !n.is_finite() {
            return Err(fmt::Error);
        }
        if n.fract() == 0.0 {
            return Ok(if n == 0.0 { "0".into() } else { n.to_string() });
        }
        let mut text = format!("{:.*}", usize::from(self.precision), n);
        let binary = n.abs() * 2f64.powi(i32::from(self.precision));
        // For a tie, 5^precision mod 4 = 1 preserves the parity of the
        // digit before the tie. Correct only those Rust rounded down.
        if binary.fract() == 0.5 && binary.trunc() % 2.0 == 0.0 {
            let digit = text.pop().ok_or(fmt::Error)?;
            text.push(char::from(digit as u8 + 1));
        }
        if self.precision != 0 {
            let len = text.trim_end_matches('0').trim_end_matches('.').len();
            text.truncate(len);
        }
        if text == "-0" {
            text.remove(0);
        }
        Ok(text)
    }

    fn gradient(&mut self, index: usize, gradient: &Gradient) -> fmt::Result {
        let units = match gradient.options().space {
            TextureSpace::Global => "userSpaceOnUse",
            TextureSpace::Local => "objectBoundingBox",
        };
        let tag = match gradient.kind() {
            GradientKind::Linear { .. } => "linearGradient",
            GradientKind::Radial { .. } => "radialGradient",
        };
        write!(
            self,
            r#"<{tag} id="pixi-grad-{index}" gradientUnits="{units}""#
        )?;
        match gradient.kind() {
            GradientKind::Linear { start, end } => {
                finite([start.x, start.y, end.x, end.y])?;
                write!(
                    self,
                    r#" x1="{}" y1="{}" x2="{}" y2="{}">"#,
                    start.x, start.y, end.x, end.y
                )?;
            }
            GradientKind::Radial {
                outer_center,
                outer_radius,
                center,
                ..
            } => {
                finite([
                    center.x,
                    center.y,
                    outer_center.x,
                    outer_center.y,
                    *outer_radius,
                ])?;
                write!(
                    self,
                    r#" cx="{}" cy="{}" r="{outer_radius}" fx="{}" fy="{}">"#,
                    outer_center.x, outer_center.y, center.x, center.y
                )?;
            }
        }
        for stop in gradient.stops() {
            finite([stop.offset])?;
            let hex = Color::new(stop.color).map_err(|_| fmt::Error)?.to_hex();
            write!(
                self,
                r#"<stop offset="{}" stop-color="{hex}"/>"#,
                stop.offset
            )?;
        }
        write!(self, "</{tag}>")
    }

    fn style(
        &mut self,
        fill: &FillStyle,
        stroke: Option<&StrokeStyle>,
        next: &mut usize,
    ) -> fmt::Result {
        finite([fill.alpha])?;
        let key = if stroke.is_some() {
            self.write_str(r#" fill="none""#)?;
            "stroke"
        } else {
            "fill"
        };
        if matches!(fill.paint, Paint::Gradient(_)) {
            write!(self, r#" {key}="url(#pixi-grad-{next})""#)?;
            *next += 1;
        } else {
            let hex = Color::new(fill.color).map_err(|_| fmt::Error)?.to_hex();
            write!(self, r#" {key}="{hex}""#)?;
        }
        if let Some(s) = stroke {
            finite([s.width, s.miter_limit])?;
            write!(self, r#" stroke-width="{}""#, s.width)?;
            match s.cap {
                LineCap::Butt => (),
                LineCap::Round => self.write_str(r#" stroke-linecap="round""#)?,
                LineCap::Square => self.write_str(r#" stroke-linecap="square""#)?,
            }
            match s.join {
                LineJoin::Miter if s.miter_limit != 10.0 => {
                    write!(self, r#" stroke-miterlimit="{}""#, s.miter_limit)?
                }
                LineJoin::Miter => (),
                LineJoin::Round => self.write_str(r#" stroke-linejoin="round""#)?,
                LineJoin::Bevel => self.write_str(r#" stroke-linejoin="bevel""#)?,
            }
        }
        if fill.alpha < 1.0 {
            write!(self, r#" {key}-opacity="{}""#, fill.alpha)?;
        }
        Ok(())
    }
}

fn finite<const N: usize>(values: [f32; N]) -> fmt::Result {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(fmt::Error)
    }
}
