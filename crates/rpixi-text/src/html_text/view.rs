// Based on PixiJS v8.24.0 src/scene/text-html/HTMLText.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::fmt::Display;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    EmitContext, PrepareContext, RemoveContext, SamplerStyle, Structure, UpdateContext,
    ValidateContext, View,
};
use rpixi_core::math::Point;

use crate::layout::TextLayout;
use crate::style::TextStyle;
use crate::text::Text;

thread_local! {
    static MIPMAPS: Cell<bool> = const { Cell::new(false) };
}

/// Whether new HTML texts generate mipmaps on this thread. Initially false.
pub fn default_auto_generate_mipmaps() -> bool {
    MIPMAPS.get()
}

/// Sets the default for future HTML texts on this thread.
pub fn set_default_auto_generate_mipmaps(enabled: bool) {
    MIPMAPS.set(enabled);
}

/// A view that paints the [supported markup](crate::html_text) with the fonts of the
/// scene into a single picture. The source is parsed during layout.
#[derive(Debug)]
pub struct HtmlText(Text);

impl HtmlText {
    pub fn new(markup: impl Display, style: TextStyle) -> Self {
        Self(Text::new(markup, style)).with_auto_generate_mipmaps(default_auto_generate_mipmaps())
    }

    pub const fn with_anchor(mut self, anchor: Point) -> Self {
        self.set_anchor(anchor);
        self
    }

    pub const fn with_resolution(mut self, resolution: f32) -> Self {
        self.set_resolution(Some(resolution));
        self
    }

    pub const fn with_auto_generate_mipmaps(mut self, enabled: bool) -> Self {
        self.set_auto_generate_mipmaps(enabled);
        self
    }

    /// The original markup, including its tags.
    pub fn text(&self) -> &str {
        self.0.text()
    }

    pub fn set_text(&mut self, markup: impl Display) {
        self.0.set_text(markup);
    }

    pub const fn style(&self) -> &TextStyle {
        self.0.style()
    }

    pub const fn style_mut(&mut self) -> &mut TextStyle {
        self.0.style_mut()
    }

    pub fn set_style(&mut self, style: TextStyle) {
        self.0.set_style(style);
    }

    pub const fn anchor(&self) -> Point {
        self.0.anchor()
    }

    pub const fn set_anchor(&mut self, anchor: Point) {
        self.0.set_anchor(anchor);
    }

    pub const fn resolution(&self) -> Option<f32> {
        self.0.resolution()
    }

    /// `None` selects the resolution of the renderer.
    pub const fn set_resolution(&mut self, resolution: Option<f32>) {
        self.0.set_resolution(resolution);
    }

    pub const fn auto_generate_mipmaps(&self) -> bool {
        self.0.auto_generate_mipmaps()
    }

    pub const fn set_auto_generate_mipmaps(&mut self, enabled: bool) {
        self.0.set_auto_generate_mipmaps(enabled);
    }

    pub const fn texture_style(&self) -> &SamplerStyle {
        self.0.texture_style()
    }

    pub const fn set_texture_style(&mut self, style: SamplerStyle) {
        self.0.set_texture_style(style);
    }

    /// The visible text, lines and styles from the last measurement or frame.
    pub const fn layout(&self) -> &TextLayout {
        self.0.layout()
    }
}

impl View for HtmlText {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.0.prepare_source(ctx, true);
    }

    fn bounds(&self) -> Bounds {
        self.0.bounds()
    }

    fn contains_point(&self, point: Point) -> bool {
        self.0.contains_point(point)
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        self.0.validate(ctx)
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        self.0.emit(ctx);
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        self.0.update(ctx);
    }

    fn removed(&mut self, ctx: &mut RemoveContext<'_>) {
        self.0.removed(ctx);
    }

    fn default_label(&self) -> Option<&'static str> {
        Some("HTMLText")
    }
}
