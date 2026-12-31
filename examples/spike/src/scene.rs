//! Scenes drawn by every backend. All textures are generated, so there are no assets to load.

use std::f32::consts::PI;

use rpixi_core::color::Color;
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;
use rpixi_render::batch::{DrawStats, Sprite};
use rpixi_render::extract::Pixels;
use rpixi_render::gpu::Gpu;
use rpixi_render::texture::{Texture, TextureError};
use rpixi_render::wgpu::FilterMode::{self, Linear, Nearest};

pub const NAMES: [&str; 4] = ["sprites", "half-pixel", "textures-16", "textures-17"];

pub struct Image {
    width: u32,
    height: u32,
    data: Vec<u8>,
    filter: FilterMode,
}

impl Image {
    fn new(size: u32, filter: FilterMode, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Self {
        Self {
            width: size,
            height: size,
            data: (0..size)
                .flat_map(|y| (0..size).map(move |x| (x, y)))
                .flat_map(|(x, y)| pixel(x, y))
                .collect(),
            filter,
        }
    }
}

pub struct Scene {
    pub width: u32,
    pub height: u32,
    pub clear: Color,
    pub images: Vec<Image>,
    pub sprites: Vec<Sprite>,
    pub draw_calls: usize,
}

impl Scene {
    pub fn by_name(name: &str) -> Option<Self> {
        match name {
            "sprites" => Some(sprites()),
            "half-pixel" => Some(half_pixel()),
            "textures-16" => Some(texture_grid(16)),
            "textures-17" => Some(texture_grid(17)),
            _ => None,
        }
    }

    pub fn upload(&self, gpu: &Gpu) -> Result<Vec<Texture>, TextureError> {
        self.images
            .iter()
            .map(|image| {
                Texture::from_rgba8(gpu, image.width, image.height, &image.data, image.filter)
            })
            .collect()
    }

    /// Compares a rendering with what can be computed without a GPU, and lists the differences.
    pub fn verify(&self, stats: DrawStats, pixels: &Pixels) -> Vec<String> {
        let mut problems = Vec::new();
        if stats.draw_calls != self.draw_calls {
            problems.push(format!(
                "{} draw calls instead of {}",
                stats.draw_calls, self.draw_calls
            ));
        }
        let opaque = |pixel: &&[u8; 4]| pixel[3] == 255;
        if pixels.data.as_chunks::<4>().0.iter().filter(opaque).count() < 1000 {
            problems.push("the picture is almost empty".to_owned());
        }
        if self.images.len() >= 16 {
            self.verify_grid(pixels, &mut problems);
        }
        problems
    }

    /// Checks each cell where nearest and linear filtering differ, which proves that every texture is
    /// read through its own sampler.
    fn verify_grid(&self, pixels: &Pixels, problems: &mut Vec<String>) {
        for (index, image) in self.images.iter().enumerate() {
            let (cell_x, cell_y) = grid_cell(index);
            let (x, y) = (cell_x + 12, cell_y + 8);
            let offset = (y * pixels.width + x) as usize * 4;
            let actual = &pixels.data[offset..offset + 4];
            // The center of pixel 12 is at 12.5 / 32 * 2 texels, 0.28125 past the center of texel 0.
            let weight = if image.filter == Linear { 0.28125 } else { 0.0 };
            let expected = |channel: usize| {
                f32::from(image.data[channel]) * (1.0 - weight)
                    + f32::from(image.data[channel + 4]) * weight
            };
            if (0..4).any(|channel| (f32::from(actual[channel]) - expected(channel)).abs() > 2.0) {
                problems.push(format!(
                    "texture {index}: {actual:?} instead of {:?}",
                    [0, 1, 2, 3].map(expected)
                ));
            }
        }
    }
}

struct Placement {
    texture: usize,
    size: f32,
    position: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    tint: [u8; 3],
    alpha: f32,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            texture: 0,
            size: 32.0,
            position: [0.0; 2],
            scale: [1.0; 2],
            rotation: 0.0,
            tint: [255; 3],
            alpha: 1.0,
        }
    }
}

impl Placement {
    /// Positions the center of the sprite.
    fn centered(self) -> Sprite {
        let [x, y] = self.position;
        let mut transform = Matrix::IDENTITY;
        transform.set_transform(
            Point::new(x, y),
            Point::new(self.size / 2.0, self.size / 2.0),
            Point::new(self.scale[0], self.scale[1]),
            self.rotation,
            Point::new(0.0, 0.0),
        );
        Sprite {
            texture: self.texture,
            frame: Rectangle::new(0.0, 0.0, 1.0, 1.0),
            size: Point::new(self.size, self.size),
            transform,
            tint: rgb(self.tint),
            alpha: self.alpha,
        }
    }
}

fn rgb(channels: [u8; 3]) -> Color {
    // Three bytes are always a valid color.
    Color::new(channels).unwrap_or_default()
}

fn transparent() -> Color {
    let mut color = rgb([0; 3]);
    color.set_alpha(0.0);
    color
}

/// Rotation, scale, flip, tint, alpha, blending and atlas frames, half on a transparent background.
fn sprites() -> Scene {
    let images = vec![
        Image::new(1, Nearest, |_, _| [38, 50, 56, 255]),
        Image::new(32, Linear, |x, y| [(x * 8) as u8, (y * 8) as u8, 160, 255]),
        // A disc that fades out towards its edge.
        Image::new(32, Linear, |x, y| {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let alpha = 1.0 - (dx * dx + dy * dy).sqrt() / 15.5;
            [255, 240, 200, (alpha.max(0.0) * 255.0) as u8]
        }),
        Image::new(8, Nearest, |x, y| {
            if (x + y) % 2 == 0 {
                [255, 255, 255, 255]
            } else {
                [200, 40, 40, 255]
            }
        }),
    ];
    let mut sprites = vec![
        Placement {
            size: 1.0,
            position: [80.0, 128.0],
            scale: [160.0, 256.0],
            ..Default::default()
        },
        Placement {
            texture: 1,
            position: [32.0, 32.0],
            ..Default::default()
        },
        Placement {
            texture: 1,
            position: [100.0, 60.0],
            scale: [2.0, 2.0],
            rotation: PI / 6.0,
            ..Default::default()
        },
        Placement {
            texture: 1,
            position: [180.0, 60.0],
            scale: [-1.7, 1.2],
            rotation: -PI / 4.0,
            tint: [255, 128, 64],
            ..Default::default()
        },
        Placement {
            texture: 3,
            size: 8.0,
            position: [60.0, 130.0],
            scale: [7.3, 7.3],
            rotation: 0.3,
            ..Default::default()
        },
        Placement {
            texture: 2,
            position: [80.0, 150.0],
            scale: [3.0, 2.0],
            tint: [120, 220, 255],
            ..Default::default()
        },
        Placement {
            texture: 2,
            position: [170.0, 150.0],
            scale: [3.0, 3.0],
            alpha: 0.7,
            ..Default::default()
        },
        Placement {
            texture: 1,
            position: [190.0, 170.0],
            scale: [1.5, 1.5],
            rotation: 1.0,
            alpha: 0.5,
            ..Default::default()
        },
        Placement {
            texture: 3,
            size: 8.0,
            position: [215.0, 215.0],
            scale: [5.0, 5.0],
            rotation: -0.4,
            tint: [80, 255, 120],
            alpha: 0.35,
        },
    ]
    .into_iter()
    .map(Placement::centered)
    .collect::<Vec<_>>();
    let mut framed = Placement {
        texture: 1,
        position: [60.0, 215.0],
        scale: [1.8, 1.8],
        rotation: 0.1,
        ..Default::default()
    }
    .centered();
    framed.frame = Rectangle::new(0.25, 0.5, 0.5, 0.25);
    sprites.push(framed);
    Scene {
        width: 256,
        height: 256,
        clear: transparent(),
        images,
        sprites,
        draw_calls: 1,
    }
}

/// Edges that run exactly through pixel centers. Which side owns those pixels is up to the
/// rasterization rules of the backend.
fn half_pixel() -> Scene {
    let sprites = (0..12)
        .map(|i| {
            Placement {
                size: 10.0,
                position: [11.5 + (i % 4) as f32 * 16.0, 11.5 + (i / 4) as f32 * 16.0],
                rotation: if i < 4 {
                    0.0
                } else {
                    PI / 4.0 * (i % 4) as f32
                },
                tint: [255, 60 + i * 16, 0],
                alpha: if i < 8 { 1.0 } else { 0.5 },
                ..Default::default()
            }
            .centered()
        })
        .collect();
    Scene {
        width: 72,
        height: 56,
        clear: rgb([0, 0, 64]),
        images: vec![Image::new(4, Nearest, |_, _| [255; 4])],
        sprites,
        draw_calls: 1,
    }
}

const GRID_COLUMNS: usize = 5;
const CELL: u32 = 32;

fn grid_cell(index: usize) -> (u32, u32) {
    (
        (index % GRID_COLUMNS) as u32 * CELL,
        (index / GRID_COLUMNS) as u32 * CELL,
    )
}

/// One cell per texture. The textures have distinct colors and alternate between the two filters.
fn texture_grid(count: usize) -> Scene {
    let images = (0..count)
        .map(|i| {
            let color = [
                (i * 15) as u8,
                255 - (i * 11) as u8,
                (i % 4 * 80) as u8,
                255,
            ];
            let filter = if i % 2 == 0 { Nearest } else { Linear };
            Image::new(2, filter, |x, _| if x == 0 { color } else { [255; 4] })
        })
        .collect();
    let half = CELL as f32 / 2.0;
    let sprites = (0..count)
        .map(|i| {
            let (x, y) = grid_cell(i);
            Placement {
                texture: i,
                size: CELL as f32,
                position: [x as f32 + half, y as f32 + half],
                ..Default::default()
            }
            .centered()
        })
        .collect();
    Scene {
        width: 160,
        height: 128,
        clear: transparent(),
        images,
        sprites,
        draw_calls: count.div_ceil(16),
    }
}
