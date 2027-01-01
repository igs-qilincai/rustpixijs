//! Many Graphics. `harness/page/scenes/graphics.mjs` has the same with PixiJS.

use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{NodeId, StrokeStyle};
use rpixi_core::scene::Scene;

use super::{Content, HEIGHT, Options, WIDTH};
use crate::run::Error;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Nothing,
    Positions,
    /// Everything is drawn again with another size.
    Shapes,
}

pub struct ManyGraphics {
    nodes: Vec<NodeId>,
    /// One for each node, or a single one.
    contexts: Vec<GraphicsContext>,
    change: Change,
    /// How many shapes each context has. About 14 small ones are enough for a buffer of its own.
    shapes: usize,
}

fn color(index: usize) -> u32 {
    let [r, g, b] = [index * 4, 255 - index * 3 % 256, 128].map(|value| value as u32 & 255);
    r << 16 | g << 8 | b
}

/// Moves with `step` and is always inside of the picture.
fn position(index: usize, step: usize) -> [f32; 2] {
    let x = (index * 7 + step) % WIDTH;
    let y = (index * 13 + index / 97) % HEIGHT;
    [x as f32, y as f32]
}

/// A filled circle and a rectangle with an outline, in turn.
fn draw(context: &GraphicsContext, index: usize, shapes: usize, step: usize) {
    let size = 8.0 + (step % 8) as f32;
    for shape in 0..shapes {
        let [x, y] = [shape % 8 * 12, shape / 8 * 12].map(|value| value as f32);
        let color = color(index + shape);
        if (index + shape) % 2 == 0 {
            context.circle(x, y, size / 2.0).fill(color);
        } else {
            context
                .rect(x, y, size, size)
                .fill(color)
                .stroke(StrokeStyle::new(2.0, 0xffffff));
        }
    }
}

impl ManyGraphics {
    pub fn new(scene: &mut Scene, root: NodeId, options: &Options) -> Result<Self, Error> {
        let change = match options.text("change").as_deref() {
            Some("nothing") => Change::Nothing,
            Some("positions") => Change::Positions,
            Some("shapes") => Change::Shapes,
            other => return Err(format!("unknown change {other:?}").into()),
        };
        let count = options.number("graphics").ok_or("no number of graphics")?;
        let shapes = options.number("shapes").unwrap_or(1);
        let mut graphics = Self {
            nodes: Vec::with_capacity(count),
            contexts: Vec::new(),
            change,
            shapes,
        };
        for index in 0..count {
            if index == 0 || !options.is("shared") {
                let context = GraphicsContext::new();
                draw(&context, index, shapes, 0);
                graphics.contexts.push(context);
            }
            let context = graphics.contexts.last().ok_or("no context")?;
            let node = scene.create(Graphics::from_context(context.clone()));
            scene.set_position(node, position(index, 0))?;
            scene.add_child(root, node)?;
            graphics.nodes.push(node);
        }
        Ok(graphics)
    }
}

impl Content for ManyGraphics {
    fn change(&mut self, scene: &mut Scene, step: usize) -> Result<(), Error> {
        match self.change {
            Change::Nothing => {}
            Change::Positions => {
                for (index, &node) in self.nodes.iter().enumerate() {
                    scene.set_position(node, position(index, step))?;
                }
            }
            Change::Shapes => {
                for (index, context) in self.contexts.iter().enumerate() {
                    context.clear();
                    draw(context, index, self.shapes, step);
                }
            }
        }
        Ok(())
    }
}
