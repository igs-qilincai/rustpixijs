//! Many sprites with pictures of one sheet. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::sheet;

pub const CREATE: Option<Create> = Some(create);

#[derive(Deserialize)]
struct Params {
    moves: bool,
}

struct Mover {
    sprite: NodeId,
    x: f64,
    y: f64,
    rotation: f64,
    speed_x: f64,
    speed_y: f64,
    spin: f64,
}

struct Sprites {
    movers: Vec<Mover>,
    moves: bool,
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { moves } = options.params()?;
    let textures = sheet(&mut cx.scene.textures, 16)?;
    let mut random = Random::new(1);
    let mut movers = Vec::with_capacity(options.count);
    for index in 0..options.count {
        let mut sprite = Sprite::new(textures[index % textures.len()].clone());
        sprite.set_anchor(Point::splat(0.5));
        let mover = Mover {
            sprite: cx.scene.create(sprite),
            x: random.between(0.0, f64::from(SIZE[0])),
            y: random.between(0.0, f64::from(SIZE[1])),
            rotation: random.between(0.0, 6.0),
            speed_x: random.between(-3.0, 3.0),
            speed_y: random.between(-3.0, 3.0),
            spin: random.between(-0.1, 0.1),
        };
        place(cx, &mover)?;
        cx.scene.add_child(stage, mover.sprite)?;
        movers.push(mover);
    }
    Ok(Box::new(Sprites { movers, moves }))
}

fn place(cx: &mut Context<'_>, mover: &Mover) -> Result<(), Error> {
    cx.scene
        .set_position(mover.sprite, [mover.x as f32, mover.y as f32])?;
    cx.scene.set_rotation(mover.sprite, mover.rotation as f32)?;
    Ok(())
}

impl Content for Sprites {
    fn change(&mut self, cx: &mut Context<'_>, _step: u32) -> Result<(), Error> {
        if !self.moves {
            return Ok(());
        }
        for mover in &mut self.movers {
            mover.x += mover.speed_x;
            mover.y += mover.speed_y;
            mover.rotation += mover.spin;
            if mover.x < 0.0 || mover.x > f64::from(SIZE[0]) {
                mover.speed_x = -mover.speed_x;
            }
            if mover.y < 0.0 || mover.y > f64::from(SIZE[1]) {
                mover.speed_y = -mover.speed_y;
            }
            place(cx, mover)?;
        }
        Ok(())
    }
}
