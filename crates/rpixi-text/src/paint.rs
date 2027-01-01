// Ported from PixiJS v8.24.0: src/scene/text/canvas/CanvasTextGenerator.ts (the order of drawing) and
// src/scene/text/canvas/utils/getCanvasFillStyle.ts
//! What a renderer needs to draw a [`TextLayout`]: the images of its glyphs in order, whether they have to be drawn into
//! a texture first, and where gradients are.

use rpixi_core::interface::{ColorStop, Gradient, GradientKind, Paint, TextureSpace};
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;

use crate::font::{BANDS, FontLibrary, GlyphProfile};
use crate::layout::{PositionedGlyph, TextLayout, TextLine, TextSpan};
use crate::raster::{GlyphImage, GlyphKey};
use crate::style::{DropShadow, TextStyle, finite, letter_size, non_negative};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlyphPart {
    Stroke,
    Fill,
}

/// One image to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphDraw<'a> {
    /// What the image is found by in an atlas. [`rasterize`](crate::raster::rasterize) makes it.
    pub key: GlyphKey,
    /// Glyph origin in physical pixels, relative to the top left corner of the text. Padding is not included.
    pub x: i32,
    pub y: i32,
    pub part: GlyphPart,
    /// Belongs to the shadow, which is drawn in one color. `x` and `y` include its offset, because the glyphs of shadows
    /// stand on whole pixels as well.
    pub is_shadow: bool,
    /// What [`TextLayout::resolve_gradient`] needs.
    pub line: &'a TextLine,
    pub span: &'a TextSpan,
    pub style: &'a TextStyle,
}

/// Whether the glyphs can be drawn one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Compositing {
    /// No pixel is covered twice.
    #[default]
    Direct,
    /// Parts of the text cover each other. It needs a texture if its alpha is below 1 or its blend mode is not normal.
    WhenBlended,
    /// Gradients, textures, filters, and blurred or transparent shadows always need a texture.
    Always,
}

/// A gradient in the coordinates of the text.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedGradient {
    pub kind: GradientKind,
    /// Sorted as Canvas 2D needs them. All are opaque, because PixiJS ignores the alpha of the stops and of the fill.
    pub stops: Vec<ColorStop>,
}

impl TextLayout {
    /// Every image in the order it has to be drawn: all shadows, then line by line strokes and fills. Glyphs without an
    /// image are among them, except for spaces.
    pub fn draws(&self, resolution: f32) -> impl Iterator<Item = GlyphDraw<'_>> {
        let has_shadow = self.styles().any(|style| style.drop_shadow.is_some());
        let passes = if has_shadow {
            &[true, false][..]
        } else {
            &[false]
        };
        let parts = passes.iter().flat_map(move |is_shadow| {
            self.lines.iter().flat_map(move |line| {
                [GlyphPart::Stroke, GlyphPart::Fill].map(|part| (*is_shadow, line, part))
            })
        });
        parts.flat_map(move |(is_shadow, line, part)| {
            let spans = self.spans[line.spans.clone()].iter();
            let styled = spans.filter_map(|span| Some((span, self.style(span)?)));
            let drawn = styled.filter(move |(_, style)| {
                (!is_shadow || style.drop_shadow.is_some())
                    && (part == GlyphPart::Fill || style.stroke_width() > 0.0)
            });
            drawn.flat_map(move |(span, style)| {
                let stroke = style.stroke.as_ref().filter(|_| part == GlyphPart::Stroke);
                let shadow = style.drop_shadow.as_ref().filter(|_| is_shadow);
                let offset = shadow.map_or(Point::ZERO, DropShadow::offset);
                let glyphs = self.glyphs[span.glyphs.clone()].iter();
                glyphs
                    .filter(|glyph| !self.is_space(glyph))
                    .map(move |glyph| {
                        let size = style.font_size;
                        let (key, x, y) = GlyphKey::new(glyph, offset, size, resolution, stroke);
                        GlyphDraw {
                            key,
                            x,
                            y,
                            part,
                            is_shadow,
                            line,
                            span,
                            style,
                        }
                    })
            })
        })
    }

    fn is_space(&self, glyph: &PositionedGlyph) -> bool {
        self.text.get(glyph.cluster.clone()) == Some(" ")
    }

    /// Whether the text has to be drawn into a texture of its own before it is shown.
    pub fn compositing(&self, fonts: &mut FontLibrary) -> Compositing {
        let mut result = Compositing::Direct;
        let filters = self.base_style().and_then(|style| style.filters.as_ref());
        if filters.is_some_and(|filters| !filters.is_empty()) {
            return Compositing::Always;
        }
        for style in self.styles() {
            let stroke = style.stroke.as_ref().filter(|_| style.stroke_width() > 0.0);
            let is_solid = |paint: &Paint| matches!(paint, Paint::Solid);
            let shadow = style.drop_shadow.as_ref();
            if !is_solid(&style.fill.paint)
                || stroke.is_some_and(|stroke| !is_solid(&stroke.fill.paint))
                || shadow.is_some_and(|shadow| shadow.blur > 0.0 || shadow.alpha < 1.0)
            {
                return Compositing::Always;
            }
            if stroke.is_some() || shadow.is_some() {
                result = Compositing::WhenBlended;
            }
        }
        if result == Compositing::Direct && self.has_overlaps(fonts) {
            result = Compositing::WhenBlended;
        }
        result
    }

    /// Whether the fills of two glyphs may cover each other. Compares their extents in horizontal bands.
    fn has_overlaps(&self, fonts: &mut FontLibrary) -> bool {
        // Bottom of what is above the current line.
        let mut above = f32::NEG_INFINITY;
        for line in &self.lines {
            let (mut top, mut bottom) = (f32::INFINITY, f32::NEG_INFINITY);
            let mut previous: Option<(GlyphProfile, f32, f32, f32)> = None;
            let mut right = f32::NEG_INFINITY;
            for span in &self.spans[line.spans.clone()] {
                let size = self
                    .style(span)
                    .map_or(0.0, |style| letter_size(style.font_size));
                for glyph in &self.glyphs[span.glyphs.clone()] {
                    let Some(profile) = fonts.profile(glyph) else {
                        continue;
                    };
                    let size = size * glyph.scale;
                    top = top.min(glyph.y - profile.top * size);
                    bottom = bottom.max(glyph.y - profile.bottom * size);
                    let left = glyph.x + profile.left * size;
                    if left < right {
                        let separate =
                            previous
                                .as_ref()
                                .is_some_and(|(before, x, y, before_size)| {
                                    // Only the last glyph is known in detail.
                                    let end = x + before.right * before_size;
                                    let comparable =
                                        *y == glyph.y && *before_size == size && end >= right;
                                    comparable && before.is_left_of(&profile, (glyph.x - x) / size)
                                });
                        if !separate {
                            return true;
                        }
                    }
                    right = right.max(glyph.x + profile.right * size);
                    previous = Some((profile, glyph.x, glyph.y, size));
                }
            }
            if top < above {
                return true;
            }
            above = above.max(bottom);
        }
        false
    }

    /// The box of everything that is drawn, in units of the text, for `TextStyle::trim`. `image_of` returns the image of
    /// a key, or at least its position and size. Shadows are blurred by up to 1.5 times their `blur`.
    pub fn drawn_bounds(
        &self,
        resolution: f32,
        mut image_of: impl FnMut(&GlyphKey) -> Option<ImageBox>,
    ) -> Option<Rectangle> {
        if !(resolution.is_finite() && resolution > 0.0) {
            return None;
        }
        let mut bounds: Option<[f32; 4]> = None;
        for draw in self.draws(resolution) {
            let Some(image) = image_of(&draw.key) else {
                continue;
            };
            let shadow = draw.style.drop_shadow.as_ref().filter(|_| draw.is_shadow);
            let spread = shadow.map_or(0.0, |shadow| {
                (non_negative(shadow.blur) * 1.5 * resolution).ceil()
            });
            let left = draw.x as f32 + image.left as f32;
            let top = draw.y as f32 + image.top as f32;
            let (right, bottom) = (left + image.width as f32, top + image.height as f32);
            let [x0, y0, x1, y1] = bounds.unwrap_or([left, top, right, bottom]);
            bounds = Some([
                x0.min(left - spread),
                y0.min(top - spread),
                x1.max(right + spread),
                y1.max(bottom + spread),
            ]);
        }
        bounds.map(|[x0, y0, x1, y1]| {
            let size = |from: f32, to: f32| (to - from) / resolution;
            Rectangle::new(x0 / resolution, y0 / resolution, size(x0, x1), size(y0, y1))
        })
    }

    /// Where a gradient of the fill or stroke of `span` is, and its colors.
    ///
    /// In local space, a gradient spans the box of the text with its padding, or of the span if the text has tags. If it
    /// is nearly vertical, it starts again on every line.
    pub fn resolve_gradient(
        &self,
        line: &TextLine,
        span: &TextSpan,
        part: GlyphPart,
        gradient: &Gradient,
    ) -> ResolvedGradient {
        let padding = self.base_style().map_or(0.0, TextStyle::total_padding);
        self.gradient_with(padding, line, span, part, gradient)
    }

    pub(crate) fn gradient_with(
        &self,
        padding: f32,
        line: &TextLine,
        span: &TextSpan,
        part: GlyphPart,
        gradient: &Gradient,
    ) -> ResolvedGradient {
        let mut space = padding * 2.0;
        let mut offset = Point::new(-padding, -padding);
        let (mut width, mut height) = (self.width, self.height);
        let (mut line_height, mut rows) = (self.line_height, self.lines.len());
        if self.is_tagged {
            offset = Point::new(span.x - padding, line.top - padding);
            (width, height, line_height, rows) = (span.width, span.height, span.height, 1);
        } else {
            if part == GlyphPart::Stroke {
                space += self.style(span).map_or(0.0, TextStyle::stroke_width) / 2.0;
            }
            if let Some(area) = self.base_style().and_then(|style| style.gradient_area) {
                offset.x += finite(area.offset.x);
                offset.y += finite(area.offset.y);
                if let Some(size) = area.size {
                    (width, height) = size;
                    line_height = height;
                }
            }
        }

        let is_local = gradient.options().space == TextureSpace::Local;
        let (width, height) = if is_local {
            (width + space, height + space)
        } else {
            (1.0, 1.0)
        };
        let place =
            |point: Point| Point::new(point.x * width + offset.x, point.y * height + offset.y);
        let mut repeats = false;
        let kind = match *gradient.kind() {
            GradientKind::Linear { start, end } => {
                repeats = is_local && (end.x - start.x).abs() < ((end.y - start.y) * 0.1).abs();
                GradientKind::Linear {
                    start: place(start),
                    end: place(end),
                }
            }
            GradientKind::Radial {
                center,
                inner_radius,
                outer_center,
                outer_radius,
                scale,
                rotation,
            } => GradientKind::Radial {
                center: place(center),
                inner_radius: inner_radius * width,
                outer_center: place(outer_center),
                outer_radius: outer_radius * width,
                scale,
                rotation,
            },
        };

        if !(repeats && height > 0.0) {
            return ResolvedGradient::new(gradient, kind);
        }
        let rows = (0..rows).flat_map(|row| {
            let start = (row as f32 * line_height + space / 2.0) / height;
            gradient.stops().iter().map(move |stop| {
                let offset = (start + stop.offset * line_height / height).clamp(0.0, 1.0);
                ((offset * 100_000.0).floor() / 100_000.0, stop)
            })
        });
        ResolvedGradient::with_stops(kind, rows)
    }
}

impl ResolvedGradient {
    pub(crate) fn new(gradient: &Gradient, kind: GradientKind) -> Self {
        let stops = gradient.stops().iter();
        Self::with_stops(kind, stops.map(|stop| (stop.offset.clamp(0.0, 1.0), stop)))
    }

    fn with_stops<'a>(
        mut kind: GradientKind,
        stops: impl Iterator<Item = (f32, &'a ColorStop)>,
    ) -> Self {
        // Canvas gradients have neither, and upstream ignores them.
        if let GradientKind::Radial {
            scale, rotation, ..
        } = &mut kind
        {
            (*scale, *rotation) = (1.0, 0.0);
        }
        let opaque = |(offset, stop): (f32, &ColorStop)| ColorStop {
            offset,
            color: [stop.color[0], stop.color[1], stop.color[2], 1.0],
        };
        let mut stops: Vec<ColorStop> = stops.map(opaque).collect();
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        Self { kind, stops }
    }
}

/// Position of an image relative to the glyph origin, and its size, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageBox {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

impl From<&GlyphImage> for ImageBox {
    fn from(image: &GlyphImage) -> Self {
        Self {
            left: image.left,
            top: image.top,
            width: image.width,
            height: image.height,
        }
    }
}

impl GlyphProfile {
    /// Whether no part of this glyph reaches into `other`, which is `distance` further to the right.
    fn is_left_of(&self, other: &Self, distance: f32) -> bool {
        (0..BANDS).all(|band| self.bands[band].1 <= other.bands[band].0 + distance)
    }
}
