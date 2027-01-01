//! A picture moved by a map whose colors, place and turn are known. Upstream has no scene with a `DisplacementFilter`.

use rpixi_core::interface::TextureDescriptor;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::filter::DisplacementFilter;

use super::set_filters;
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const DISPLACEMENT: Scene = Scene::new("m3-displacement", |cx| Box::pin(displacement(cx)));

/// Pixels of the picture in each direction, and of each of its squares.
const BOARD: u32 = 100;
const SQUARE: u32 = 10;
/// Pixels of the map in each direction.
const SIDE: u32 = 16;

async fn displacement(cx: &mut SceneContext) -> Result<(), SceneError> {
    // All squares have different colors, and those next to each other very different ones.
    let pixels = (0..BOARD * BOARD).flat_map(|index| {
        let [column, row] = [index % BOARD, index / BOARD].map(|place| place / SQUARE);
        let blue = if (column + row) % 2 == 0 { 255 } else { 0 };
        [(column * 28) as u8, (row * 28) as u8, blue, 255]
    });
    let scene = cx.stage.scene();
    let descriptor = TextureDescriptor::new(BOARD, BOARD);
    let board = scene.textures.create(descriptor, pixels.collect())?;
    let board = cx.stage.add(Sprite::new(board))?;
    let scene = cx.stage.scene();
    scene.set_position(board, [14.0, 14.0])?;

    // Red goes up from left to right. Green goes up to the middle and down again, because the turn of a map that is the
    // same in both directions could hardly be seen.
    let pixels = (0..SIDE * SIDE).flat_map(|index| {
        let [x, y] = [index % SIDE, index / SIDE];
        [(x * 17) as u8, (y.min(SIDE - 1 - y) * 34) as u8, 0, 255]
    });
    let descriptor = TextureDescriptor::new(SIDE, SIDE);
    let map = scene.textures.create(descriptor, pixels.collect())?;
    let mut map = Sprite::new(map);
    map.set_anchor(Point::splat(0.5));
    let map = cx.stage.add(map)?;
    let scene = cx.stage.scene();
    scene.set_position(map, [64.0, 64.0])?;
    scene.set_scale(map, [7.0, 7.0])?;
    scene.set_rotation(map, 0.5)?;

    let filter = DisplacementFilter::new(scene, map)
        .ok_or_else(|| SceneError::Engine("the map is no sprite".into()))?;
    filter.set_scale([40.0, 20.0]);
    set_filters(scene, board, [filter.filter()])
}
