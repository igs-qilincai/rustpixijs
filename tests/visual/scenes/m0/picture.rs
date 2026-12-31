//! What the scenes of M0 show, in plain numbers.
//!
//! `tests/m0.rs` computes the expected pictures from the same numbers without using rpixi. That is what
//! makes the reference pictures of this milestone trustworthy, although rpixi drew them.

use rpixi_core::color::Color;
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;
use rpixi_render::batch::Sprite;
use rpixi_render::wgpu::FilterMode;

use crate::engine::SceneError;
use crate::rpixi::{Image, RpixiStage};

pub struct Picture {
    pub images: Vec<Pixels>,
    /// In drawing order.
    pub quads: Vec<Quad>,
    /// How many batches the quads need when each may use 16 images.
    pub draw_calls: usize,
}

/// A square image with straight alpha.
#[derive(Clone)]
pub struct Pixels {
    pub size: u32,
    pub rgba: Vec<[u8; 4]>,
    /// Whether colors between the centers of its pixels are interpolated.
    pub smooth: bool,
}

/// A part of an image, drawn around `center`.
#[derive(Debug, Clone)]
pub struct Quad {
    pub image: usize,
    /// Left, top, width and height in pixels of the image.
    pub frame: [f32; 4],
    pub center: [f32; 2],
    /// Negative values mirror.
    pub scale: [f32; 2],
    /// Clockwise, in radians.
    pub rotation: f32,
    pub tint: [u8; 3],
    pub alpha: f32,
}

impl Pixels {
    pub fn new(size: u32, smooth: bool, color: impl Fn(u32, u32) -> [u8; 4]) -> Self {
        let positions = (0..size).flat_map(|y| (0..size).map(move |x| (x, y)));
        Self {
            size,
            rgba: positions.map(|(x, y)| color(x, y)).collect(),
            smooth,
        }
    }

    /// 4 x 4 pixels with a color of their own for every index below 40, half of them smooth.
    pub fn numbered(index: usize) -> Self {
        let color = hue(index as f32 * 9.0);
        let gray = 50 + index as u8 * 5;
        Self::new(4, index % 2 == 1, |x, y| {
            if x < 2 || y == 0 {
                color
            } else {
                [gray, gray, gray, 255]
            }
        })
    }

    /// The whole image in its natural size.
    pub fn quad(&self, image: usize, center: [f32; 2]) -> Quad {
        let size = self.size as f32;
        Quad {
            image,
            frame: [0.0, 0.0, size, size],
            center,
            scale: [1.0; 2],
            rotation: 0.0,
            tint: [255; 3],
            alpha: 1.0,
        }
    }
}

/// The pure color at an angle of the color wheel.
fn hue(degrees: f32) -> [u8; 4] {
    let channel = |shift: f32| {
        let distance = ((degrees + shift) % 360.0 - 180.0).abs();
        ((distance / 60.0 - 1.0).clamp(0.0, 1.0) * 255.0).round() as u8
    };
    [channel(0.0), channel(240.0), channel(120.0), 255]
}

impl Picture {
    pub fn draw(self, stage: &mut RpixiStage) -> Result<(), SceneError> {
        let sprites: Vec<_> = self.quads.iter().map(|quad| self.sprite(quad)).collect();
        for sprite in sprites {
            stage.sprite(sprite?);
        }
        for pixels in self.images {
            stage.image(Image {
                width: pixels.size,
                height: pixels.size,
                rgba: pixels.rgba.into_flattened(),
                filter: if pixels.smooth {
                    FilterMode::Linear
                } else {
                    FilterMode::Nearest
                },
            });
        }
        stage.expect_draw_calls(self.draw_calls);
        Ok(())
    }

    fn sprite(&self, quad: &Quad) -> Result<Sprite, SceneError> {
        let size = self.images[quad.image].size as f32;
        let [left, top, width, height] = quad.frame;
        let point = |[x, y]: [f32; 2]| Point::new(x, y);
        let mut transform = Matrix::IDENTITY;
        transform.set_transform(
            point(quad.center),
            Point::new(width / 2.0, height / 2.0),
            point(quad.scale),
            quad.rotation,
            Point::new(0.0, 0.0),
        );
        Ok(Sprite {
            texture: quad.image,
            frame: Rectangle::new(left / size, top / size, width / size, height / size),
            size: Point::new(width, height),
            transform,
            tint: Color::new(quad.tint).map_err(|error| SceneError::Engine(error.to_string()))?,
            alpha: quad.alpha,
        })
    }
}
