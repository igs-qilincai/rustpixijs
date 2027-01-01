//! Filters, blend modes that read the backdrop, and `cacheAsTexture`. `harness/page/scenes/filters.mjs` has the same with
//! PixiJS.

use rpixi_core::interface::{
    BlendMode, CacheOptions, Effects, Filter, NodeId, NodeKind, TextureDescriptor,
};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_render::filter::{AlphaFilter, BlurFilter, ColorMatrixFilter, NoiseFilter};

use super::{Content, HEIGHT, Options, WIDTH};
use crate::run::Error;

/// How many sprites lie next to each other in a node.
const COLUMNS: usize = 10;
const SIDE: usize = 8;

pub struct Filters {
    nodes: Vec<NodeId>,
    /// Whether the cached nodes are drawn again in every frame.
    is_updated: bool,
}

/// Moves with `step`, and the node is inside of the picture.
fn position(index: usize, step: usize, size: usize) -> [f32; 2] {
    let x = (index * 37 + step) % (WIDTH - size);
    let y = index * 53 % (HEIGHT - size);
    [x as f32, y as f32]
}

fn filters(name: &str) -> Option<Vec<Filter>> {
    let hue = |degrees| {
        let filter = ColorMatrixFilter::new();
        filter.hue(degrees, false);
        filter.filter()
    };
    Some(match name {
        "hue" => vec![hue(90.0)],
        "stack" => vec![
            AlphaFilter::new(0.9).filter(),
            hue(90.0),
            NoiseFilter::with_seed(0.2, 0.5).filter(),
            hue(45.0),
            AlphaFilter::new(0.9).filter(),
        ],
        "blur" => vec![BlurFilter::new(8.0).filter()],
        _ => return None,
    })
}

impl Filters {
    pub fn new(scene: &mut Scene, root: NodeId, options: &Options) -> Result<Self, Error> {
        let effect = options.text("effect").ok_or("no effect")?;
        let (nodes, sprites) = (options.number("nodes"), options.number("sprites"));
        let (nodes, sprites) = nodes.zip(sprites).ok_or("no number of nodes and sprites")?;
        let descriptor = TextureDescriptor::new(SIDE as u32, SIDE as u32);
        let pixels = [255, 160, 64, 255].repeat(SIDE * SIDE);
        let texture = scene.textures.create(descriptor, pixels)?;
        let effects = Effects {
            filters: filters(&effect).map(Into::into),
            ..Effects::default()
        };

        // So that something is behind them.
        let background = scene.create(Sprite::new(texture));
        scene.set_width(background, WIDTH as f32)?;
        scene.set_height(background, HEIGHT as f32)?;
        scene.set_tint(background, [64, 128, 255])?;
        scene.add_child(root, background)?;

        let mut all = Self {
            nodes: Vec::with_capacity(nodes),
            is_updated: options.is("update"),
        };
        for _ in 0..nodes {
            let node = scene.create(NodeKind::Container);
            for index in 0..sprites {
                let sprite = scene.create(Sprite::new(texture));
                let place = [index % COLUMNS * SIDE, index / COLUMNS * SIDE];
                scene.set_position(sprite, place.map(|length| length as f32))?;
                scene.set_tint(sprite, [(index * 7) as u8, 255, 255])?;
                if effect == "difference" {
                    scene.set_blend(sprite, BlendMode::Difference)?;
                }
                scene.add_child(node, sprite)?;
            }
            match effect.as_str() {
                "cache" => scene.set_cache(node, Some(CacheOptions::default()))?,
                _ => scene.set_effects(node, effects.clone())?,
            }
            scene.add_child(root, node)?;
            all.nodes.push(node);
        }
        all.change(scene, 0)?;
        Ok(all)
    }
}

impl Content for Filters {
    fn change(&mut self, scene: &mut Scene, step: usize) -> Result<(), Error> {
        for (index, &node) in self.nodes.iter().enumerate() {
            scene.set_position(node, position(index, step, COLUMNS * SIDE))?;
            if self.is_updated {
                scene.update_cache(node)?;
            }
        }
        Ok(())
    }
}
