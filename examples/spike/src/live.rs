//! Sprites in a real scene that change in every frame. The page does the same with PixiJS and compares whole frames.

use rpixi_core::interface::{
    BlendMode, FrameInput, NodeId, NodeKind, RenderOptions, RenderTarget, Renderer, Texture,
    TextureDescriptor, TextureFrame, TextureId,
};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_core::shapes::Rectangle;
use rpixi_render::WgpuRenderer;

use crate::run::Error;

const WIDTH: usize = 1024;
const HEIGHT: usize = 768;
/// How many parts a row of an atlas has.
const COLUMNS: usize = 8;
const PART: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Nothing,
    Positions,
    /// The next texture for every sprite.
    Textures,
}

pub struct Options {
    pub sprites: usize,
    pub textures: usize,
    /// Whether the textures are parts of a single image.
    pub atlas: bool,
    pub change: Change,
    /// Whether neighbors show different textures while they change.
    pub spread: bool,
    /// Whether the sprites have a width and height that stay.
    pub sized: bool,
    /// After how many sprites the blend mode changes.
    pub blend_run: usize,
    /// Render groups that share the sprites.
    pub groups: usize,
}

pub struct Live {
    scene: Scene,
    root: NodeId,
    sprites: Vec<NodeId>,
    textures: Vec<Texture>,
    target: TextureId,
    options: Options,
    step: usize,
}

fn color(index: usize) -> [u8; 4] {
    [(index * 4) as u8, 255 - (index * 3) as u8, 128, 255]
}

/// Moves with `step` and is always inside of the picture.
fn position(index: usize, step: usize) -> [f32; 2] {
    let x = (index * 7 + step) % WIDTH;
    let y = (index * 13 + index / 97) % HEIGHT;
    [x as f32, y as f32]
}

impl Live {
    pub fn new(options: Options) -> Result<Self, Error> {
        let mut scene = Scene::new();
        let mut live = Self {
            textures: textures(&mut scene, &options)?,
            target: scene
                .textures
                .create_target(TextureDescriptor::new(WIDTH as u32, HEIGHT as u32))?,
            root: scene.create(NodeKind::Container),
            scene,
            sprites: Vec::with_capacity(options.sprites),
            options,
            step: 0,
        };
        let share = live.options.sprites / live.options.groups;
        for _ in 0..live.options.groups {
            let mut parent = live.root;
            if live.options.groups > 1 {
                parent = live.scene.create(NodeKind::Container);
                live.scene.set_render_group(parent, true)?;
                live.scene.add_child(live.root, parent)?;
            }
            for _ in 0..share {
                live.add_sprite(parent)?;
            }
        }
        Ok(live)
    }

    fn add_sprite(&mut self, parent: NodeId) -> Result<(), Error> {
        let (index, scene) = (self.sprites.len(), &mut self.scene);
        let texture = &self.textures[index % self.textures.len()];
        let sprite = scene.create(Sprite::new(texture.clone()));
        scene.set_position(sprite, position(index, 0))?;
        if (index / self.options.blend_run) % 2 == 1 {
            scene.set_blend(sprite, BlendMode::Add)?;
        }
        if self.options.sized {
            scene.set_width(sprite, 10.0)?;
            scene.set_height(sprite, 12.0)?;
        }
        scene.add_child(parent, sprite)?;
        self.sprites.push(sprite);
        Ok(())
    }

    /// What an application does.
    pub fn change(&mut self) -> Result<(), Error> {
        self.step += 1;
        let step = self.step;
        match self.options.change {
            Change::Nothing => {}
            Change::Positions => {
                for (index, &sprite) in self.sprites.iter().enumerate() {
                    self.scene.set_position(sprite, position(index, step))?;
                }
            }
            Change::Textures => {
                for (index, &sprite) in self.sprites.iter().enumerate() {
                    let place = if self.options.spread { index } else { 0 };
                    let texture = &self.textures[(place + step) % self.textures.len()];
                    let view = self.scene.view_mut::<Sprite>(sprite);
                    view.ok_or("no sprite")?.set_texture(texture.clone());
                }
            }
        }
        Ok(())
    }

    pub fn update(&mut self) -> Result<(), Error> {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        if report.errors.is_empty() {
            return Ok(());
        }
        Err(format!("{:?}", report.errors).into())
    }

    /// Draws into a texture, so that no display limits the rate. Returns the number of draw calls.
    pub fn render(&mut self, renderer: &mut WgpuRenderer) -> Result<u32, Error> {
        let options = RenderOptions {
            target: RenderTarget::texture(self.target),
            clear: Some([0.0, 0.0, 0.0, 1.0]),
            transform: None,
        };
        let mut frame = self.scene.render_frame().ok_or("nothing to draw")?;
        renderer.render(&mut frame, &options)?;
        Ok(renderer.stats().draw_calls)
    }
}

fn textures(scene: &mut Scene, options: &Options) -> Result<Vec<Texture>, Error> {
    let library = &mut scene.textures;
    if !options.atlas {
        let new = |index| {
            // Sprites that keep their size are scaled for each of them.
            let side = if options.change == Change::Textures && index % 2 == 1 {
                16
            } else {
                8
            };
            let pixels = color(index).repeat(side * side);
            let descriptor = TextureDescriptor::new(side as u32, side as u32);
            Ok(Texture::from(library.create(descriptor, pixels)?))
        };
        return (0..options.textures).map(new).collect();
    }
    let rows = options.textures.div_ceil(COLUMNS);
    let (width, height) = (COLUMNS * PART, rows * PART);
    let pixels = (0..width * height)
        .flat_map(|index| color(index % width / PART + index / width / PART * COLUMNS));
    let descriptor = TextureDescriptor::new(width as u32, height as u32);
    let source = library.create(descriptor, pixels.collect())?;
    let part = |index| {
        let [x, y] = [index % COLUMNS * PART, index / COLUMNS * PART].map(|value| value as f32);
        let frame = TextureFrame {
            frame: Some(Rectangle::new(x, y, PART as f32, PART as f32)),
            ..TextureFrame::default()
        };
        Texture::new(source, frame)
    };
    Ok((0..options.textures).map(part).collect())
}
