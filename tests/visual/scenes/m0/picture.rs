//! What the scenes of M0 show, in plain numbers.
//!
//! `tests/m0.rs` computes the expected pictures from the same numbers without using rpixi. That is what
//! makes the reference pictures of this milestone trustworthy, although rpixi drew them.

use rpixi_core::interface::{
    SamplerStyle, ScaleMode, Texture, TextureDescriptor, TextureFrame, TextureId, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;

use crate::engine::SceneError;
use crate::rpixi::RpixiStage;

pub struct Picture {
    pub images: Vec<Pixels>,
    /// In drawing order.
    pub quads: Vec<Quad>,
    /// How many batches the quads need when each may use 16 images.
    pub draw_calls: u32,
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
        let textures = self.images.into_iter().map(|image| image.upload(stage));
        let textures = textures.collect::<Result<Vec<_>, _>>()?;
        for quad in &self.quads {
            quad.draw(stage, textures[quad.image])?;
        }
        stage.expect_draw_calls(self.draw_calls);
        Ok(())
    }
}

impl Pixels {
    fn upload(self, stage: &mut RpixiStage) -> Result<TextureId, SceneError> {
        let filter = if self.smooth {
            ScaleMode::Linear
        } else {
            ScaleMode::Nearest
        };
        let descriptor = TextureDescriptor {
            style: SamplerStyle::new(WrapMode::ClampToEdge, filter),
            ..TextureDescriptor::new(self.size, self.size)
        };
        let pixels = self.rgba.into_flattened();
        Ok(stage.scene().textures.create(descriptor, pixels)?)
    }
}

impl Quad {
    fn draw(&self, stage: &mut RpixiStage, image: TextureId) -> Result<(), SceneError> {
        let [left, top, width, height] = self.frame;
        let frame = TextureFrame {
            frame: Some(Rectangle::new(left, top, width, height)),
            ..TextureFrame::default()
        };
        let mut sprite = Sprite::new(Texture::new(image, frame));
        sprite.set_anchor(Point::new(0.5, 0.5));
        let sprite = stage.add(sprite)?;
        let scene = stage.scene();
        scene.set_position(sprite, self.center)?;
        scene.set_scale(sprite, self.scale)?;
        scene.set_rotation(sprite, self.rotation)?;
        scene.set_tint(sprite, self.tint)?;
        scene.set_alpha(sprite, self.alpha)?;
        Ok(())
    }
}
