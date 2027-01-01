//! Sprites with another blend mode than the one before. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::{BlendMode, NodeId, Texture, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::sheet;

pub const CREATE: Option<Create> = Some(create);

const MODES: [BlendMode; 4] = [
    BlendMode::Normal,
    BlendMode::Add,
    BlendMode::Multiply,
    BlendMode::Screen,
];
/// So large that it matters that the picture behind them is copied.
const ADVANCED_SCALE: f32 = 8.0;

#[derive(Deserialize)]
struct Params {
    moves: bool,
    #[serde(default)]
    advanced: bool,
}

struct Place {
    sprite: NodeId,
    x: f64,
    y: f64,
}

struct Blending {
    places: Vec<Place>,
    moves: bool,
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { moves, advanced } = options.params()?;
    let textures = sheet(&mut cx.scene.textures, 16)?;
    let mut random = Random::new(3);
    let mut places = Vec::with_capacity(options.count);
    let mut add = |cx: &mut Context<'_>, index: usize, blend, scale| -> Result<(), Error> {
        let mut sprite = Sprite::new(textures[index % textures.len()].clone());
        sprite.set_anchor(Point::splat(0.5));
        let place = Place {
            sprite: cx.scene.create(sprite),
            x: random.between(0.0, f64::from(SIZE[0])),
            y: random.between(0.0, f64::from(SIZE[1])),
        };
        cx.scene.set_blend(place.sprite, blend)?;
        cx.scene.set_scale(place.sprite, [scale, scale])?;
        cx.scene
            .set_position(place.sprite, [place.x as f32, place.y as f32])?;
        cx.scene.add_child(stage, place.sprite)?;
        places.push(place);
        Ok(())
    };
    if advanced {
        let descriptor = TextureDescriptor::new(1, 1);
        let white = Texture::from(cx.scene.textures.create(descriptor, vec![255; 4])?);
        let background = cx.scene.create(Sprite::new(white));
        cx.scene
            .set_scale(background, SIZE.map(|side| side as f32))?;
        cx.scene.set_tint(background, [0x40, 0x60, 0x80])?;
        cx.scene.add_child(stage, background)?;
        for index in 0..options.count {
            add(cx, index, BlendMode::Overlay, ADVANCED_SCALE)?;
            add(cx, index + 1, BlendMode::Normal, 1.0)?;
        }
    } else {
        for index in 0..options.count {
            add(cx, index, MODES[index % MODES.len()], 1.0)?;
        }
    }
    Ok(Box::new(Blending { places, moves }))
}

impl Content for Blending {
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
