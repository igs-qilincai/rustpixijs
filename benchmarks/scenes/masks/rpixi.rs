//! One mask per moving container. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{Mask, NodeId, NodeKind, Texture, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::sheet;

pub const CREATE: Option<Create> = Some(create);

const COLUMNS: u32 = 5;
const ROWS: u32 = 2;
const STEP: u32 = 20;
const WIDTH: u32 = COLUMNS * STEP;
const HEIGHT: u32 = ROWS * STEP;
const REACH: u32 = 32;

#[derive(Deserialize)]
struct Params {
    mask: Kind,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Rectangle,
    Circle,
    Sprite,
}

/// Every mask has its own transform. All share the same drawing or texture.
enum Source {
    Shape(GraphicsContext),
    Picture(Texture),
}

/// The default mask channel is red. Keep alpha opaque so the mask has the same bytes before and after upload.
fn soft_edges() -> Vec<u8> {
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let distance = x.min(WIDTH - x - 1).min(y).min(HEIGHT - y - 1);
            let value = (distance * 16).min(255) as u8;
            pixels.extend([value, value, value, 255]);
        }
    }
    pixels
}

fn masks(cx: &mut Context<'_>, kind: Kind) -> Result<Source, Error> {
    let shape = GraphicsContext::new();
    match kind {
        Kind::Rectangle => shape.rect(12.0, 6.0, 76.0, 28.0).fill(0xffffff),
        Kind::Circle => shape
            .circle(WIDTH as f32 / 2.0, HEIGHT as f32 / 2.0, 30.0)
            .fill(0xffffff),
        Kind::Sprite => {
            let descriptor = TextureDescriptor::new(WIDTH, HEIGHT);
            let texture = cx.scene.textures.create(descriptor, soft_edges())?;
            return Ok(Source::Picture(Texture::from(texture)));
        }
    };
    Ok(Source::Shape(shape))
}

struct Place {
    container: NodeId,
    x: f32,
    y: f32,
}

struct Masks(Vec<Place>);

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { mask } = options.params()?;
    let textures = sheet(&mut cx.scene.textures, COLUMNS * ROWS)?;
    let source = masks(cx, mask)?;
    let mut random = Random::new(5);
    let mut places = Vec::with_capacity(options.count);
    for _ in 0..options.count {
        let container = cx.scene.create(NodeKind::Container);
        for (i, texture) in (0..).zip(&textures) {
            let mut sprite = Sprite::new(texture.clone());
            sprite.set_anchor(Point::splat(0.5));
            let sprite = cx.scene.create(sprite);
            let place = [i % COLUMNS, i / COLUMNS].map(|cell| (cell as f32 + 0.5) * STEP as f32);
            cx.scene.set_position(sprite, place)?;
            cx.scene.add_child(container, sprite)?;
        }
        let mask = match &source {
            Source::Shape(shape) => cx.scene.create(Graphics::from_context(shape.clone())),
            Source::Picture(texture) => cx.scene.create(Sprite::new(texture.clone())),
        };
        cx.scene.add_child(container, mask)?;
        cx.scene.set_mask(container, Some(Mask::new(mask)))?;
        let x = random.between(f64::from(REACH), f64::from(SIZE[0] - WIDTH - REACH));
        let y = random.between(0.0, f64::from(SIZE[1] - HEIGHT));
        let (x, y) = (x.floor() as f32, y.floor() as f32);
        cx.scene.set_position(container, [x, y])?;
        cx.scene.add_child(stage, container)?;
        places.push(Place { container, x, y });
    }
    Ok(Box::new(Masks(places)))
}

impl Content for Masks {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        let offset = (step % (2 * REACH)) as f32 - REACH as f32;
        for Place { container, x, y } in &self.0 {
            cx.scene.set_position(*container, [x + offset, *y])?;
        }
        Ok(())
    }
}
