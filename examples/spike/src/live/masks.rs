//! Masks of all kinds. `harness/page/scenes/masks.mjs` has the same with PixiJS.

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Mask, NodeId, NodeKind, TextureDescriptor, TextureId};
use rpixi_core::scene::{Scene, Sprite};

use super::{Content, HEIGHT, Options, WIDTH};
use crate::run::Error;

/// How many sprites lie next to each other in a node.
const COLUMNS: usize = 4;
const SIDE: usize = 8;

enum Moves {
    Nothing,
    Nodes,
    Masks,
}

pub struct Masks {
    nodes: Vec<NodeId>,
    masks: Vec<NodeId>,
    moves: Moves,
}

/// Moves with `step`, and the node is inside of the picture.
fn position(index: usize, step: usize) -> [f32; 2] {
    let size = COLUMNS * SIDE;
    let x = (index * 37 + step) % (WIDTH - size);
    let y = index * 53 % (HEIGHT - size);
    [x as f32, y as f32]
}

fn create_mask(scene: &mut Scene, shape: &str, texture: TextureId) -> Result<NodeId, Error> {
    let graphics = Graphics::new();
    match shape {
        "rect" => graphics.rect(0.0, 0.0, 28.0, 28.0),
        "circle" => graphics.circle(14.0, 14.0, 14.0),
        _ => {
            let sprite = scene.create(Sprite::new(texture));
            scene.set_size(sprite, [28.0, 28.0])?;
            return Ok(sprite);
        }
    };
    graphics.fill(0xff_ffff);
    Ok(scene.create(graphics))
}

impl Masks {
    pub fn new(scene: &mut Scene, root: NodeId, options: &Options) -> Result<Self, Error> {
        let shape = options.text("shape").ok_or("no shape")?;
        let (nodes, sprites) = (options.number("nodes"), options.number("sprites"));
        let (nodes, sprites) = nodes.zip(sprites).ok_or("no number of nodes and sprites")?;
        let descriptor = TextureDescriptor::new(SIDE as u32, SIDE as u32);
        let pixels = [255, 160, 64, 255].repeat(SIDE * SIDE);
        let texture = scene.textures.create(descriptor, pixels)?;

        let background = scene.create(Sprite::new(texture));
        scene.set_size(background, [WIDTH as f32, HEIGHT as f32])?;
        scene.set_tint(background, [64, 128, 255])?;
        scene.add_child(root, background)?;

        let mut all = Self {
            nodes: Vec::with_capacity(nodes),
            masks: Vec::new(),
            moves: match options.text("moves").as_deref() {
                Some("nothing") => Moves::Nothing,
                Some("masks") => Moves::Masks,
                _ => Moves::Nodes,
            },
        };
        for count in 0..nodes {
            let node = scene.create(NodeKind::Container);
            scene.add_child(root, node)?;
            let mut inner = node;
            for level in 0..options.number("depth").unwrap_or(1) {
                let mask = create_mask(scene, &shape, texture)?;
                scene.set_position(mask, [level as f32; 2])?;
                scene.add_child(node, mask)?;
                let user = scene.create(NodeKind::Container);
                scene.add_child(inner, user)?;
                let options = Mask {
                    inverse: options.is("inverse"),
                    ..Mask::new(mask)
                };
                scene.set_mask(user, Some(options))?;
                all.masks.push(mask);
                inner = user;
            }
            for index in 0..sprites {
                let sprite = scene.create(Sprite::new(texture));
                let place = index % (COLUMNS * COLUMNS);
                let place = [place % COLUMNS * SIDE, place / COLUMNS * SIDE];
                scene.set_position(sprite, place.map(|length| length as f32))?;
                scene.set_tint(sprite, [(index * 7) as u8, 255, 255])?;
                scene.add_child(inner, sprite)?;
            }
            scene.set_position(node, position(count, 0))?;
            all.nodes.push(node);
        }
        Ok(all)
    }
}

impl Content for Masks {
    fn change(&mut self, scene: &mut Scene, step: usize) -> Result<(), Error> {
        match self.moves {
            Moves::Nothing => {}
            Moves::Nodes => {
                for (index, &node) in self.nodes.iter().enumerate() {
                    scene.set_position(node, position(index, step))?;
                }
            }
            Moves::Masks => {
                for (index, &mask) in self.masks.iter().enumerate() {
                    scene.set_position(mask, [((index + step) % 16) as f32, 0.0])?;
                }
            }
        }
        Ok(())
    }
}
