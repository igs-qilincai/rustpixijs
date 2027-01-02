// Ported from PixiJS v8.24.0: src/scene/text/Text.ts, src/scene/text/AbstractText.ts and
// src/scene/text/utils/updateTextBounds.ts
//! Text in fonts that are loaded at run time.

use std::error::Error;
use std::fmt::{Display, Write};

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, EmitContext, PrepareContext, RemoveContext, SamplerStyle, Structure, TextureLibrary,
    UpdateContext, ValidateContext, View,
};
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;

use crate::atlas::{BORDER, Filters, GlyphAtlas, IdleImage, ImageId, PictureStyle, Placed};
use crate::font::FontLibrary;
use crate::layout::TextLayout;
use crate::mesh::{Glyph, GlyphMesh};
use crate::paint::{Compositing, GlyphDraw, GlyphPart, ImageBox};
use crate::picture::{Options, Target, UnreadableTexture, is_together};
use crate::raster::{GlyphContent, MAX_GLYPH_SIZE};
use crate::style::{StyleChange, TextStyle, finite};

/// The largest picture of a text, in pixels. Larger ones are drawn with a lower resolution.
const MAX_SIDE: f32 = 8192.0;
const MAX_PIXELS: f32 = 4096.0 * 4096.0;

/// Moves texts by less than a GPU can show, but by more than the rounding errors of the shaders. In the middle between two
/// pixels, letters that are drawn with `round_pixels` would go in different directions otherwise.
const NUDGE: f32 = 1.0 / 1024.0;

/// Draws text with the fonts of the [`FontLibrary`], and lays it out as PixiJS does.
///
/// Glyphs come from the [`GlyphAtlas`], so that texts are drawn together with each other and with sprites. Only where that
/// would look different, the text is painted into a picture first: with gradients, textures and blurred shadows, and if
/// parts of a transparent text cover each other.
///
/// Changing the text, the style or the anchor costs nothing until the next frame, and then only as much as it has to.
#[derive(Debug, Default)]
pub struct Text {
    text: String,
    style: TextStyle,
    anchor: Point,
    resolution: Option<f32>,
    clip_to_canvas: bool,
    /// For the picture, which it always has if this is not the default.
    picture_style: PictureStyle,
    layout: TextLayout,
    compositing: Compositing,
    /// The box of the text.
    area: Rectangle,
    /// What the picture has around the box.
    padding: f32,
    mesh: GlyphMesh,
    /// What the mesh shows. The text counts as a user of each.
    images: Vec<ImageId>,
    old_images: Vec<ImageId>,
    /// What the mesh was made for. `None` if the layout or the style is a new one.
    drawn: Option<Look>,
    /// The picture, if the text has one.
    painted: Option<Painted>,
    /// Set while `painted` is not shown.
    idle: Option<IdleImage>,
}

/// A picture, which can be shown as long as the layout and the style are the same.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Painted {
    /// The resolution of the glyphs that it was made for, and that it has, which is lower if it would be too large.
    wanted: f32,
    resolution: f32,
    style: PictureStyle,
    ink: Rectangle,
}

/// What the vertices depend on besides the layout.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    atlas: u64,
    resolution: f32,
    anchor: Point,
    clip_to_canvas: bool,
    /// `None` if there is no picture.
    picture: Option<PictureStyle>,
}

impl Text {
    pub fn new(text: impl Display, style: TextStyle) -> Self {
        let mut new = Self {
            style,
            ..Self::default()
        };
        new.set_text(text);
        new
    }

    /// The point of the box that lies at the position of the node, from 0 to 1.
    pub const fn with_anchor(mut self, anchor: Point) -> Self {
        self.anchor = anchor;
        self
    }

    /// See [`Text::set_resolution`].
    pub const fn with_resolution(mut self, resolution: f32) -> Self {
        self.resolution = Some(resolution);
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Takes anything that can be shown, such as a string or a number.
    pub fn set_text(&mut self, text: impl Display) {
        self.text.clear();
        // Only fails if the value itself says so.
        _ = write!(self.text, "{text}");
    }

    pub const fn style(&self) -> &TextStyle {
        &self.style
    }

    pub const fn style_mut(&mut self) -> &mut TextStyle {
        &mut self.style
    }

    pub fn set_style(&mut self, style: TextStyle) {
        self.style = style;
    }

    pub const fn anchor(&self) -> Point {
        self.anchor
    }

    /// The point of the box that lies at the position of the node, from 0 to 1.
    pub const fn set_anchor(&mut self, anchor: Point) {
        self.anchor = anchor;
    }

    pub const fn resolution(&self) -> Option<f32> {
        self.resolution
    }

    /// How many pixels the letters have for each unit. `None`, the default, is the resolution of the renderer. A higher one
    /// keeps texts sharp that are enlarged.
    pub const fn set_resolution(&mut self, resolution: Option<f32>) {
        self.resolution = resolution;
    }

    /// Whether the visible part is limited to the canvas of PixiJS. Off by default.
    pub const fn clip_to_canvas(&self) -> bool {
        self.clip_to_canvas
    }

    /// Clip the drawn quads to the measured text canvas, including its padding.
    /// The layout, hit area and anchor stay the same. With `trim`, the full ink
    /// still determines placement. Clipping also applies to a finished picture.
    pub const fn set_clip_to_canvas(&mut self, clip: bool) {
        self.clip_to_canvas = clip;
    }

    pub const fn auto_generate_mipmaps(&self) -> bool {
        self.picture_style.has_mipmaps
    }

    /// Makes texts smoother that are drawn much smaller. The text then has a texture of its own.
    pub const fn set_auto_generate_mipmaps(&mut self, has_mipmaps: bool) {
        self.picture_style.has_mipmaps = has_mipmaps;
    }

    pub const fn texture_style(&self) -> &SamplerStyle {
        &self.picture_style.sampler
    }

    /// How the pixels of the text are filtered. Unless this is the default, the text has a texture of its own.
    pub const fn set_texture_style(&mut self, style: SamplerStyle) {
        self.picture_style.sampler = style;
    }

    /// The lines and glyphs, as of the last frame or the last time that someone asked for the bounds.
    pub const fn layout(&self) -> &TextLayout {
        &self.layout
    }

    fn lay_out(&mut self, ctx: &mut PrepareContext<'_>, html: bool) -> Result<(), Box<dyn Error>> {
        let mut fonts = ctx.resources().get_mut::<FontLibrary>()?;
        let change = if html {
            self.layout
                .update_html(&mut fonts, &self.text, &self.style)?
        } else {
            self.layout.update(&mut fonts, &self.text, &self.style)?
        };
        if change != StyleChange::None {
            self.drawn = None;
            self.compositing = if html {
                Compositing::Always
            } else {
                self.layout.compositing(&mut fonts)
            };
        }
        let mut size = (self.layout.width, self.layout.height);
        if self.style.trim {
            let mut atlas = ctx.resources().get_mut::<GlyphAtlas>()?;
            let ink = drawn_bounds(&self.layout, 1.0, &mut atlas, &mut fonts);
            size = ink.map_or((0.0, 0.0), |ink| (ink.width, ink.height));
            ctx.counters().glyph_rasterizations += atlas.take_rasterized();
        }
        let (width, height) = size;
        self.area = Rectangle::new(
            -self.anchor.x * width,
            -self.anchor.y * height,
            width,
            height,
        );
        Ok(())
    }

    /// Upper left corner of the layout and optional canvas, relative to the node.
    fn placement(&self, resolution: f32, ink: Option<Rectangle>) -> (Point, Option<Rectangle>) {
        // Nothing can go apart in a text that always is a picture, and some are drawn without smoothing.
        let is_picture = self.compositing == Compositing::Always
            || self.picture_style != PictureStyle::default();
        let nudge = if is_picture { 0.0 } else { NUDGE };
        // CanvasTextGenerator rounds up first in logical units and then in pixels.
        let padding = self.padding;
        let size = |length: f32| {
            let units = (length.max(1.0) + 2.0 * padding).ceil();
            (units * resolution).ceil() / resolution
        };
        let origin = if let Some(ink) = ink {
            Point::new(
                nudge - self.anchor.x * ink.width - ink.x,
                nudge - self.anchor.y * ink.height - ink.y,
            )
        } else {
            Point::new(
                nudge - self.anchor.x * (size(self.layout.width) - 2.0 * padding),
                nudge - self.anchor.y * (size(self.layout.height) - 2.0 * padding),
            )
        };
        let clip = self.clip_to_canvas.then(|| {
            Rectangle::new(
                origin.x - padding,
                origin.y - padding,
                size(self.layout.width),
                size(self.layout.height),
            )
        });
        (origin, clip)
    }

    fn draw(&mut self, ctx: &mut ValidateContext<'_>) -> Result<Structure, Box<dyn Error>> {
        let resolution = self.resolution.unwrap_or_else(|| ctx.resolution());
        let resolution = if finite(resolution) > 0.0 {
            self.sharpest(resolution)
        } else {
            1.0
        };
        let mut atlas = ctx.resources().get_mut::<GlyphAtlas>()?;
        let is_unchanged = self.drawn.is_some();
        if !is_unchanged {
            self.padding = self.style.padding_with(atlas.filter_padding());
            let mut fonts = ctx.resources().get_mut::<FontLibrary>()?;
            let mut brush = Brush {
                atlas: &mut atlas,
                fonts: &mut fonts,
                textures: ctx.textures(),
            };
            if self.has_colored_shadows(resolution, &mut brush) {
                self.compositing = Compositing::Always;
            }
        }
        let has_picture = self.picture_style != PictureStyle::default()
            || match self.compositing {
                Compositing::Direct => false,
                Compositing::WhenBlended => ctx.alpha() < 1.0 || ctx.blend() != BlendMode::Normal,
                Compositing::Always => true,
            };
        let look = Look {
            atlas: rpixi_core::interface::SharedResource::version(&*atlas),
            resolution,
            anchor: self.anchor,
            clip_to_canvas: self.clip_to_canvas,
            picture: has_picture.then_some(self.picture_style),
        };
        if self.drawn == Some(look) {
            return Ok(Structure::Unchanged);
        }

        let mut fonts = ctx.resources().get_mut::<FontLibrary>()?;
        std::mem::swap(&mut self.images, &mut self.old_images);
        let old = self.take_picture(&mut atlas);
        let can_stay = |painted: &Painted| {
            is_unchanged && painted.wanted == resolution && painted.style == self.picture_style
        };
        let painted = self.painted.take().filter(can_stay);
        let mut brush = Brush {
            atlas: &mut atlas,
            fonts: &mut fonts,
            textures: ctx.textures(),
        };
        let (structure, error) = match (old, painted) {
            (Some(id), Some(painted)) if has_picture => {
                (self.show_picture(id, painted, brush.atlas), None)
            }
            _ if has_picture => self.paint(resolution, old, &mut brush),
            (Some(id), Some(painted)) => {
                // It may be needed again as soon as the alpha changes, so the same text is not painted twice.
                (self.painted, self.idle) = (Some(painted), brush.atlas.keep(id));
                (self.draw_glyphs(resolution, &mut brush), None)
            }
            _ => {
                self.old_images.extend(old);
                (self.draw_glyphs(resolution, &mut brush), None)
            }
        };
        for id in self.old_images.drain(..) {
            atlas.release(id);
        }
        ctx.counters().glyph_rasterizations += atlas.take_rasterized();
        self.drawn = Some(look);
        if let Some(error) = error {
            ctx.report(error);
        }
        Ok(structure)
    }

    /// The picture that was made last, with the text as its user, whether it was shown or not.
    fn take_picture(&mut self, atlas: &mut GlyphAtlas) -> Option<ImageId> {
        if let Some(idle) = self.idle.take() {
            return atlas.take_back(idle);
        }
        let shown = self.old_images.iter().position(|id| atlas.is_picture(*id));
        shown.map(|index| self.old_images.swap_remove(index))
    }

    /// The resolution, or a lower one if the glyphs would be too large.
    fn sharpest(&self, resolution: f32) -> f32 {
        let sizes = self.layout.styles().map(|style| finite(style.font_size));
        let largest = sizes.fold(1.0, f32::max);
        // Some letters are wider than the font size.
        resolution.min(MAX_GLYPH_SIZE as f32 / 1.5 / largest)
    }

    /// The atlas can show any letter in one color, except for those with colors of their own.
    fn has_colored_shadows(&self, resolution: f32, brush: &mut Brush<'_>) -> bool {
        let is_colored = |style: &TextStyle| {
            let shadow = style.drop_shadow.as_ref();
            shadow.is_some_and(|shadow| shadow.color != [0.0; 3])
        };
        if !self.layout.styles().any(is_colored) {
            return false;
        }
        for draw in self.layout.draws(resolution) {
            if draw.is_shadow && is_colored(draw.style) {
                let Some(id) = brush.glyph(&draw) else {
                    continue;
                };
                brush.atlas.release(id);
                if brush.atlas.get(id).0.content == GlyphContent::Color {
                    return true;
                }
            }
        }
        false
    }

    fn draw_glyphs(&mut self, resolution: f32, brush: &mut Brush<'_>) -> Structure {
        let ink = self
            .style
            .trim
            .then(|| brush.drawn_bounds(&self.layout, resolution));
        let (origin, clip) = self.placement(resolution, ink.flatten());
        let images = &mut self.images;
        let mut layer = 0;
        let mut last: Option<GlyphDraw<'_>> = None;
        let glyphs = self.layout.draws(resolution).filter_map(|draw| {
            let id = brush.glyph(&draw)?;
            images.push(id);
            let (image, texture, uvs) = brush.atlas.get(id);
            if last.is_some_and(|last| !is_together(&last, &draw)) {
                layer += 1;
            }
            last = Some(draw);

            let style = draw.style;
            let shadow = style.drop_shadow.as_ref().filter(|_| draw.is_shadow);
            let (color, alpha) = match (shadow, draw.part, &style.stroke) {
                (Some(shadow), ..) => (shadow.color, shadow.alpha),
                (_, GlyphPart::Stroke, Some(stroke)) => (stroke.fill.color, stroke.fill.alpha),
                _ => (style.fill.color, style.fill.alpha),
            };
            let [red, green, blue] = match image.content {
                GlyphContent::Color if !draw.is_shadow => [1.0; 3],
                _ => color,
            };
            let place = |pixels: i32| pixels as f32 / resolution;
            let glyph = Glyph {
                layer,
                texture,
                rect: Rectangle::new(
                    place(draw.x.saturating_add(image.left)) + origin.x,
                    place(draw.y.saturating_add(image.top)) + origin.y,
                    image.width as f32 / resolution,
                    image.height as f32 / resolution,
                ),
                uvs,
                color: [red, green, blue, alpha.clamp(0.0, 1.0)],
            };
            clipped(glyph, clip)
        });
        self.mesh.set(None, glyphs)
    }

    /// Makes the picture, if possible in the place of the `old` one. Colors that cannot be painted are an error, but the
    /// rest of the text is there.
    fn paint(
        &mut self,
        wanted: f32,
        old: Option<ImageId>,
        brush: &mut Brush<'_>,
    ) -> (Structure, Option<UnreadableTexture>) {
        let filters = self.style.filters.as_ref();
        let filters = filters.filter(|filters| filters.iter().any(|filter| filter.enabled));
        let covered = |ink: Rectangle| match filters {
            Some(_) => self.canvas(ink),
            None => ink,
        };
        let Some((ink, resolution)) = brush.fitting_bounds(&self.layout, wanted, covered) else {
            self.old_images.extend(old);
            return (self.mesh.set(None, []), None);
        };
        let area = covered(ink);
        // Filters see where the picture ends.
        let border = if filters.is_some() { 0 } else { BORDER as i32 };
        let before = |value: f32| (value * resolution + 1e-3).floor() as i32 - border;
        let after = |value: f32| (value * resolution - 1e-3).ceil() as i32 + border;
        let (left, top) = (before(area.left()), before(area.top()));
        let (width, height) = (
            (after(area.right()) - left) as u32,
            (after(area.bottom()) - top) as u32,
        );
        let padding = self.padding;
        let layout = &self.layout;
        let Brush {
            atlas,
            fonts,
            textures,
        } = brush;
        let mut painter = std::mem::take(&mut atlas.painter);
        let mut pixels = std::mem::take(&mut atlas.pixels);
        pixels.clear();
        pixels.resize(width as usize * height as usize * 4, 0);
        let mut target = Target {
            pixels: &mut pixels,
            width: width as usize,
            height: height as usize,
            left,
            top,
        };
        let result = painter.paint(
            &mut target,
            layout.draws(resolution),
            &Options {
                resolution,
                pattern_origin: Point::new(-padding, -padding),
                textures,
            },
            |key| atlas.image(key, fonts),
            |draw, gradient| {
                layout.gradient_with(padding, draw.line, draw.span, draw.part, gradient)
            },
        );
        crate::html_text::lines::paint(layout, resolution, &mut target);
        let placed = Placed {
            left,
            top,
            width,
            height,
            content: GlyphContent::Color,
        };
        let style = self.picture_style;
        let id = match filters {
            Some(filters) => {
                let filters = Filters {
                    filters,
                    resolution,
                    style,
                };
                atlas.filtered_picture(&pixels, placed, &filters, old, textures)
            }
            None => atlas.picture(&pixels, placed, style, old, textures),
        };
        (atlas.painter, atlas.pixels) = (painter, pixels);
        let Some(id) = id else {
            return (self.mesh.set(None, []), result.err());
        };
        let painted = Painted {
            wanted,
            resolution,
            style,
            ink,
        };
        (self.show_picture(id, painted, atlas), result.err())
    }

    /// What a picture with filters covers: the canvas of PixiJS, and what is drawn beyond it.
    fn canvas(&self, ink: Rectangle) -> Rectangle {
        if self.style.trim {
            let padding = finite(self.style.padding).max(0.0);
            return Rectangle::new(
                ink.x - padding,
                ink.y - padding,
                ink.width + padding * 2.0,
                ink.height + padding * 2.0,
            );
        }
        let (start, size) = (-self.padding, |length: f32| {
            (length.max(1.0) + self.padding * 2.0).ceil()
        });
        let (left, top) = (ink.left().min(start), ink.top().min(start));
        let right = ink.right().max(start + size(self.layout.width));
        let bottom = ink.bottom().max(start + size(self.layout.height));
        Rectangle::new(left, top, right - left, bottom - top)
    }

    fn show_picture(&mut self, id: ImageId, painted: Painted, atlas: &GlyphAtlas) -> Structure {
        self.images.push(id);
        self.painted = Some(painted);
        let Painted {
            resolution, ink, ..
        } = painted;
        let (origin, clip) = self.placement(resolution, self.style.trim.then_some(ink));
        let (image, texture, uvs) = atlas.get(id);
        let glyph = Glyph {
            layer: 0,
            texture,
            rect: Rectangle::new(
                image.left as f32 / resolution + origin.x,
                image.top as f32 / resolution + origin.y,
                image.width as f32 / resolution,
                image.height as f32 / resolution,
            ),
            uvs,
            color: [1.0; 4],
        };
        self.mesh.set(None, clipped(glyph, clip))
    }
}

/// The atlas always supplies axis-aligned texture coordinates. Keep their
/// density when a glyph or a whole picture crosses the edge of the canvas.
fn clipped(mut glyph: Glyph, clip: Option<Rectangle>) -> Option<Glyph> {
    let Some(clip) = clip else { return Some(glyph) };
    let original = glyph.rect;
    if clip.contains_rect(&original) {
        return Some(glyph);
    }
    let rect = glyph.rect.fit(&clip);
    if rect.is_empty() {
        return None;
    }
    let [u, v] = glyph.uvs[0];
    let [end_u, end_v] = glyph.uvs[2];
    let along = |x| u + (end_u - u) * ((x - original.x) / original.width);
    let down = |y| v + (end_v - v) * ((y - original.y) / original.height);
    let (left, right) = (along(rect.left()), along(rect.right()));
    let (top, bottom) = (down(rect.top()), down(rect.bottom()));
    glyph.uvs = [[left, top], [right, top], [right, bottom], [left, bottom]];
    Some(glyph)
}

/// What it takes to draw.
struct Brush<'a> {
    atlas: &'a mut GlyphAtlas,
    fonts: &'a mut FontLibrary,
    textures: &'a mut TextureLibrary,
}

impl Brush<'_> {
    fn glyph(&mut self, draw: &GlyphDraw<'_>) -> Option<ImageId> {
        self.atlas.glyph(&draw.key, self.fonts, self.textures)
    }

    fn drawn_bounds(&mut self, layout: &TextLayout, resolution: f32) -> Option<Rectangle> {
        drawn_bounds(layout, resolution, self.atlas, self.fonts)
    }

    /// The bounds, and the resolution, which is lower if the picture would be too large. `covered` is how much of it there
    /// is for some bounds.
    fn fitting_bounds(
        &mut self,
        layout: &TextLayout,
        resolution: f32,
        covered: impl Fn(Rectangle) -> Rectangle,
    ) -> Option<(Rectangle, f32)> {
        let ink = self.drawn_bounds(layout, resolution)?;
        let area = covered(ink);
        let (width, height) = (area.width * resolution, area.height * resolution);
        let too_large = (width.max(height) / MAX_SIDE).max((width * height / MAX_PIXELS).sqrt());
        if too_large <= 1.0 {
            return Some((ink, resolution));
        }
        // Rounding can add some pixels.
        let resolution = resolution / too_large * 0.99;
        let ink = self.drawn_bounds(layout, resolution)?;
        let area = covered(ink);
        let largest = area.width.max(area.height) * resolution;
        (largest < MAX_SIDE * 1.1).then_some((ink, resolution))
    }
}

fn drawn_bounds(
    layout: &TextLayout,
    resolution: f32,
    atlas: &mut GlyphAtlas,
    fonts: &mut FontLibrary,
) -> Option<Rectangle> {
    let ink = layout.drawn_bounds(resolution, |key| {
        let image = atlas.image(key, fonts)?;
        Some(ImageBox::from(&*image))
    });
    crate::html_text::lines::bounds(layout, resolution, ink)
}

impl Text {
    pub(crate) fn prepare_source(&mut self, ctx: &mut PrepareContext<'_>, html: bool) {
        if let Err(error) = self.lay_out(ctx, html) {
            self.layout = TextLayout::default();
            self.area = Rectangle::default();
            self.compositing = Compositing::Direct;
            self.drawn = None;
            ctx.report(error);
        }
    }
}

impl View for Text {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.prepare_source(ctx, false);
    }

    fn bounds(&self) -> Bounds {
        let Rectangle { x, y, .. } = self.area;
        Bounds::new(x, y, self.area.right(), self.area.bottom())
    }

    fn contains_point(&self, point: Point) -> bool {
        let Rectangle { x, y, .. } = self.area;
        (x..=self.area.right()).contains(&point.x) && (y..=self.area.bottom()).contains(&point.y)
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        self.draw(ctx).unwrap_or_else(|error| {
            ctx.report(error);
            Structure::Unchanged
        })
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        self.mesh.emit(ctx);
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        self.mesh.update(ctx);
    }

    fn removed(&mut self, ctx: &mut RemoveContext<'_>) {
        self.drawn = None;
        if let Ok(mut atlas) = ctx.resources.get_mut::<GlyphAtlas>() {
            let idle = self.idle.take().and_then(|idle| atlas.take_back(idle));
            for id in self.images.drain(..).chain(idle) {
                atlas.release(id);
            }
        }
        self.images.clear();
        (self.painted, self.idle) = (None, None);
    }

    fn default_label(&self) -> Option<&'static str> {
        Some("Text")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_uses_the_intersection_and_can_discard_the_entire_quad() {
        let glyph = Glyph {
            layer: 0,
            texture: Default::default(),
            rect: Rectangle::new(-4.0, 3.0, 16.0, 8.0),
            uvs: [[0.0, 0.5], [0.5, 0.5], [0.5, 1.0], [0.0, 1.0]],
            color: [1.0; 4],
        };
        let canvas = Rectangle::new(0.0, 5.0, 8.0, 4.0);
        let cut = clipped(glyph, Some(canvas)).unwrap();
        assert_eq!(cut.rect, canvas);
        assert_eq!(
            cut.uvs,
            [
                [0.125, 0.625],
                [0.375, 0.625],
                [0.375, 0.875],
                [0.125, 0.875]
            ]
        );
        assert_eq!(clipped(cut, Some(canvas)), Some(cut));
        for outside in [
            Rectangle::new(-8.0, 0.0, 4.0, 20.0),
            Rectangle::new(0.0, 12.0, 1.0, 1.0),
        ] {
            assert_eq!(clipped(glyph, Some(outside)), None);
        }
    }
}
