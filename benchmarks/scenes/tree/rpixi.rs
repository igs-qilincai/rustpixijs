//! Containers in containers, each with a sprite. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::{NodeId, NodeKind};
use rpixi_core::scene::Sprite;
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::sheet;

pub const CREATE: Option<Create> = Some(create);

const DEPTH: usize = 50;

#[derive(Deserialize)]
struct Params {
    percent: usize,
}

struct Tree {
    containers: Vec<NodeId>,
    percent: usize,
}

/// Between -0.05 and 0.05, so that chains bend but do not curl up.
fn rotation(index: usize, step: usize) -> f64 {
    ((index * 7 + step) % 33) as f64 / 320.0 - 0.05
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { percent } = options.params()?;
    let textures = sheet(&mut cx.scene.textures, 16)?;
    let mut random = Random::new(3);
    let mut containers = Vec::with_capacity(options.count);
    let mut parent = stage;
    for index in 0..options.count {
        let container = cx.scene.create(NodeKind::Container);
        if index % DEPTH == 0 {
            parent = stage;
            let x = random.between(0.0, f64::from(SIZE[0] - 250));
            let y = random.between(0.0, f64::from(SIZE[1]));
            cx.scene.set_position(container, [x as f32, y as f32])?;
        } else {
            cx.scene.set_position(container, [5.0, 0.0])?;
        }
        cx.scene
            .set_rotation(container, rotation(index, 0) as f32)?;
        let texture = textures[index % textures.len()].clone();
        let sprite = cx.scene.create(Sprite::new(texture));
        cx.scene.add_child(container, sprite)?;
        cx.scene.add_child(parent, container)?;
        containers.push(container);
        parent = container;
    }
    Ok(Box::new(Tree {
        containers,
        percent,
    }))
}

impl Content for Tree {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        let step = step as usize;
        // Spread over the whole tree, and others in every frame.
        let every = 100 / self.percent;
        for index in (step % every..self.containers.len()).step_by(every) {
            let rotation = rotation(index, step) as f32;
            cx.scene.set_rotation(self.containers[index], rotation)?;
        }
        Ok(())
    }
}
