//! `roundPixels`, for which upstream has no scene. The image has a pattern of single pixels, which blurs between pixels
//! and is sharp on them. No edge lies exactly in the middle of a pixel, where the backends may round differently.

use rpixi_core::interface::{NodeId, NodeKind, Texture, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene =
    Scene::new("m1-round-pixels", |cx| Box::pin(build(cx))).setup(Setup::sized(128, 80));

const SIZE: u32 = 9;
const CELL: f32 = 24.0;

fn pixel(x: u32, y: u32) -> [u8; 4] {
    let last = SIZE - 1;
    if x < 3 && y < 3 {
        [220, 0, 0, 255]
    } else if x == 0 || y == 0 || x == last || y == last {
        [255, 160, 0, 255]
    } else if (x + y).is_multiple_of(2) {
        [255, 255, 255, 255]
    } else {
        [20, 20, 90, 255]
    }
}

/// How a sprite lies in its cell.
struct Pose {
    anchor: f32,
    x: f32,
    y: f32,
    scale: [f32; 2],
    rotation: f32,
}

const PLAIN: Pose = Pose {
    anchor: 0.0,
    x: 4.3,
    y: 4.4,
    scale: [1.0, 1.0],
    rotation: 0.0,
};

const POSES: [Pose; 5] = [
    PLAIN,
    Pose {
        x: 4.7,
        y: 4.6,
        ..PLAIN
    },
    // Both edges are rounded on their own, so the size changes.
    Pose {
        x: 4.2,
        y: 4.2,
        scale: [1.35, 1.6],
        ..PLAIN
    },
    // So are all corners.
    Pose {
        anchor: 0.5,
        x: 12.2,
        y: 12.3,
        rotation: 0.35,
        ..PLAIN
    },
    Pose {
        anchor: 0.5,
        x: 12.2,
        y: 11.7,
        scale: [-1.0, 1.0],
        ..PLAIN
    },
];

fn add(
    stage: &mut RpixiStage,
    parent: NodeId,
    texture: &Texture,
    pose: &Pose,
    is_rounded: bool,
) -> Result<NodeId, SceneError> {
    let mut sprite = Sprite::new(texture.clone());
    sprite.set_anchor(Point::new(pose.anchor, pose.anchor));
    let scene = stage.scene();
    let node = scene.create(sprite);
    scene.set_position(node, [pose.x, pose.y])?;
    scene.set_scale(node, pose.scale)?;
    scene.set_rotation(node, pose.rotation)?;
    scene.set_round_pixels(node, is_rounded)?;
    scene.add_child(parent, node)?;
    Ok(node)
}

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let pixels = (0..SIZE).flat_map(|y| (0..SIZE).flat_map(move |x| pixel(x, y)));
    let descriptor = TextureDescriptor::new(SIZE, SIZE);
    let textures = &mut cx.stage.scene().textures;
    let texture = textures.create(descriptor, pixels.collect())?.into();
    let stage = &mut cx.stage;

    for (row, is_rounded) in [(0, true), (1, false)] {
        for (column, pose) in POSES.iter().enumerate() {
            let cell = add_cell(stage, column, row, [0.0, 0.0])?;
            add(stage, cell, &texture, pose, is_rounded)?;
        }
    }

    // The position on the screen counts, which is 4.7 and 4.7 here.
    let cell = add_cell(stage, 0, 2, [0.4, 0.3])?;
    add(stage, cell, &texture, &PLAIN, true)?;
    // Also in a render group of its own.
    let cell = add_cell(stage, 1, 2, [0.4, 0.3])?;
    stage.scene().set_render_group(cell, true)?;
    add(stage, cell, &texture, &PLAIN, true)?;
    // Children do not take it over, and it does not move them.
    let cell = add_cell(stage, 2, 2, [0.0, 0.0])?;
    let parent = add(stage, cell, &texture, &PLAIN, true)?;
    let child = Pose {
        x: 6.0,
        y: 6.0,
        ..PLAIN
    };
    add(stage, parent, &texture, &child, false)?;
    // The other way round.
    let cell = add_cell(stage, 3, 2, [0.0, 0.0])?;
    let parent = add(stage, cell, &texture, &PLAIN, false)?;
    add(stage, parent, &texture, &child, true)?;
    Ok(())
}

fn add_cell(
    stage: &mut RpixiStage,
    column: usize,
    row: usize,
    offset: [f32; 2],
) -> Result<NodeId, SceneError> {
    let cell = stage.add(NodeKind::Container)?;
    let start = |index: usize, offset: f32| 4.0 + index as f32 * CELL + offset;
    let position = [start(column, offset[0]), start(row, offset[1])];
    stage.scene().set_position(cell, position)?;
    Ok(cell)
}
