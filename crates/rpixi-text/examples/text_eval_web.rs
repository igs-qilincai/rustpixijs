//! Web half of the evaluation, driven by `eval/web.mjs`.
#![cfg(target_arch = "wasm32")]

#[path = "../eval/cases.rs"]
mod cases;

use rpixi_text::font::FontLibrary;
use rpixi_text::layout::{layout_text, measure_advance};
use rpixi_text::raster::rasterize;
use rpixi_text::style::{LineBreak, LineJoin, StrokeStyle, TextStyle};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Default)]
pub struct Engine {
    fonts: FontLibrary,
}

/// `performance.now()`
fn clock() -> impl Fn() -> f64 {
    let performance = js_sys::Reflect::get(&js_sys::global(), &"performance".into()).unwrap();
    let now = js_sys::Reflect::get(&performance, &"now".into()).unwrap();
    let now: js_sys::Function = now.unchecked_into();
    move || now.call0(&performance).unwrap().as_f64().unwrap()
}

fn style(family: &str, size: f32) -> TextStyle {
    TextStyle {
        font_family: family.split(',').map(str::to_owned).collect(),
        font_size: size,
        ..TextStyle::default()
    }
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn font_files() -> Vec<String> {
        cases::FONT_FILES.map(str::to_owned).to_vec()
    }

    pub fn add_font(&mut self, data: Vec<u8>) {
        cases::add_font(&mut self.fonts, data);
    }

    pub fn report(&mut self) -> String {
        cases::report(&mut self.fonts)
    }

    pub fn bench(&mut self) -> String {
        cases::bench(&mut self.fonts, clock())
    }

    pub fn bench_font(data: &[u8]) -> String {
        cases::bench_font(data, clock())
    }

    /// Advance width, line width, ascent and descent of one line.
    pub fn measure(&mut self, text: &str, family: &str, size: f32) -> Vec<f32> {
        let style = style(family, size);
        let advance = measure_advance(&mut self.fonts, text, &style).unwrap();
        let layout = layout_text(&mut self.fonts, text, &style).unwrap();
        let metrics = layout.font_metrics;
        vec![advance, layout.width, metrics.ascent, metrics.descent]
    }

    pub fn wrap(
        &mut self,
        text: &str,
        family: &str,
        size: f32,
        width: f32,
        break_words: bool,
        unicode: bool,
    ) -> Vec<String> {
        let style = TextStyle {
            word_wrap: true,
            word_wrap_width: width,
            break_words,
            line_break: if unicode {
                LineBreak::Unicode
            } else {
                LineBreak::Pixi
            },
            ..style(family, size)
        };
        let layout = layout_text(&mut self.fonts, text, &style).unwrap();
        // Widths only matter where more than one character fits.
        assert!(
            width < size || layout.glyphs.iter().all(|glyph| glyph.glyph_id != 0),
            "{text}"
        );
        let line_text = |line| layout.line_text(line).to_owned();
        layout.lines.iter().map(line_text).collect()
    }

    /// Coverage of one line drawn into a `width` by `height` image with its baseline at `y`. A
    /// `stroke_width` above zero draws the outline instead of the fill.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        text: &str,
        family: &str,
        size: f32,
        stroke_width: f32,
        width: usize,
        height: usize,
        x: f32,
        y: f32,
    ) -> Vec<u8> {
        let layout = layout_text(&mut self.fonts, text, &style(family, size)).unwrap();
        let stroke = (stroke_width > 0.0).then_some(StrokeStyle {
            width: stroke_width,
            join: LineJoin::Round,
            ..StrokeStyle::default()
        });
        let mut canvas = vec![0u8; width * height];
        for mut glyph in layout.glyphs {
            glyph.x += x;
            glyph.y += y - layout.lines[0].baseline;
            let (key, left, top) = glyph.raster(size, 1.0, stroke.as_ref());
            let Some(image) = rasterize(&mut self.fonts, &key) else {
                continue;
            };
            for row in 0..image.height as usize {
                for column in 0..image.width as usize {
                    let target_x = (left + image.left) as usize + column;
                    let target_y = (top + image.top) as usize + row;
                    if target_x < width && target_y < height {
                        let source = image.data[row * image.width as usize + column];
                        let target = &mut canvas[target_y * width + target_x];
                        let rest = u32::from(*target) * (255 - u32::from(source));
                        *target = source + ((rest + 127) / 255) as u8;
                    }
                }
            }
        }
        canvas
    }
}
