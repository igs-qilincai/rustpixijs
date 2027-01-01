//! See pixi.js for the same alternating whole textures and atlas frames.

use rpixi::app::Context;
use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_core::objects::TilingSprite;
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::{SIDE, sheet, singles};

pub const CREATE: Option<Create> = Some(create);

#[derive(Deserialize)]
struct Params {
    scrolling: bool,
}

struct Tiles {
    nodes: Vec<NodeId>,
    scrolling: bool,
}

fn position(step: u32) -> Point {
    let x = step % SIDE;
    Point::new(x as f32, (2 * x % SIDE) as f32)
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { scrolling } = options.params()?;
    let textures = [
        singles(&mut cx.scene.textures, 1)?.remove(0),
        sheet(&mut cx.scene.textures, 1)?.remove(0),
    ];
    let mut random = Random::new(13);
    let mut nodes = Vec::with_capacity(options.count);
    for i in 0..options.count {
        let sprite = TilingSprite::new(textures[i % 2].clone(), 200.0, 100.0);
        let node = cx.scene.create_view(sprite);
        let x = random.between(0.0, f64::from(SIZE[0] - 200)).floor();
        let y = random.between(0.0, f64::from(SIZE[1] - 100)).floor();
        cx.scene.set_position(node, [x as f32, y as f32])?;
        cx.scene.add_child(stage, node)?;
        nodes.push(node);
    }
    Ok(Box::new(Tiles { nodes, scrolling }))
}

impl Content for Tiles {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        if self.scrolling {
            let offset = position(step);
            for &node in &self.nodes {
                let sprite = cx
                    .scene
                    .view_mut::<TilingSprite>(node)
                    .ok_or("missing tiling sprite")?;
                sprite.tile_position = offset;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_repeats_after_one_tile() {
        assert_eq!(position(0), Point::ZERO);
        assert_eq!(position(1), Point::new(1.0, 2.0));
        assert_eq!(position(8), Point::new(8.0, 0.0));
        assert_eq!(position(15), Point::new(15.0, 14.0));
        assert_eq!(position(16), Point::ZERO);
    }
}
