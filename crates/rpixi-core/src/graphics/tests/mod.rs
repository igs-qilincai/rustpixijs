//! Tests of what a context records, of its bounds and of how views show it.

mod bounds;
mod drawing;
mod large;
mod modes;
mod robustness;
mod styles;
mod triangles;
mod views;

use super::{GraphicsContext, GraphicsInstruction, GraphicsPath, PathInstruction};
use crate::color::Color;
use crate::interface::{SamplerStyle, Texture, TextureDescriptor, TextureId, TextureLibrary};
use crate::math::Point;

fn path(instruction: &GraphicsInstruction) -> &GraphicsPath {
    match instruction {
        GraphicsInstruction::Fill { path, .. } | GraphicsInstruction::Stroke { path, .. } => path,
        GraphicsInstruction::Texture(_) => panic!("a texture has no path"),
    }
}

/// The coordinates of all moves and lines of an instruction.
fn line_points(context: &GraphicsContext, index: usize) -> Vec<f32> {
    let instructions = context.instructions();
    let points = path(&instructions[index]).instructions().iter();
    let points = points.flat_map(|instruction| match instruction {
        PathInstruction::MoveTo(point) | PathInstruction::LineTo(point) => [point.x, point.y],
        other => panic!("unexpected {other:?}"),
    });
    points.collect()
}

fn contains(context: &GraphicsContext, x: f32, y: f32) -> bool {
    context.contains_point(Point::new(x, y))
}

fn number([red, green, blue]: [f32; 3]) -> u32 {
    Color::new([red, green, blue]).unwrap().to_number()
}

fn new_source(library: &mut TextureLibrary, width: u32, height: u32) -> TextureId {
    let descriptor = TextureDescriptor {
        style: SamplerStyle::default(),
        ..TextureDescriptor::new(width, height)
    };
    let pixels = vec![255; width as usize * height as usize * 4];
    library.create(descriptor, pixels).unwrap()
}

fn new_texture(library: &mut TextureLibrary, width: u32, height: u32) -> Texture {
    new_source(library, width, height).into()
}
