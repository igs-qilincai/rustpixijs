//! Sprites with one of many textures each. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::singles;

pub const CREATE: Option<Create> = Some(create);

const TEXTURES: u32 = 64;

#[derive(Deserialize)]
struct Params {
    moves: bool,
}

struct Place {
    sprite: NodeId,
    x: f64,
    y: f64,
}

struct Textures {
    places: Vec<Place>,
    moves: bool,
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { moves } = options.params()?;
    let textures = singles(&mut cx.scene.textures, TEXTURES)?;
    let mut random = Random::new(2);
    let mut places = Vec::with_capacity(options.count);
    for index in 0..options.count {
        let mut sprite = Sprite::new(textures[index % textures.len()].clone());
        sprite.set_anchor(Point::splat(0.5));
        let place = Place {
            sprite: cx.scene.create(sprite),
            x: random.between(0.0, f64::from(SIZE[0])),
            y: random.between(0.0, f64::from(SIZE[1])),
        };
        cx.scene
            .set_position(place.sprite, [place.x as f32, place.y as f32])?;
        cx.scene.add_child(stage, place.sprite)?;
        places.push(place);
    }
    Ok(Box::new(Textures { places, moves }))
}

impl Content for Textures {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        if !self.moves {
            return Ok(());
        }
        let offset = f64::from(step % 64) - 32.0;
        for Place { sprite, x, y } in &self.places {
            let place = [(x + offset) as f32, *y as f32];
            cx.scene.set_position(*sprite, place)?;
        }
        Ok(())
    }
}
