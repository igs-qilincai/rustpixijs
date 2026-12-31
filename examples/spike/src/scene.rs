//! Scenes drawn by every backend. All textures are generated, so there are no assets to load.

use std::f32::consts::PI;

use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    CapturedImage, ElementDesc, ElementKey, GeometryRef, NodeState, SamplerStyle,
    ScaleMode::{self, Linear, Nearest},
    TextureDescriptor, WrapMode,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

use crate::run::Error;

pub const NAMES: [&str; 4] = ["sprites", "half-pixel", "textures-16", "textures-17"];

pub struct Image {
    width: u32,
    height: u32,
    data: Vec<u8>,
    filter: ScaleMode,
}

impl Image {
    fn new(size: u32, filter: ScaleMode, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Self {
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
    /// Straight red, green, blue and alpha.
    pub clear: [f32; 4],
    pub images: Vec<Image>,
    pub sprites: Vec<Sprite>,
    pub draw_calls: u32,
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

    /// Everything in a single render group.
    pub fn frame(&self) -> Result<FrameBuilder, Error> {
        let mut frame = FrameBuilder::new();
        let mut textures = Vec::new();
        for image in &self.images {
            let descriptor = TextureDescriptor {
                style: SamplerStyle::new(WrapMode::ClampToEdge, image.filter),
                ..TextureDescriptor::new(image.width, image.height)
            };
            textures.push(frame.textures.create(descriptor, image.data.clone())?);
        }
        let nodes: Vec<_> = self.sprites.iter().map(|_| frame.node()).collect();
        let root = frame.root();
        let problems = frame.write(root, |writer| {
            for (sprite, node) in self.sprites.iter().zip(nodes) {
                writer.begin_node(NodeState {
                    transform: sprite.transform,
                    tint: sprite.tint,
                    alpha: sprite.alpha,
                    ..node
                });
                let [x, y, right, bottom] = sprite.uvs;
                let geometry = GeometryRef::Quad {
                    rect: Rectangle::new(0.0, 0.0, sprite.size, sprite.size),
                    uvs: [[x, y], [right, y], [right, bottom], [x, bottom]],
                };
                writer.element(&ElementDesc {
                    texture: textures.get(sprite.texture).copied(),
                    ..ElementDesc::new(ElementKey(0), geometry)
                })?;
            }
            Ok(())
        });
        if problems.is_empty() {
            Ok(frame)
        } else {
            Err(format!("{problems:?}").into())
        }
    }

    /// Compares a rendering with what can be computed without a GPU, and lists the differences.
    pub fn verify(&self, draw_calls: u32, picture: &CapturedImage) -> Vec<String> {
        let mut problems = Vec::new();
        if draw_calls != self.draw_calls {
            problems.push(format!(
                "{draw_calls} draw calls instead of {}",
                self.draw_calls
            ));
        }
        let opaque = |pixel: &&[u8; 4]| pixel[3] == 255;
        if picture
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(opaque)
            .count()
            < 1000
        {
            problems.push("the picture is almost empty".to_owned());
        }
        if self.images.len() >= 16 {
            self.verify_grid(picture, &mut problems);
        }
        problems
    }

    /// Checks each cell where nearest and linear filtering differ, which proves that every texture is
    /// read through its own sampler.
    fn verify_grid(&self, picture: &CapturedImage, problems: &mut Vec<String>) {
        for (index, image) in self.images.iter().enumerate() {
            let (cell_x, cell_y) = grid_cell(index);
            let (x, y) = (cell_x + 12, cell_y + 8);
            let offset = (y * picture.width + x) as usize * 4;
            let actual = &picture.pixels[offset..offset + 4];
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

pub struct Sprite {
    texture: usize,
    /// Left, top, right and bottom, from 0 to 1.
    uvs: [f32; 4],
    size: f32,
    transform: Matrix,
    tint: [u8; 3],
    alpha: f32,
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
            uvs: [0.0, 0.0, 1.0, 1.0],
            size: self.size,
            transform,
            tint: self.tint,
            alpha: self.alpha,
        }
    }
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
    framed.uvs = [0.25, 0.5, 0.75, 0.75];
    sprites.push(framed);
    Scene {
        width: 256,
        height: 256,
        clear: [0.0; 4],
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
        clear: [0.0, 0.0, 64.0 / 255.0, 1.0],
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
        clear: [0.0; 4],
        images,
        sprites,
        draw_calls: count.div_ceil(16) as u32,
    }
}
