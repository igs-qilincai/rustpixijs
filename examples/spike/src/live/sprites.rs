//! Many sprites. `harness/page/scenes/sprites.mjs` has the same with PixiJS.

use rpixi_core::interface::{
    BlendMode, NodeId, NodeKind, Texture, TextureDescriptor, TextureFrame,
};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_core::shapes::Rectangle;

use super::{Content, HEIGHT, Options, WIDTH};
use crate::run::Error;

/// How many parts a row of an atlas has.
const COLUMNS: usize = 8;
const PART: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Nothing,
    Positions,
    /// The next texture for every sprite.
    Textures,
}

pub struct Sprites {
    sprites: Vec<NodeId>,
    textures: Vec<Texture>,
    change: Change,
    /// Whether neighbors show different textures while they change.
    is_spread: bool,
    /// Whether the sprites have a width and height that stay.
    is_sized: bool,
    /// After how many sprites the blend mode changes.
    blend_run: usize,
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

impl Sprites {
    pub fn new(scene: &mut Scene, root: NodeId, options: &Options) -> Result<Self, Error> {
        let change = match options.text("change").as_deref() {
            Some("nothing") => Change::Nothing,
            Some("positions") => Change::Positions,
            Some("textures") => Change::Textures,
            other => return Err(format!("unknown change {other:?}").into()),
        };
        let count = options.number("sprites").ok_or("no number of sprites")?;
        let mut sprites = Self {
            sprites: Vec::with_capacity(count),
            textures: textures(scene, options, change)?,
            change,
            is_spread: options.is("spread"),
            is_sized: options.is("sized"),
            blend_run: options.number("blendRun").unwrap_or(usize::MAX),
        };
        // Render groups that share the sprites.
        let groups = options.number("groups").unwrap_or(1);
        for _ in 0..groups {
            let mut parent = root;
            if groups > 1 {
                parent = scene.create(NodeKind::Container);
                scene.set_render_group(parent, true)?;
                scene.add_child(root, parent)?;
            }
            for _ in 0..count / groups {
                sprites.add_sprite(scene, parent)?;
            }
        }
        Ok(sprites)
    }

    fn add_sprite(&mut self, scene: &mut Scene, parent: NodeId) -> Result<(), Error> {
        let index = self.sprites.len();
        let texture = &self.textures[index % self.textures.len()];
        let sprite = scene.create(Sprite::new(texture.clone()));
        scene.set_position(sprite, position(index, 0))?;
        if (index / self.blend_run) % 2 == 1 {
            scene.set_blend(sprite, BlendMode::Add)?;
        }
        if self.is_sized {
            scene.set_width(sprite, 10.0)?;
            scene.set_height(sprite, 12.0)?;
        }
        scene.add_child(parent, sprite)?;
        self.sprites.push(sprite);
        Ok(())
    }
}

impl Content for Sprites {
    fn change(&mut self, scene: &mut Scene, step: usize) -> Result<(), Error> {
        match self.change {
            Change::Nothing => {}
            Change::Positions => {
                for (index, &sprite) in self.sprites.iter().enumerate() {
                    scene.set_position(sprite, position(index, step))?;
                }
            }
            Change::Textures => {
                for (index, &sprite) in self.sprites.iter().enumerate() {
                    let place = if self.is_spread { index } else { 0 };
                    let texture = &self.textures[(place + step) % self.textures.len()];
                    let view = scene.view_mut::<Sprite>(sprite);
                    view.ok_or("no sprite")?.set_texture(texture.clone());
                }
            }
        }
        Ok(())
    }
}

fn textures(scene: &mut Scene, options: &Options, change: Change) -> Result<Vec<Texture>, Error> {
    let library = &mut scene.textures;
    let count = options.number("textures").unwrap_or(1);
    // Otherwise, they are parts of a single image.
    if !options.is("atlas") {
        let new = |index| {
            // Sprites that keep their size are scaled for each of them.
            let side = if change == Change::Textures && index % 2 == 1 {
                16
            } else {
                8
            };
            let pixels = color(index).repeat(side * side);
            let descriptor = TextureDescriptor::new(side as u32, side as u32);
            Ok(Texture::from(library.create(descriptor, pixels)?))
        };
        return (0..count).map(new).collect();
    }
    let rows = count.div_ceil(COLUMNS);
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
    Ok((0..count).map(part).collect())
}
