//! Containers with filters. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{Effects, Mask, NodeId, NodeKind};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::{BlurFilter, ColorMatrixFilter};
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::sheet;

pub const CREATE: Option<Create> = Some(create);

const COLUMNS: usize = 5;
const ROWS: usize = 4;
/// From one sprite to the next.
const STEP: f32 = 20.0;
/// How far the containers move to each side.
const REACH: u32 = 32;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    filters: Vec<Kind>,
    mask_radius: Option<f32>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Blur,
    Color,
}

struct Place {
    container: NodeId,
    x: f64,
    y: f64,
}

struct Filters(Vec<Place>);

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params {
        filters,
        mask_radius,
    } = options.params()?;
    let textures = sheet(&mut cx.scene.textures, 16)?;
    let size = [COLUMNS as f32 * STEP, ROWS as f32 * STEP];
    let circle = mask_radius.map(|radius| {
        let shape = GraphicsContext::new();
        shape
            .circle(size[0] / 2.0, size[1] / 2.0, radius)
            .fill(0xffffff);
        shape
    });
    let blur = BlurFilter::new(4.0);
    let colored = |index: usize| {
        let filter = ColorMatrixFilter::new();
        filter.hue(((index * 36 + 36) % 360) as f32, false);
        filter.filter()
    };
    let mut random = Random::new(4);
    let mut places = Vec::with_capacity(options.count);
    for index in 0..options.count {
        let container = cx.scene.create(NodeKind::Container);
        for i in 0..COLUMNS * ROWS {
            let mut sprite = Sprite::new(textures[i % textures.len()].clone());
            sprite.set_anchor(Point::splat(0.5));
            let sprite = cx.scene.create(sprite);
            let place = [i % COLUMNS, i / COLUMNS].map(|cell| (cell as f32 + 0.5) * STEP);
            cx.scene.set_position(sprite, place)?;
            cx.scene.add_child(container, sprite)?;
        }
        let filters = filters.iter().map(|kind| match kind {
            Kind::Blur => blur.filter(),
            Kind::Color => colored(index),
        });
        let effects = Effects {
            filters: Some(filters.collect()),
            filter_area: Some(Rectangle::new(0.0, 0.0, size[0], size[1])),
            ..Effects::default()
        };
        cx.scene.set_effects(container, effects)?;
        if let Some(shape) = &circle {
            let mask = cx.scene.create(Graphics::from_context(shape.clone()));
            cx.scene.add_child(container, mask)?;
            cx.scene.set_mask(container, Some(Mask::new(mask)))?;
        }
        let reach = f64::from(REACH);
        let place = Place {
            container,
            x: random.between(reach, f64::from(SIZE[0]) - f64::from(size[0]) - reach),
            y: random.between(0.0, f64::from(SIZE[1]) - f64::from(size[1])),
        };
        cx.scene
            .set_position(container, [place.x as f32, place.y as f32])?;
        cx.scene.add_child(stage, container)?;
        places.push(place);
    }
    Ok(Box::new(Filters(places)))
}

impl Content for Filters {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        let offset = f64::from(step % (2 * REACH)) - f64::from(REACH);
        for Place { container, x, y } in &self.0 {
            let place = [(x + offset) as f32, *y as f32];
            cx.scene.set_position(*container, place)?;
        }
        Ok(())
    }
}
