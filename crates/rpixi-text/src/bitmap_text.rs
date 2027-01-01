// Ported from PixiJS v8.24.0: src/scene/text-bitmap/BitmapText.ts, src/scene/text-bitmap/AbstractBitmapTextPipe.ts and
// src/scene/text/AbstractText.ts
//! Text whose letters come from a bitmap font.

use std::error::Error;
use std::fmt::{Display, Write};

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    EmitContext, FillStyle, PrepareContext, RemoveContext, Structure, TextureLayout, UpdateContext,
    ValidateContext, View,
};
use rpixi_core::math::{GroupD8, Point};
use rpixi_core::shapes::Rectangle;

use crate::TextError;
use crate::bitmap_layout::BitmapTextLayout;
use crate::bitmap_library::{BitmapFontId, BitmapFontLibrary, InstalledBitmapFont};
#[cfg(feature = "text")]
use crate::font::FontLibrary;
use crate::mesh::{Glyph, GlyphMesh};
use crate::style::TextStyle;

/// Draws text with a bitmap font, which is the quickest kind of text to change.
///
/// The font is the one under the name of `font_family` in the [`BitmapFontLibrary`]: from a file, or installed there. If
/// there is none, one is made from the vector font of that family, which needs the feature `text`. Texts that only differ
/// in size or color share it, unless they have a stroke or shadow. Its letters are drawn at 100 pixels on pages of 512 ×
/// 512, which have room for about 16 Chinese characters and take 1.4 MB each. For many different characters, install a font
/// with the size that the text needs, or with a larger `page_size`.
///
/// The resolution is that of the font. Only `padding` moves the text, as in PixiJS; nothing is cut off.
#[derive(Debug, Default)]
pub struct BitmapText {
    text: String,
    style: TextStyle,
    anchor: Point,
    layout: BitmapTextLayout,
    font: Option<BitmapFontId>,
    /// The box of the text.
    area: Rectangle,
    mesh: GlyphMesh,
    /// What the mesh was made for. `None` if the layout is a new one.
    drawn: Option<Look>,
    pages: Vec<Option<TextureLayout>>,
}

/// What the vertices depend on besides the layout and the pages.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    font: Option<BitmapFontId>,
    origin: Point,
    color: [f32; 4],
    /// For the shader of distance fields.
    distance: Option<f32>,
}

impl BitmapText {
    /// Begin with [`BitmapText::default_style`] for white text.
    pub fn new(text: impl Display, style: TextStyle) -> Self {
        let mut new = Self {
            style,
            ..Self::default()
        };
        new.set_text(text);
        new
    }

    /// A white [`TextStyle`], which PixiJS uses for bitmap texts without a fill. Other texts are black.
    pub fn default_style() -> TextStyle {
        TextStyle {
            fill: FillStyle::default(),
            ..TextStyle::default()
        }
    }

    /// The point of the box that lies at the position of the node, from 0 to 1.
    pub const fn with_anchor(mut self, anchor: Point) -> Self {
        self.anchor = anchor;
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

    /// The lines and glyphs, as of the last frame or the last time that someone asked for the bounds.
    pub const fn layout(&self) -> &BitmapTextLayout {
        &self.layout
    }

    /// The font of `layout`.
    pub const fn font(&self) -> Option<BitmapFontId> {
        self.font
    }

    /// The font for the style. If it is a dynamic one, it gets the characters of the text.
    #[cfg(feature = "text")]
    fn find_font(
        &self,
        ctx: &mut PrepareContext<'_>,
    ) -> Result<Option<BitmapFontId>, Box<dyn Error>> {
        let mut library = ctx.resources().get_mut::<BitmapFontLibrary>()?;
        let installed = library.find_family(&self.style.font_family);
        let is_complete = installed
            .and_then(|id| library.get(id))
            .is_some_and(|font| !font.is_dynamic());
        let id = if is_complete {
            installed
        } else {
            let mut fonts = ctx.resources().get_mut::<FontLibrary>()?;
            let id = match installed {
                Some(id) => id,
                None => library.font_for(&self.style, self.font, &mut fonts)?,
            };
            let images = library.ensure_characters(id, &self.text, &mut fonts, ctx.textures())?;
            ctx.counters().glyph_rasterizations += images;
            Some(id)
        };
        if self.font != id {
            if let Some(new) = id {
                library.retain(new);
            }
            if let Some(old) = self.font {
                library.release(old);
            }
        }
        Ok(id)
    }

    #[cfg(not(feature = "text"))]
    fn find_font(
        &self,
        ctx: &mut PrepareContext<'_>,
    ) -> Result<Option<BitmapFontId>, Box<dyn Error>> {
        let library = ctx.resources().get::<BitmapFontLibrary>()?;
        Ok(library.find_family(&self.style.font_family))
    }

    fn lay_out(&mut self, ctx: &mut PrepareContext<'_>) -> Result<(), Box<dyn Error>> {
        let id = self.find_font(ctx)?;
        if self.font != id {
            self.font = id;
            self.drawn = None;
        }
        let library = ctx.resources().get::<BitmapFontLibrary>()?;
        let Some(font) = id.and_then(|id| library.get(id)) else {
            let family = self.style.font_family.join(",");
            return Err(TextError::UnknownBitmapFont(family).into());
        };
        if self.layout.update(font.face(), &self.text, &self.style) {
            self.drawn = None;
        }
        Ok(())
    }
}

impl View for BitmapText {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        if let Err(error) = self.lay_out(ctx) {
            self.layout = BitmapTextLayout::default();
            self.drawn = None;
            ctx.report(error);
        }
        self.area = self.layout.bounds(&self.style, self.anchor);
    }

    fn bounds(&self) -> Bounds {
        let Rectangle { x, y, .. } = self.area;
        Bounds::new(x, y, self.area.right(), self.area.bottom())
    }

    /// As in PixiJS, this leaves out the offset of the base line, which moves the bounds if the anchor is not at the top.
    fn contains_point(&self, point: Point) -> bool {
        let Rectangle { width, height, .. } = self.area;
        let (x, y) = (
            point.x + width * self.anchor.x,
            point.y + height * self.anchor.y,
        );
        (0.0..=width).contains(&x) && (0.0..=height).contains(&y)
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let library = match ctx.resources().get::<BitmapFontLibrary>() {
            Ok(library) => library,
            Err(error) => {
                ctx.report(error);
                return Structure::Unchanged;
            }
        };
        let font = self.font.and_then(|id| library.get(id));
        let metrics = font.map(|font| font.face().metrics());
        let is_tintable = metrics.is_none_or(|metrics| metrics.is_tintable);
        let [red, green, blue] = self.style.fill.color;
        let look = Look {
            font: self.font,
            origin: self.layout.origin(&self.style, self.anchor),
            // As upstream, the alpha of the fill does not count.
            color: if is_tintable {
                [red, green, blue, 1.0]
            } else {
                [1.0; 4]
            },
            distance: font
                .filter(|font| font.face().metrics().distance_field.is_some())
                .map(|font| font.face().screen_distance(self.style.font_size, 1.0)),
        };
        let pages = font.map_or(&[][..], InstalledBitmapFont::pages);
        let mut is_known = self.drawn == Some(look) && self.pages.len() == pages.len();
        self.pages.resize(pages.len(), None);
        for (known, page) in self.pages.iter_mut().zip(pages) {
            let layout = ctx.textures().layout(page);
            is_known &= *known == layout;
            *known = layout;
        }
        if is_known {
            return Structure::Unchanged;
        }
        self.drawn = Some(look);

        let has_one_color = font.is_some_and(InstalledBitmapFont::has_one_color);
        let (layout, layouts) = (&self.layout, &self.pages);
        let textures = &*ctx.textures();
        let glyphs = font.into_iter().flat_map(|font| {
            let draws = layout.draws(font.face()).enumerate();
            draws.filter_map(|(index, draw)| {
                let (page, frame) = font.image_of(draw.glyph)?;
                let scale = layout.scale;
                let packed = layouts[*page].as_ref()?;
                let texture = &font.pages()[*page];
                let rotate = texture.frame().rotate;
                let uvs = match rotate {
                    GroupD8::E | GroupD8::S | GroupD8::W | GroupD8::N => {
                        part(packed, rotate, frame)
                    }
                    // PixiJS applies all other orientations to each glyph individually.
                    _ => {
                        let glyph = InstalledBitmapFont::glyph_on(texture, &packed.frame, frame);
                        textures.layout(&glyph)?.uvs
                    }
                };
                Some(Glyph {
                    // Shadows, strokes and colors of letters can cover a part of the one before.
                    layer: if has_one_color { 0 } else { index as u32 },
                    texture: texture.source(),
                    rect: Rectangle::new(
                        look.origin.x + draw.x * scale,
                        look.origin.y + draw.y * scale,
                        frame.width * scale,
                        frame.height * scale,
                    ),
                    uvs,
                    color: look.color,
                })
            })
        });
        self.mesh.set(look.distance, glyphs)
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        self.mesh.emit(ctx);
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        self.mesh.update(ctx);
    }

    fn removed(&mut self, ctx: &mut RemoveContext<'_>) {
        let font = self.font.take();
        self.drawn = None;
        #[cfg(feature = "text")]
        if let (Some(font), Ok(mut library)) = (font, ctx.resources.get_mut::<BitmapFontLibrary>())
        {
            library.release(font);
        }
        #[cfg(not(feature = "text"))]
        let _ = (font, ctx);
    }

    fn default_label(&self) -> Option<&'static str> {
        Some("BitmapText")
    }
}

/// Texture coordinates of a part of a page.
fn part(page: &TextureLayout, rotate: GroupD8, frame: &Rectangle) -> [[f32; 2]; 4] {
    let [start, right, _, down] = page.uvs;
    let along = |to: [f32; 2], length: f32| {
        if length > 0.0 {
            [(to[0] - start[0]) / length, (to[1] - start[1]) / length]
        } else {
            [0.0; 2]
        }
    };
    // As in PixiJS BitmapFont.ts, glyphs are relative to the packed frame. The
    // transparent margins of the original page never enter its texture coordinates.
    let (width, height) = if rotate.is_vertical() {
        (page.frame.height, page.frame.width)
    } else {
        (page.frame.width, page.frame.height)
    };
    let (right, down) = (along(right, width), along(down, height));
    let at = |x: f32, y: f32| {
        [
            start[0] + right[0] * x + down[0] * y,
            start[1] + right[1] * x + down[1] * y,
        ]
    };
    [
        at(frame.left(), frame.top()),
        at(frame.right(), frame.top()),
        at(frame.right(), frame.bottom()),
        at(frame.left(), frame.bottom()),
    ]
}
