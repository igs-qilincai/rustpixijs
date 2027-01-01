//! A scene with the fonts in `tests/fonts`, and a slow renderer without a GPU that shows its texts.

// Every test file is a crate of its own and uses another part of this.
#![allow(dead_code)]

use std::collections::HashMap;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::testing::{DrawnElement, Recording, RecordingRenderer, Step};
use rpixi_core::interface::{
    BlendMode, FrameInput, FrameReport, MaterialId, NodeId, NodeKind, RenderOptions, Renderer,
    SectionKind, TextureContent, TextureId, TextureSource, View,
};
use rpixi_core::math::Matrix;
use rpixi_core::scene::Scene;
use rpixi_text::atlas::{GlyphAtlas, UnfilteredPicture};
#[cfg(feature = "bitmap-text")]
use rpixi_text::bitmap_library::{BitmapFontId, BitmapFontInstallOptions, BitmapFontLibrary};
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::style::{FillStyle, TextStyle};

pub const SANS: &str = "Rpixi Test Sans";
pub const TC: &str = "Rpixi Test TC";

pub fn font_file(name: &str) -> Vec<u8> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
    std::fs::read(directory.join(name)).unwrap()
}

/// Latin letters, Chinese and emoji.
pub fn fonts() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in ["RpixiTestSans.ttf", "RpixiTestTC.otf", "RpixiTestEmoji.ttf"] {
        let descriptor = FontDescriptor::default();
        fonts.add(font_file(name), &descriptor).unwrap();
    }
    fonts
}

/// White letters in the test font.
pub fn style(font_size: f32) -> TextStyle {
    TextStyle {
        font_family: vec![SANS.to_owned()],
        font_size,
        fill: FillStyle::default(),
        ..TextStyle::default()
    }
}

pub struct Stage {
    pub scene: Scene,
    pub root: NodeId,
    pub renderer: RecordingRenderer,
    pub resolution: f32,
    /// What the targets of pictures with filters show. The filters themselves do nothing here.
    filtered: HashMap<TextureId, TextureSource>,
    /// The pictures with filters that the last frame has painted.
    pub unfiltered: Vec<UnfilteredPicture>,
}

impl Stage {
    pub fn new() -> Self {
        let mut scene = Scene::new();
        scene.resources.insert(fonts());
        scene.resources.insert(GlyphAtlas::new());
        #[cfg(feature = "bitmap-text")]
        scene.resources.insert(BitmapFontLibrary::new());
        let root = scene.create(NodeKind::Container);
        Self {
            scene,
            root,
            renderer: RecordingRenderer::new(),
            resolution: 1.0,
            filtered: HashMap::new(),
            unfiltered: Vec::new(),
        }
    }

    pub fn add(&mut self, view: impl View) -> NodeId {
        let node = self.scene.create_view(view);
        self.scene.add_child(self.root, node).unwrap();
        node
    }

    pub fn change<T: View>(&mut self, node: NodeId, change: impl FnOnce(&mut T)) {
        change(self.scene.view_mut(node).unwrap());
    }

    pub fn view<T: View>(&self, node: NodeId) -> &T {
        self.scene.view(node).unwrap()
    }

    /// The bounds of a node without its transform.
    pub fn bounds(&mut self, node: NodeId) -> Bounds {
        self.scene.local_bounds(node).unwrap()
    }

    /// Shows a frame.
    pub fn frame(&mut self) -> FrameReport {
        let report = self.update();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        report
    }

    /// Shows a frame that may have errors.
    pub fn update(&mut self) -> FrameReport {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: self.resolution,
            delta_ms: 16.0,
        });
        let textures = &self.scene.textures;
        let mut atlas = self.scene.resources.get_mut::<GlyphAtlas>().unwrap();
        self.unfiltered = atlas.take_unfiltered();
        for picture in &self.unfiltered {
            let painted = textures.get(picture.texture).unwrap().clone();
            self.filtered.insert(picture.target, painted);
        }
        drop(atlas);
        let mut frame = self.scene.render_frame().unwrap();
        let options = RenderOptions::default();
        self.renderer.render(&mut frame, &options).unwrap();
        report
    }

    pub fn recording(&self) -> &Recording {
        self.renderer.recording()
    }

    pub fn elements(&self) -> Vec<DrawnElement> {
        self.recording().elements().cloned().collect()
    }

    /// The last frame.
    pub fn picture(&self, width: usize, height: usize) -> Picture {
        self.picture_of(width, height, |_| true)
    }

    /// The last frame, but only the nodes that `is_shown`.
    pub fn picture_of(
        &self,
        width: usize,
        height: usize,
        is_shown: impl Fn(NodeId) -> bool,
    ) -> Picture {
        let mut picture = Picture::new(width, height);
        let mut isolated: Vec<(Picture, BlendMode)> = Vec::new();
        for step in &self.recording().steps {
            match step {
                Step::Element(element) if !is_shown(element.node) => {}
                Step::Element(element) => {
                    let target = isolated
                        .last_mut()
                        .map_or(&mut picture, |(target, _)| target);
                    target.draw(element, self);
                }
                Step::BeginSection {
                    kind: SectionKind::Isolated { blend },
                    ..
                } => isolated.push((Picture::new(width, height), *blend)),
                Step::EndSection { alpha } => {
                    let (section, _) = isolated.pop().unwrap();
                    let target = isolated
                        .last_mut()
                        .map_or(&mut picture, |(target, _)| target);
                    for (to, from) in target.pixels.iter_mut().zip(section.pixels) {
                        *to = over(*to, from.map(|value| value * alpha));
                    }
                }
                _ => {}
            }
        }
        picture
    }
}

#[cfg(feature = "bitmap-text")]
impl Stage {
    pub fn install(&mut self, options: &BitmapFontInstallOptions<'_>) -> BitmapFontId {
        let resources = &self.scene.resources;
        let mut library = resources.get_mut::<BitmapFontLibrary>().unwrap();
        let mut fonts = resources.get_mut::<FontLibrary>().unwrap();
        let result = library.install(options, &mut fonts, &mut self.scene.textures);
        result.unwrap()
    }

    pub fn bitmap_fonts(&self) -> std::cell::RefMut<'_, BitmapFontLibrary> {
        self.scene.resources.get_mut().unwrap()
    }
}

/// Premultiplied colors.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub pixels: Vec<[f32; 4]>,
}

fn over(below: [f32; 4], color: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|channel| color[channel] + below[channel] * (1.0 - color[3]))
}

impl Picture {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            pixels: vec![[0.0; 4]; width * height],
        }
    }

    pub fn at(&self, x: usize, y: usize) -> [f32; 4] {
        self.pixels[y * self.width + x]
    }

    /// The smallest box with everything that is visible: left, top, right and bottom.
    pub fn ink(&self) -> Option<[usize; 4]> {
        let mut ink: Option<[usize; 4]> = None;
        for (index, pixel) in self.pixels.iter().enumerate() {
            if pixel[3] > 0.02 {
                let (x, y) = (index % self.width, index / self.width);
                let [left, top, right, bottom] = ink.unwrap_or([x, y, x + 1, y + 1]);
                ink = Some([left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1)]);
            }
        }
        ink
    }

    /// The sum of a channel.
    pub fn sum(&self, channel: usize) -> f32 {
        self.pixels.iter().map(|pixel| pixel[channel]).sum()
    }

    /// The largest difference of a channel, from 0 to 1.
    pub fn difference(&self, other: &Self) -> f32 {
        let pairs = self
            .pixels
            .iter()
            .flatten()
            .zip(other.pixels.iter().flatten());
        pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }

    /// Draws upright rectangles with linear filtering, which is all that text consists of.
    fn draw(&mut self, element: &DrawnElement, stage: &Stage) {
        assert_eq!(element.material, MaterialId::DEFAULT);
        let (resolution, textures) = (stage.resolution, &stage.scene.textures);
        let Some(target) = element.texture.and_then(|texture| textures.get(texture)) else {
            return;
        };
        let painted = element.texture.and_then(|id| stage.filtered.get(&id));
        let source = painted.unwrap_or(target);
        let (width, height) = (source.descriptor().width, source.descriptor().height);
        // Both have the same size, except for a part of a pixel.
        let size = |source: &TextureSource, axis: usize| {
            let descriptor = source.descriptor();
            [descriptor.width, descriptor.height][axis] as f32 / descriptor.resolution
        };
        let scale = [0, 1].map(|axis| size(target, axis) / size(source, axis));
        let TextureContent::Pixels(levels) = source.content() else {
            panic!("no pixels");
        };
        let texel = |x: f32, y: f32| -> [f32; 4] {
            let x = x.clamp(0.0, width as f32 - 1.0) as usize;
            let y = y.clamp(0.0, height as f32 - 1.0) as usize;
            let at = (y * width as usize + x) * 4;
            std::array::from_fn(|channel| f32::from(levels[0][at + channel]) / 255.0)
        };
        let quads = element.positions.as_chunks::<4>().0.iter();
        let uvs = element.uvs.as_chunks::<4>().0.iter();
        let colors = element.colors.as_chunks::<4>().0.iter();
        for ((corners, uvs), colors) in quads.zip(uvs).zip(colors) {
            let [left, top] = corners[0].map(|value| value * resolution);
            let [right, bottom] = corners[2].map(|value| value * resolution);
            if left >= right || top >= bottom {
                continue;
            }
            let [red, green, blue, alpha] = colors[0];
            let color = [red * alpha, green * alpha, blue * alpha, alpha];
            let rows = self.pixels.len() / self.width;
            let covered = |from: f32, to: f32, end: usize| {
                let first = (from - 0.5).ceil().max(0.0) as usize;
                first..((to - 0.5).ceil().max(0.0) as usize).min(end)
            };
            for y in covered(top, bottom, rows) {
                for x in covered(left, right, self.width) {
                    let part_x = (x as f32 + 0.5 - left) / (right - left);
                    let part_y = (y as f32 + 0.5 - top) / (bottom - top);
                    let at = |axis: usize| {
                        let across = (uvs[1][axis] - uvs[0][axis]) * part_x;
                        let down = (uvs[3][axis] - uvs[0][axis]) * part_y;
                        (uvs[0][axis] + across + down) * scale[axis]
                    };
                    let u = at(0) * width as f32 - 0.5;
                    let v = at(1) * height as f32 - 0.5;
                    // Hides rounding errors where texels and pixels are the same.
                    let (u, v) = ((u * 4096.0).round() / 4096.0, (v * 4096.0).round() / 4096.0);
                    let (x0, y0) = (u.floor(), v.floor());
                    let corners = [
                        texel(x0, y0),
                        texel(x0 + 1.0, y0),
                        texel(x0, y0 + 1.0),
                        texel(x0 + 1.0, y0 + 1.0),
                    ];
                    let sampled: [f32; 4] = std::array::from_fn(|channel| {
                        let [a, b, c, d] = corners.map(|corner| corner[channel]);
                        let (above, below) = (a + (b - a) * (u - x0), c + (d - c) * (u - x0));
                        (above + (below - above) * (v - y0)) * color[channel]
                    });
                    let pixel = &mut self.pixels[y * self.width + x];
                    *pixel = over(*pixel, sampled);
                }
            }
        }
    }
}

pub fn moved(x: f32, y: f32) -> Matrix {
    Matrix::new(1.0, 0.0, 0.0, 1.0, x, y)
}
