//! See pixi.js for the same panels in PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::{NodeId, TextureBorders};
use rpixi_core::objects::NineSliceSprite;
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::singles;

pub const CREATE: Option<Create> = Some(create);

#[derive(Deserialize)]
struct Params {
    resizes: bool,
}

struct Panels {
    nodes: Vec<NodeId>,
    resizes: bool,
}

fn size(i: u32) -> (f32, f32) {
    let width = 18 + (i % 64).abs_diff(32);
    let height = 14 + (i % 32).abs_diff(16);
    (width as f32, height as f32)
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { resizes } = options.params()?;
    let texture = singles(&mut cx.scene.textures, 1)?.remove(0);
    let mut random = Random::new(13);
    let mut nodes = Vec::with_capacity(options.count);
    for i in 0..options.count {
        let (width, height) = size(i as u32);
        let mut panel = NineSliceSprite::new(texture.clone(), width, height);
        panel.borders = TextureBorders {
            left: 4.0,
            top: 4.0,
            right: 4.0,
            bottom: 4.0,
        };
        let node = cx.scene.create_view(panel);
        let x = random.between(0.0, f64::from(SIZE[0] - 50)).floor();
        let y = random.between(0.0, f64::from(SIZE[1] - 30)).floor();
        cx.scene.set_position(node, [x as f32, y as f32])?;
        cx.scene.add_child(stage, node)?;
        nodes.push(node);
    }
    Ok(Box::new(Panels { nodes, resizes }))
}

impl Content for Panels {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        if self.resizes {
            for (i, &node) in self.nodes.iter().enumerate() {
                let panel = cx
                    .scene
                    .view_mut::<NineSliceSprite>(node)
                    .ok_or("missing panel")?;
                let (width, height) = size(step.wrapping_add(i as u32));
                panel.set_size(width, height);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_dimensions_change_on_every_frame() {
        assert_eq!(size(0), (50.0, 30.0));
        assert_eq!(size(16), (34.0, 14.0));
        assert_eq!(size(32), (18.0, 30.0));
        assert_eq!(size(64), size(0));
        for step in 0..64 {
            let (w, h) = size(step);
            let (next_w, next_h) = size(step + 1);
            assert_eq!((next_w - w).abs(), 1.0);
            assert_eq!((next_h - h).abs(), 1.0);
        }
    }
}
