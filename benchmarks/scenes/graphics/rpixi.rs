//! Circles, rectangles with an outline, and curves. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{NodeId, StrokeStyle};
use serde::Deserialize;

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};

pub const CREATE: Option<Create> = Some(create);

#[derive(Deserialize)]
struct Params {
    redraws: bool,
    #[serde(default)]
    shared: bool,
}

/// After so many, the shapes, sizes and colors are the same again.
const DIFFERENT: usize = 192;

struct Shapes {
    contexts: Vec<GraphicsContext>,
    redraws: bool,
}

fn color(index: usize) -> u32 {
    let [red, green] = [64 + index * 53 % 192, 64 + index * 97 % 192];
    (red << 16 | green << 8 | 160) as u32
}

fn draw(shape: &GraphicsContext, index: usize, step: usize) {
    let size = (16 + (index + step) % 8) as f32;
    let color = color(index);
    match index % 3 {
        0 => shape.circle(size / 2.0, size / 2.0, size / 2.0).fill(color),
        1 => shape
            .rect(0.0, 0.0, size, size)
            .fill(color)
            .stroke(StrokeStyle::new(2.0, 0xffffff)),
        _ => shape
            .move_to(0.0, size / 2.0)
            .bezier_curve_to(0.0, 0.0, size, 0.0, size, size / 2.0, None)
            .line_to(size / 2.0, size)
            .close_path()
            .fill(color),
    };
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { redraws, shared } = options.params()?;
    let mut random = Random::new(4);
    let mut contexts: Vec<GraphicsContext> = Vec::new();
    for index in 0..options.count {
        if !shared || index < DIFFERENT {
            let context = GraphicsContext::new();
            draw(&context, index, 0);
            contexts.push(context);
        }
        let context = contexts[index % contexts.len()].clone();
        let node = cx.scene.create(Graphics::from_context(context));
        let x = random.between(0.0, f64::from(SIZE[0]));
        let y = random.between(0.0, f64::from(SIZE[1]));
        cx.scene.set_position(node, [x as f32, y as f32])?;
        cx.scene.add_child(stage, node)?;
    }
    Ok(Box::new(Shapes { contexts, redraws }))
}

impl Content for Shapes {
    fn change(&mut self, _cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        if !self.redraws {
            return Ok(());
        }
        for (index, context) in self.contexts.iter().enumerate() {
            context.clear();
            draw(context, index, step as usize);
        }
        Ok(())
    }
}
