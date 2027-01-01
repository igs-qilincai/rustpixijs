//! Paints glyphs into pixels, as PixiJS does with Canvas 2D: pages of bitmap fonts, and texts that have to be composited as
//! a whole.

use std::ops::Range;
use std::rc::Rc;

use rpixi_core::interface::{
    AlphaMode, FillStyle, Gradient, GradientKind, Paint, TextureContent, TextureFormat, TextureId,
    TextureLibrary,
};
use rpixi_core::math::{Matrix, Point};

use crate::blur::{Blur, spread};
use crate::paint::{GlyphDraw, GlyphPart, ResolvedGradient};
use crate::raster::{GlyphContent, GlyphImage, GlyphKey};
use crate::style::{DropShadow, non_negative};

/// A part of the picture of a text, in premultiplied RGBA.
pub(crate) struct Target<'a> {
    pub pixels: &'a mut [u8],
    pub width: usize,
    pub height: usize,
    /// Where the upper left corner is, in pixels from the origin of the text.
    pub left: i32,
    pub top: i32,
}

/// Something could not be painted, and was left out.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("text cannot be filled with {0:?}: its pixels are not known, or not 8-bit RGBA")]
pub(crate) struct UnreadableTexture(TextureId);

/// The image of a glyph, and where its origin is.
type Placed = (Rc<GlyphImage>, i32, i32);

/// Memory to work with.
#[derive(Debug, Default)]
pub(crate) struct Painter {
    /// The glyphs of a shadow.
    group: Vec<Placed>,
    mask: Vec<u8>,
    row: Vec<[u8; 4]>,
    blur: Blur,
}

/// What [`Painter::paint`] needs to know besides the glyphs.
pub(crate) struct Options<'a> {
    /// Pixels per unit.
    pub resolution: f32,
    /// Where textures and patterns begin, in units of the text.
    pub pattern_origin: Point,
    pub textures: &'a TextureLibrary,
}

impl Painter {
    /// Draws one after the other on top of what is there. `image_of` returns the image of a key, and `place` a gradient
    /// in units of the text.
    pub fn paint<'a>(
        &mut self,
        target: &mut Target<'_>,
        draws: impl Iterator<Item = GlyphDraw<'a>>,
        options: &Options<'_>,
        mut image_of: impl FnMut(&GlyphKey) -> Option<Rc<GlyphImage>>,
        place: impl Fn(&GlyphDraw<'a>, &Gradient) -> ResolvedGradient,
    ) -> Result<(), UnreadableTexture> {
        let mut result = Ok(());
        let mut draws = draws.peekable();
        let mut ink: Option<(GlyphDraw<'a>, Ink<'_>)> = None;
        while let Some(draw) = draws.next() {
            if let Some(shadow) = draw.style.drop_shadow.as_ref().filter(|_| draw.is_shadow) {
                let mut group = std::mem::take(&mut self.group);
                group.extend(image_of(&draw.key).map(|image| (image, draw.x, draw.y)));
                // Where there is a choice, as if the glyphs were drawn without a picture.
                let is_plain = shadow.blur <= 0.0 && shadow.alpha >= 1.0;
                let belongs = |next: &GlyphDraw<'a>| !is_plain && is_together(&draw, next);
                while let Some(next) = draws.next_if(belongs) {
                    group.extend(image_of(&next.key).map(|image| (image, next.x, next.y)));
                }
                self.shadow(target, &group, shadow, options.resolution);
                group.clear();
                self.group = group;
                continue;
            }
            let Some(image) = image_of(&draw.key) else {
                continue;
            };
            let known = ink.as_ref().is_some_and(|(of, _)| is_together(of, &draw));
            if !known {
                let fill = match (draw.part, &draw.style.stroke) {
                    (GlyphPart::Stroke, Some(stroke)) => &stroke.fill,
                    _ => &draw.style.fill,
                };
                let new = Ink::new(fill, options, |gradient| place(&draw, gradient));
                let new = new.unwrap_or_else(|error| {
                    result = Err(error);
                    Ink::Nothing
                });
                ink = Some((draw, new));
            }
            if let Some((_, ink)) = &ink {
                self.glyph(target, &image, draw.x, draw.y, ink);
            }
        }
        result
    }

    fn glyph(
        &mut self,
        target: &mut Target<'_>,
        image: &GlyphImage,
        x: i32,
        y: i32,
        ink: &Ink<'_>,
    ) {
        let (x, y) = (
            x.saturating_add(image.left).saturating_sub(target.left),
            y.saturating_add(image.top).saturating_sub(target.top),
        );
        let (columns, rows) = (
            inside(x, image.width, target.width),
            inside(y, image.height, target.height),
        );
        if columns.is_empty() || matches!(ink, Ink::Nothing) {
            return;
        }
        let bytes = match image.content {
            GlyphContent::Mask => 1,
            GlyphContent::Color => 4,
        };
        for row in rows {
            let to_y = (y + row as i32) as usize;
            let to = (to_y * target.width + (x + columns.start as i32) as usize) * 4;
            let Some(to) = target.pixels.get_mut(to..to + columns.len() * 4) else {
                return;
            };
            let (to, _) = to.as_chunks_mut::<4>();
            let from = row * image.width as usize * bytes;
            let from = &image.data[from + columns.start * bytes..from + columns.end * bytes];
            match (image.content, ink) {
                (GlyphContent::Mask, Ink::Solid(color)) => {
                    for (to, coverage) in to.iter_mut().zip(from) {
                        match coverage {
                            0 => {}
                            255 if color[3] == 255 => *to = *color,
                            _ => over(to, scaled(*color, *coverage)),
                        }
                    }
                }
                (GlyphContent::Mask, _) => {
                    let text_x = x + columns.start as i32 + target.left;
                    self.row.clear();
                    self.row.resize(columns.len(), [0; 4]);
                    ink.colors(text_x, to_y as i32 + target.top, &mut self.row);
                    for ((to, coverage), color) in to.iter_mut().zip(from).zip(&self.row) {
                        if *coverage > 0 {
                            over(to, scaled(*color, *coverage));
                        }
                    }
                }
                // Only the alpha of a plain color counts.
                (GlyphContent::Color, ink) => {
                    let alpha = match ink {
                        Ink::Solid(color) => color[3],
                        _ => 255,
                    };
                    let (from, _) = from.as_chunks::<4>();
                    for (to, color) in to.iter_mut().zip(from) {
                        over(to, scaled(*color, alpha));
                    }
                }
            }
        }
    }

    /// The glyphs of a shadow do not cover each other twice.
    fn shadow(
        &mut self,
        target: &mut Target<'_>,
        group: &[Placed],
        shadow: &DropShadow,
        resolution: f32,
    ) {
        let sigma = non_negative(shadow.blur) * resolution / 2.0;
        let spread = spread(sigma) as i32;
        let offset = shadow.offset();
        let (shift_x, part_x) = split(offset.x * resolution);
        let (shift_y, part_y) = split(offset.y * resolution);

        // The part of the mask that matters, in pixels of the text.
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for (image, x, y) in group {
            let (left, top) = (x.saturating_add(image.left), y.saturating_add(image.top));
            (x0, y0) = (x0.min(left), y0.min(top));
            x1 = x1.max(left.saturating_add(image.width as i32));
            y1 = y1.max(top.saturating_add(image.height as i32));
        }
        // What is not in the target can still get there by the blur, and one pixel more by the part of the offset.
        let room = spread + 1;
        let (left, top) = (
            target.left.saturating_sub(shift_x),
            target.top.saturating_sub(shift_y),
        );
        let (right, bottom) = (
            left.saturating_add(target.width as i32),
            top.saturating_add(target.height as i32),
        );
        x0 = x0.max(left.saturating_sub(room)).saturating_sub(room);
        y0 = y0.max(top.saturating_sub(room)).saturating_sub(room);
        x1 = x1.min(right.saturating_add(room)).saturating_add(room);
        y1 = y1.min(bottom.saturating_add(room)).saturating_add(room);
        if x0.saturating_add(2 * room) >= x1 || y0.saturating_add(2 * room) >= y1 {
            return;
        }

        let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
        self.mask.clear();
        self.mask.resize(width * height, 0);
        // The room around it has to stay empty for the blur.
        let room = room as usize;
        for (image, x, y) in group {
            let x = x.saturating_add(image.left).saturating_sub(x0);
            let y = y.saturating_add(image.top).saturating_sub(y0);
            let columns = inside(x, image.width, width - room);
            if columns.is_empty() {
                continue;
            }
            for row in inside(y, image.height, height - room) {
                let to = (y + row as i32) as usize * width + (x + columns.start as i32) as usize;
                let to = self.mask[to..].iter_mut();
                let from = row * image.width as usize;
                let from = from + columns.start..from + columns.end;
                let add = |(to, alpha): (&mut u8, &u8)| *to = alpha + multiply(*to, 255 - alpha);
                match image.content {
                    GlyphContent::Mask => to.zip(&image.data[from]).for_each(add),
                    GlyphContent::Color => {
                        let (colors, _) = image.data.as_chunks::<4>();
                        let alphas = colors[from].iter().map(|color| &color[3]);
                        to.zip(alphas).for_each(add);
                    }
                }
            }
        }
        self.blur.run(&mut self.mask, width, height, sigma);

        // Each pixel of the target is between four of the mask. The first is the last of them. What is at the edge of
        // the mask is empty or far from the target.
        let (from_x, from_y) = (
            (target.left - shift_x).saturating_sub(x0),
            (target.top - shift_y).saturating_sub(y0),
        );
        let (columns, rows) = (
            reached(from_x, width, target.width),
            reached(from_y, height, target.height),
        );
        if columns.is_empty() {
            return;
        }
        let color = premultiplied(shadow.color, shadow.alpha);
        let is_whole = part_x == 0.0 && part_y == 0.0;
        for row in rows {
            let to = row * target.width;
            let to = &mut target.pixels[(to + columns.start) * 4..(to + columns.end) * 4];
            let at = (from_y + row as i32) as usize * width;
            let at = at + (from_x + columns.start as i32) as usize;
            let (above, below) = (&self.mask[at - width - 1..], &self.mask[at - 1..]);
            let pairs = above.array_windows().zip(below.array_windows());
            for (to, ([a, b], [c, d])) in to.as_chunks_mut().0.iter_mut().zip(pairs) {
                let coverage = if is_whole {
                    *d
                } else {
                    let [a, b, c, d] = [a, b, c, d].map(|value| f32::from(*value));
                    let (above, below) = (b + (a - b) * part_x, d + (c - d) * part_x);
                    (below + (above - below) * part_y + 0.5) as u8
                };
                if coverage > 0 {
                    over(to, scaled(color, coverage));
                }
            }
        }
    }
}

/// Whether Canvas 2D draws both in one call.
pub(crate) fn is_together(a: &GlyphDraw<'_>, b: &GlyphDraw<'_>) -> bool {
    a.part == b.part
        && a.is_shadow == b.is_shadow
        && std::ptr::eq(a.line, b.line)
        && std::ptr::eq(a.span, b.span)
}

/// Which part of `length` pixels beginning at `start` is from 0 to `end`.
fn inside(start: i32, length: u32, end: usize) -> Range<usize> {
    let end = i64::try_from(end).unwrap_or(i64::MAX);
    let start = i64::from(start);
    let (first, last) = ((-start).max(0), (end - start).min(i64::from(length)));
    first as usize..last.max(first) as usize
}

/// Which of `end` pixels are between two of `length` values. The pixel 0 is between `from` and the value before.
fn reached(from: i32, length: usize, end: usize) -> Range<usize> {
    let from = i64::from(from);
    let length = i64::try_from(length).unwrap_or(i64::MAX);
    let end = i64::try_from(end).unwrap_or(i64::MAX);
    let first = (1 - from).max(0);
    let last = length.saturating_sub(from).min(end);
    first as usize..last.max(first) as usize
}

/// Whole pixels, and what remains. Hardly any remainder is none.
fn split(offset: f32) -> (i32, f32) {
    let (whole, part) = (offset.floor(), offset - offset.floor());
    if part < 1.0 / 256.0 {
        (whole as i32, 0.0)
    } else if part > 255.0 / 256.0 {
        (whole as i32 + 1, 0.0)
    } else {
        (whole as i32, part)
    }
}

/// Divided by 255 and rounded.
const fn multiply(a: u8, b: u8) -> u8 {
    let product = a as u32 * b as u32 + 128;
    ((product + (product >> 8)) >> 8) as u8
}

fn scaled(color: [u8; 4], by: u8) -> [u8; 4] {
    if by == 255 {
        color
    } else {
        color.map(|value| multiply(value, by))
    }
}

fn over(below: &mut [u8; 4], color: [u8; 4]) {
    let rest = 255 - color[3];
    for (below, value) in below.iter_mut().zip(color) {
        *below = value.saturating_add(multiply(*below, rest));
    }
}

fn byte(value: f32) -> u8 {
    (value * 255.0 + 0.5) as u8
}

pub(crate) fn premultiplied(color: [f32; 3], alpha: f32) -> [u8; 4] {
    let [red, green, blue] = color.map(byte);
    scaled([red, green, blue, 255], byte(alpha))
}

/// What glyphs are filled with.
enum Ink<'a> {
    Nothing,
    Solid([u8; 4]),
    Gradient {
        gradient: ResolvedGradient,
        resolution: f32,
    },
    Texture {
        pixels: &'a [u8],
        width: usize,
        height: usize,
        is_premultiplied: bool,
        /// From pixels of the text to those of the texture.
        transform: Matrix,
    },
}

impl<'a> Ink<'a> {
    fn new(
        fill: &FillStyle,
        options: &Options<'a>,
        place: impl FnOnce(&Gradient) -> ResolvedGradient,
    ) -> Result<Self, UnreadableTexture> {
        let (texture, matrix) = match &fill.paint {
            Paint::Gradient(gradient) => {
                return Ok(Self::Gradient {
                    gradient: place(gradient),
                    resolution: options.resolution,
                });
            }
            Paint::Texture {
                texture, matrix, ..
            } => (texture, matrix.unwrap_or_default()),
            Paint::Pattern(pattern) => (&pattern.texture, pattern.transform),
            _ => return Ok(Self::Solid(premultiplied(fill.color, fill.alpha))),
        };
        let id = texture.source();
        let source = options.textures.get(id).ok_or(UnreadableTexture(id))?;
        let descriptor = source.descriptor();
        let is_rgba = matches!(
            descriptor.format,
            TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
        );
        let TextureContent::Pixels(levels) = source.content() else {
            return Err(UnreadableTexture(id));
        };
        let pixels = levels.first().filter(|_| is_rgba);
        let origin = options.pattern_origin;
        let mut transform = matrix;
        transform.translate(origin.x, origin.y);
        transform.scale(options.resolution, options.resolution);
        transform.invert();
        Ok(Self::Texture {
            pixels: pixels.ok_or(UnreadableTexture(id))?,
            width: descriptor.width as usize,
            height: descriptor.height as usize,
            is_premultiplied: descriptor.alpha_mode == AlphaMode::Premultiplied,
            transform,
        })
    }

    /// The premultiplied colors of pixels next to each other, the first of which is at `x`.
    fn colors(&self, x: i32, y: i32, out: &mut [[u8; 4]]) {
        let center = |x: i32| x as f32 + 0.5;
        match self {
            Self::Nothing => {}
            Self::Solid(color) => out.fill(*color),
            Self::Gradient {
                gradient,
                resolution,
            } => {
                let y = center(y) / resolution;
                if let GradientKind::Linear { start, end } = gradient.kind
                    && start.x == end.x
                {
                    let position = gradient.position(x as f32, y);
                    out.fill(gradient.color(position));
                    return;
                }
                for (out, x) in out.iter_mut().zip(x..) {
                    let position = gradient.position(center(x) / resolution, y);
                    *out = gradient.color(position);
                }
            }
            Self::Texture {
                pixels,
                width,
                height,
                is_premultiplied,
                transform,
            } => {
                let texel = |x: i32, y: i32| {
                    let x = x.rem_euclid(*width as i32) as usize;
                    let y = y.rem_euclid(*height as i32) as usize;
                    let at = (y * width + x) * 4;
                    let texel = pixels.get(at..at + 4).unwrap_or(&[0; 4]);
                    let color = [texel[0], texel[1], texel[2], texel[3]];
                    if *is_premultiplied {
                        color
                    } else {
                        scaled([color[0], color[1], color[2], 255], color[3])
                    }
                };
                for (out, x) in out.iter_mut().zip(x..) {
                    let at = transform.apply(Point::new(center(x), center(y)));
                    if !(at.x.is_finite() && at.y.is_finite()) {
                        continue;
                    }
                    let (x, part_x) = split(at.x - 0.5);
                    let (y, part_y) = split(at.y - 0.5);
                    if part_x == 0.0 && part_y == 0.0 {
                        *out = texel(x, y);
                        continue;
                    }
                    let (right, below) = (x.wrapping_add(1), y.wrapping_add(1));
                    let corners = [
                        texel(x, y),
                        texel(right, y),
                        texel(x, below),
                        texel(right, below),
                    ];
                    *out = std::array::from_fn(|channel| {
                        let [a, b, c, d] = corners.map(|corner| f32::from(corner[channel]));
                        let (top, bottom) = (a + (b - a) * part_x, c + (d - c) * part_x);
                        (top + (bottom - top) * part_y + 0.5) as u8
                    });
                }
            }
        }
    }
}

impl ResolvedGradient {
    /// Where a point is between the first and the last color, which can be outside of 0 to 1. NaN if it has no color.
    fn position(&self, x: f32, y: f32) -> f32 {
        match self.kind {
            GradientKind::Linear { start, end } => {
                let (dx, dy) = (end.x - start.x, end.y - start.y);
                ((x - start.x) * dx + (y - start.y) * dy) / (dx * dx + dy * dy)
            }
            GradientKind::Radial {
                center,
                inner_radius,
                outer_center,
                outer_radius,
                ..
            } => {
                // The largest circle between both that the point is on. Solves |p - t * d| = r0 + t * dr.
                let (px, py) = (x - center.x, y - center.y);
                let (dx, dy) = (outer_center.x - center.x, outer_center.y - center.y);
                let dr = outer_radius - inner_radius;
                let a = dx * dx + dy * dy - dr * dr;
                let b = px * dx + py * dy + inner_radius * dr;
                let c = px * px + py * py - inner_radius * inner_radius;
                let candidates = if a.abs() < 1e-6 {
                    [c / (2.0 * b); 2]
                } else {
                    let root = (b * b - a * c).sqrt();
                    let (first, second) = ((b + root) / a, (b - root) / a);
                    [first.max(second), first.min(second)]
                };
                let is_possible = |t: &f32| inner_radius + t * dr >= 0.0;
                candidates.into_iter().find(is_possible).unwrap_or(f32::NAN)
            }
        }
    }

    fn color(&self, position: f32) -> [u8; 4] {
        if position.is_nan() {
            return [0; 4];
        }
        let next = self.stops.partition_point(|stop| stop.offset <= position);
        let (before, after) = (
            next.checked_sub(1).and_then(|last| self.stops.get(last)),
            self.stops.get(next),
        );
        let color = match (before, after) {
            (Some(before), Some(after)) => {
                let part = (position - before.offset) / (after.offset - before.offset);
                std::array::from_fn(|channel| {
                    let (from, to) = (before.color[channel], after.color[channel]);
                    from + (to - from) * part
                })
            }
            (Some(stop), None) | (None, Some(stop)) => stop.color,
            (None, None) => [0.0; 4],
        };
        premultiplied([color[0], color[1], color[2]], color[3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rpixi_core::interface::ColorStop;

    fn stop(offset: f32, red: f32) -> ColorStop {
        let color = [red, 0.0, 0.0, 1.0];
        ColorStop { offset, color }
    }

    #[test]
    fn products_are_rounded() {
        for a in 0..=255_u8 {
            for b in 0..=255_u8 {
                let exact = f64::from(a) * f64::from(b) / 255.0;
                assert_eq!(f64::from(multiply(a, b)), exact.round(), "{a} and {b}");
            }
        }
    }

    #[test]
    fn gradients_start_and_end_where_they_should() {
        let gradient = ResolvedGradient {
            kind: GradientKind::Linear {
                start: Point::new(10.0, 0.0),
                end: Point::new(20.0, 0.0),
            },
            stops: vec![
                stop(0.0, 0.0),
                stop(0.5, 1.0),
                stop(0.5, 0.2),
                stop(1.0, 0.2),
            ],
        };
        let red = |x| gradient.color(gradient.position(x, 3.0))[0];
        assert_eq!([red(0.0), red(12.5), red(14.99)], [0, 128, 254]);
        assert_eq!([red(15.0), red(18.0), red(99.0)], [51; 3]);

        let radial = ResolvedGradient {
            kind: GradientKind::Radial {
                center: Point::new(5.0, 5.0),
                inner_radius: 1.0,
                outer_center: Point::new(5.0, 5.0),
                outer_radius: 3.0,
                scale: 1.0,
                rotation: 0.0,
            },
            stops: vec![stop(0.0, 0.0), stop(1.0, 1.0)],
        };
        let red = |x| radial.color(radial.position(x, 5.0))[0];
        assert_eq!(
            [red(5.0), red(6.0), red(7.0), red(8.0), red(2.5)],
            [0, 0, 128, 255, 191]
        );
        // Without a stop there is no color, and no crash for a gradient without a length either.
        let nothing = ResolvedGradient {
            kind: GradientKind::Linear {
                start: Point::ZERO,
                end: Point::ZERO,
            },
            stops: Vec::new(),
        };
        assert_eq!(nothing.color(nothing.position(1.0, 1.0)), [0; 4]);
    }

    #[test]
    fn offsets_have_whole_and_other_pixels() {
        assert_eq!(split(2.0), (2, 0.0));
        assert_eq!(split(-0.25), (-1, 0.75));
        assert_eq!(split(2.999_999), (3, 0.0));
        assert_eq!(inside(-3, 5, 10), 3..5);
        assert_eq!(inside(8, 5, 10), 0..2);
        assert!(inside(20, 5, 10).is_empty() && inside(-9, 5, 10).is_empty());
    }
}
