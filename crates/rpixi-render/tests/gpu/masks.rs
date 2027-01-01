//! Masks in scenes: what they hide, what they cost, and how they get along with everything that has textures or passes of
//! its own. `random_masks` puts all of this together at random.

use rpixi_core::bounds::Bounds;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    BlendMode, CacheOptions, CaptureOptions, Effects, ElementColor, ElementDesc, ElementKey,
    Filter, FilterProgram, Mask, MaskChannel, MaskMethod, NodeId, NodeKind, Payload, PipeId,
    RenderOptions, RenderTarget, Renderer, SectionKind, Texture, TextureDescriptor, TextureFrame,
    TextureId,
};
use rpixi_core::math::{GroupD8, Matrix, Point};
use rpixi_core::scene::{RenderLayer, Sprite};
use rpixi_core::shapes::Rectangle;
use rpixi_render::RendererOptions;
use rpixi_render::filter::{AlphaFilter, BlurFilter};
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::random::{Drawing, replace_device};
use crate::shaders::Show;
use crate::world::World;

fn mask(world: &mut World, user: NodeId, mask: Mask) {
    world.scene.set_mask(user, Some(mask)).unwrap();
}

fn smooth(side: u32) -> CaptureOptions {
    CaptureOptions {
        antialias: true,
        ..image(side, side)
    }
}

/// A circle, which cannot become a scissor.
fn circle(world: &mut World, parent: NodeId, x: f32, y: f32, radius: f32) -> NodeId {
    let graphics = Graphics::new();
    graphics.circle(x, y, radius).fill(0xffffff);
    world.add(parent, graphics)
}

/// Two rectangles that leave a gap between them, which cannot become a scissor either.
fn sides(world: &mut World, parent: NodeId, height: f32) -> NodeId {
    let sides = [
        ([0.0, 0.0, 2.0, height], 0xffffff),
        ([4.0, 0.0, 2.0, height], 0xffffff),
    ];
    world.rects(parent, &sides)
}

fn white(world: &mut World, side: u32) -> TextureId {
    let pixels = vec![WHITE; (side * side) as usize];
    texture(&mut world.scene.textures, side, &pixels)
}

/// As in PixiJS, colors, transparency and blend modes of stencil masks do not matter.
async fn every_kind_of_node_can_be_a_mask(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    let picture = white(&mut world, 2);

    let plain = world.rect(root, [1.0, 0.0, 2.0, 1.0], 0x000000);
    world.scene.set_alpha(plain, 0.0).unwrap();
    world.scene.set_blend(plain, BlendMode::Erase).unwrap();
    let shapes = sides(&mut world, root, 1.0);
    let sprite = world.add(root, Sprite::new(picture));
    let container = world.container(root, 3.0, 0.0);
    world.rect(container, [0.0, 0.0, 1.0, 1.0], 0xffffff);
    world.add(container, Sprite::new(picture));
    let layer = world.add(root, RenderLayer::new());
    let drawn = world.rect(root, [6.0, 0.0, 1.0, 1.0], 0xffffff);
    world.scene.attach_to_layer(layer, drawn).unwrap();
    let empty = world.container(root, 0.0, 0.0);
    let all = [
        (plain, ".RR....."),
        (shapes, "RR..RR.."),
        (sprite, "RR......"),
        (container, "...RR..."),
        (layer, "......R."),
        (empty, "........"),
    ];
    for (node, expected) in all {
        for (other, _) in all {
            world.scene.set_visible(other, other == node).unwrap();
        }
        world.scene.set_visible(drawn, node == layer).unwrap();
        for method in [None, Some(MaskMethod::Stencil)] {
            for inverse in [false, true] {
                let options = Mask {
                    inverse,
                    method,
                    ..Mask::new(node)
                };
                mask(&mut world, square, options);
                let expected: String = expected
                    .chars()
                    .map(|name| if (name == 'R') == inverse { '.' } else { 'R' })
                    .collect();
                for options in [image(8, 8), smooth(8)] {
                    let shown = world.capture_with(&options).await;
                    assert_eq!(rows(&shown)[0], expected);
                }
            }
        }
    }
    world.scene.set_mask(square, None).unwrap();
    world.scene.set_visible(shapes, true).unwrap();
    // What was a mask until now is drawn again.
    assert_eq!(rows(&world.capture(8, 1).await), ["WWRRWWRR"]);
}

/// The value is that of the picture, multiplied with its alpha.
async fn alpha_masks_read_one_channel(backend: Backends) {
    use MaskChannel::{Alpha, Red};
    let mut world = World::new(backend).await;
    let square = world.rect(world.root, [0.0, 0.0, 8.0, 1.0], 0xffffff);
    let pixels = [
        WHITE,
        RED,
        GREEN,
        [128, 0, 0, 255],
        [255, 0, 0, 128],
        [0; 4],
    ];
    let id = texture(&mut world.scene.textures, 6, &pixels);
    let sprite = world.add(world.root, Sprite::new(id));
    for (channel, inverse, expected) in [
        (Red, false, [255, 255, 0, 128, 64, 0, 0, 0]),
        (Red, true, [0, 0, 255, 127, 191, 255, 255, 255]),
        (Alpha, false, [255, 255, 255, 255, 128, 0, 0, 0]),
        (Alpha, true, [0, 0, 0, 0, 127, 255, 255, 255]),
    ] {
        let options = Mask {
            inverse,
            channel,
            ..Mask::new(sprite)
        };
        mask(&mut world, square, options);
        let shown = world.capture(8, 1).await;
        for (x, alpha) in expected.into_iter().enumerate() {
            let color = if alpha == 0 { 0 } else { 255 };
            assert_near(pixel(&shown, x as u32, 0), [color, color, color, alpha], 2);
        }
    }
    // The same through a texture of its own, which has everything that the mask draws.
    let container = world.container(world.root, 0.0, 0.0);
    world.scene.add_child(container, sprite).unwrap();
    world.rect(container, [6.0, 0.0, 1.0, 1.0], 0xff0000);
    let options = Mask {
        method: Some(MaskMethod::Alpha),
        ..Mask::new(container)
    };
    mask(&mut world, square, options);
    let shown = world.capture(8, 1).await;
    for (x, alpha) in [255, 255, 0, 128, 64, 0, 255, 0].into_iter().enumerate() {
        let color = if alpha == 0 { 0 } else { 255 };
        assert_near(pixel(&shown, x as u32, 0), [color, color, color, alpha], 2);
    }
}

/// As in PixiJS, they apply to the content, and not once more to a mask that is drawn.
async fn colors_of_groups_do_not_change_masks(backend: Backends) {
    let mut world = World::new(backend).await;
    let holder = world.container(world.root, 0.0, 0.0);
    world.scene.set_render_group(holder, true).unwrap();
    let square = world.rect(holder, [0.0, 0.0, 4.0, 1.0], 0xffffff);
    world.rect(holder, [4.0, 0.0, 2.0, 1.0], 0xffffff);
    let shape = world.rect(holder, [0.0, 0.0, 2.0, 1.0], 0xffffff);
    for node in [world.root, holder] {
        world.scene.set_tint(node, [0, 255, 0]).unwrap();
        world.scene.set_alpha(node, 0.5).unwrap();
        for (inverse, expected) in [(false, "gg..gg"), (true, "..gggg")] {
            let options = Mask {
                inverse,
                method: Some(MaskMethod::Alpha),
                ..Mask::new(shape)
            };
            mask(&mut world, square, options);
            assert_eq!(rows(&world.capture(6, 1).await), [expected]);
        }
        world.scene.set_tint(node, [255; 3]).unwrap();
        world.scene.set_alpha(node, 1.0).unwrap();
    }
}

/// PixiJS shows the content without a mask if its bounds only touch those of the mask, see docs/DEVIATIONS.md.
async fn masks_that_miss_hide_everything(backend: Backends) {
    let mut world = World::new(backend).await;
    let square = world.rect(world.root, [0.0, 0.0, 4.0, 1.0], 0xff0000);
    let picture = white(&mut world, 2);
    let sprite = world.add(world.root, Sprite::new(picture));
    let shape = world.rect(world.root, [0.0, 0.0, 2.0, 1.0], 0xffffff);
    for (node, other) in [(sprite, shape), (shape, sprite)] {
        world.scene.set_visible(node, true).unwrap();
        world.scene.set_visible(other, false).unwrap();
        for x in [-9.0, -2.0, 4.0, 90.0] {
            world.scene.set_position(node, [x, 0.0]).unwrap();
            for inverse in [false, true] {
                let options = Mask {
                    inverse,
                    ..Mask::new(node)
                };
                mask(&mut world, square, options);
                let expected = if inverse { "RRRR" } else { "...." };
                assert_eq!(rows(&world.capture(4, 1).await), [expected], "{x}");
            }
        }
    }
}

/// Its shapes are there, but they have no bounds.
async fn masks_can_be_hidden_by_their_own(backend: Backends) {
    use MaskMethod::{Alpha, Scissor, Stencil};
    let mut world = World::new(backend).await;
    let root = world.root;
    let square = world.rect(root, [0.0, 0.0, 4.0, 1.0], 0xff0000);
    let outer = world.container(root, 0.0, 0.0);
    let shape = world.rect(outer, [0.0, 0.0, 2.0, 1.0], 0xffffff);
    let inner = world.rect(root, [3.0, 0.0, 1.0, 1.0], 0xffffff);
    mask(&mut world, shape, Mask::new(inner));
    for method in [None, Some(Scissor), Some(Stencil), Some(Alpha)] {
        for (inverse, expected) in [(false, "...."), (true, "RRRR")] {
            let options = Mask {
                inverse,
                method,
                ..Mask::new(outer)
            };
            mask(&mut world, square, options);
            assert_eq!(rows(&world.capture(4, 1).await), [expected], "{method:?}");
        }
    }
}

/// Every level can be inverse. PixiJS mixes up those that are, see docs/DEVIATIONS.md.
async fn masks_can_be_nested(backend: Backends) {
    for inverse in 0..16 {
        for apart in [false, true] {
            let mut world = World::new(backend).await;
            let mut parent = world.container(world.root, 0.0, 0.0);
            let mut expected = vec![true; 16];
            for level in 0..4 {
                // The bits of the place that it covers.
                let width = 1 << level;
                let rects: Vec<_> = (0..16 / width)
                    .filter(|index| index % 2 == 1)
                    .map(|index| ([(index * width) as f32, 0.0, width as f32, 1.0], 0xffffff))
                    .collect();
                let node = world.rects(world.root, &rects);
                let is_inverse = inverse >> level & 1 == 1;
                for (place, shown) in expected.iter_mut().enumerate() {
                    *shown &= (place >> level & 1 == 1) != is_inverse;
                }
                let options = Mask {
                    inverse: is_inverse,
                    ..Mask::new(node)
                };
                mask(&mut world, parent, options);
                if apart && level % 2 == 1 {
                    world.filter(parent, [AlphaFilter::new(1.0).filter()]);
                }
                parent = world.container(parent, 0.0, 0.0);
            }
            world.rect(parent, [0.0, 0.0, 16.0, 1.0], 0xff0000);
            // Nothing of the masks is left for what follows.
            world.rect(world.root, [0.0, 1.0, 16.0, 1.0], 0x0000ff);
            let expected: String = expected
                .into_iter()
                .map(|shown| if shown { 'R' } else { '.' })
                .collect();
            let expected = [expected, "B".repeat(16)];
            let options = [image(16, 16), smooth(16)];
            for options in options {
                let shown = world.capture_with(&options).await;
                let case = (inverse, apart, options.antialias);
                assert_eq!(rows(&shown)[..2], expected, "{case:?}");
            }
        }
    }
}

/// More than fit into the stencil.
async fn masks_can_be_nested_deeply(backend: Backends) {
    for kind in 0..3 {
        let mut world = World::new(backend).await;
        let root = world.root;
        let mut parent = world.container(root, 0.0, 0.0);
        for level in 0..40 {
            let x = (level % 4) as f32;
            let node = match kind {
                // Every one leaves out another place.
                0 => world.rect(root, [x * 2.0, 0.0, 1.0, 1.0], 0xffffff),
                1 => circle(&mut world, root, 4.0, 0.5, 3.8 - x / 2.0),
                _ => {
                    let outer = world.container(root, 0.0, 0.0);
                    world.rect(outer, [x, 0.0, 8.0, 1.0], 0xffffff);
                    let inner = circle(&mut world, root, 4.0, 0.5, 4.0);
                    mask(&mut world, outer, Mask::new(inner));
                    outer
                }
            };
            let options = Mask {
                inverse: kind == 0,
                ..Mask::new(node)
            };
            mask(&mut world, parent, options);
            parent = world.container(parent, 0.0, 0.0);
        }
        world.rect(parent, [0.0, 0.0, 8.0, 1.0], 0xff0000);
        world.rect(root, [0.0, 1.0, 8.0, 1.0], 0x0000ff);
        let expected = [".R.R.R.R", "..RRRR..", "...RRRRR"][kind];
        let shown = rows(&world.capture(8, 2).await);
        assert_eq!(shown, [expected, "BBBBBBBB"], "{kind}");
    }
}

/// A mask can have a mask itself. In PixiJS, everything that follows is wrong then, see docs/DEVIATIONS.md.
async fn masks_can_have_masks(backend: Backends) {
    for count in 1..5 {
        for inverse in [false, true] {
            let mut world = World::new(backend).await;
            let root = world.root;
            let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
            let mut user = square;
            for level in 0..count {
                let node = world.container(root, 0.0, 0.0);
                let [x, width] = [level as f32, 1.0];
                // All of them together leave out one place after the other.
                world.rects(
                    node,
                    &[
                        ([0.0, 0.0, x, 1.0], 0xffffff),
                        ([x + width, 0.0, 8.0, 1.0], 0xffffff),
                    ],
                );
                mask(&mut world, user, Mask::new(node));
                user = node;
            }
            let last = world.rect(root, [7.0, 0.0, 1.0, 1.0], 0xffffff);
            let options = Mask {
                inverse,
                ..Mask::new(last)
            };
            mask(&mut world, user, options);
            world.rect(root, [0.0, 1.0, 8.0, 1.0], 0x0000ff);
            let expected: String = (0..8)
                .map(|x| x >= count && (x == 7) != inverse)
                .map(|shown| if shown { 'R' } else { '.' })
                .collect();
            let shown = rows(&world.capture(8, 2).await);
            assert_eq!(shown, [expected.as_str(), "BBBBBBBB"]);
        }
    }
}

/// In the stencil, a sprite is the same as its area.
async fn masks_of_masks_can_be_inverse_sprites(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    let shape = world.rect(root, [0.0, 0.0, 6.0, 1.0], 0xffffff);
    let picture = texture(&mut world.scene.textures, 2, &[WHITE, [0; 4]]);
    let sprite = world.add(root, Sprite::new(picture));
    let options = Mask {
        inverse: true,
        ..Mask::new(sprite)
    };
    mask(&mut world, shape, options);
    mask(&mut world, square, Mask::new(shape));
    assert_eq!(rows(&world.capture(8, 1).await), ["..RRRR.."]);
}

/// None of them shows what the others hide, and what follows is only hidden by those around it.
async fn scissors_can_be_nested(backend: Backends) {
    for round_pixels in [false, true] {
        let mut world = World::with(RendererOptions {
            round_pixels,
            ..options(backend)
        })
        .await;
        let root = world.root;
        let outer = world.container(root, 0.0, 0.0);
        let area = world.rect(root, [2.0, 0.0, 4.0, 3.0], 0xffffff);
        mask(&mut world, outer, Mask::new(area));
        for (y, x) in [(0.0, 0.0), (1.0, 4.0)] {
            let square = world.rect(outer, [0.0, y, 8.0, 1.0], 0xff0000);
            let area = world.rect(root, [x, 0.0, 4.0, 3.0], 0xffffff);
            mask(&mut world, square, Mask::new(area));
        }
        world.rect(outer, [0.0, 2.0, 8.0, 1.0], 0xff0000);
        let shown = rows(&world.capture(8, 3).await);
        assert_eq!(shown, ["..RR....", "....RR..", "..RRRR.."]);
    }
}

/// The corners of both are at whole pixels then.
async fn masks_are_rounded_like_what_they_hide(backend: Backends) {
    let mut world = World::with(RendererOptions {
        round_pixels: true,
        ..options(backend)
    })
    .await;
    let root = world.root;
    for x in [1.5, 2.5] {
        let square = world.rect(root, [x, 0.0, 2.0, 1.0], 0xff0000);
        let alone = rows(&world.capture(8, 1).await);
        let shape = world.rect(root, [x, 0.0, 2.0, 1.0], 0xffffff);
        mask(&mut world, square, Mask::new(shape));
        assert_eq!(rows(&world.capture(8, 1).await), alone);
        world.scene.destroy(square).unwrap();
    }
}

/// Polygons, with which Spine hides parts of a skeleton.
async fn content_can_be_cut_by_polygons(backend: Backends) {
    let points = |corners: &[(f32, f32)]| -> Vec<Point> {
        corners.iter().map(|(x, y)| Point::new(*x, *y)).collect()
    };
    // A triangle that begins at the first corner covers the gap.
    let bow = points(&[
        (0.0, 0.0),
        (2.0, 0.0),
        (2.0, 6.0),
        (6.0, 6.0),
        (6.0, 0.0),
        (8.0, 0.0),
        (8.0, 8.0),
        (0.0, 8.0),
    ]);
    let turned = bow.iter().map(|point| Point::new(point.y, point.x));
    let turned: Vec<_> = turned.collect();
    let rectangle = points(&[(2.0, 1.0), (7.0, 1.0), (7.0, 7.0), (2.0, 7.0)]);
    let (wide, legs) = ("RRRRRRRR", "RR....RR");
    let bow_shown = [legs, legs, legs, legs, legs, legs, wide, wide];
    let corners = ["RR....RR"; 2];
    let none = "........";
    let cases = [
        (vec![&bow], bow_shown),
        (
            vec![&bow, &turned],
            [
                corners[0], corners[1], "......RR", "......RR", "......RR", "......RR", wide, wide,
            ],
        ),
        (
            vec![&rectangle],
            [
                none, "..RRRRR.", "..RRRRR.", "..RRRRR.", "..RRRRR.", "..RRRRR.", "..RRRRR.", none,
            ],
        ),
        (
            vec![&rectangle, &bow],
            [
                none, "......R.", "......R.", "......R.", "......R.", "......R.", "..RRRRR.", none,
            ],
        ),
    ];
    let mut stage = Stage::new(backend).await;
    let red = colored(0, [0.0, 0.0, 8.0, 8.0], [1.0, 0.0, 0.0, 1.0]);
    let blue = colored(1, [0.0, 8.0, 8.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let node = stage.builder.node();
    for (polygons, expected) in cases {
        stage.write(|writer| {
            writer.begin_node(node);
            for (key, points) in (2..).zip(&polygons) {
                writer.begin_section(SectionKind::PolygonMask {
                    key: ElementKey(key),
                    points: points.to_vec(),
                })?;
            }
            writer.element(&red)?;
            for _ in &polygons {
                writer.end_section()?;
            }
            writer.element(&blue)
        });
        for antialias in [false, true] {
            let options = CaptureOptions {
                antialias,
                ..image(8, 9)
            };
            let shown = rows(&stage.capture_with(&options).await);
            assert_eq!(shown[..8], expected);
            assert_eq!(shown[8], "BBBBBBBB");
        }
    }
    for few in 0..3 {
        stage.write(|writer| {
            writer.begin_node(node);
            writer.begin_section(SectionKind::PolygonMask {
                key: ElementKey(2),
                points: bow[..few].to_vec(),
            })?;
            writer.element(&red)?;
            writer.end_section()?;
            writer.element(&blue)
        });
        let shown = rows(&stage.capture(8, 9).await);
        assert_eq!(shown[..8], [none; 8]);
        assert_eq!(shown[8], "BBBBBBBB");
    }
}

async fn polygons_move_with_their_node(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let mut node = stage.builder.node();
    node.transform = Matrix::new(1.0, 0.0, 0.0, 1.0, 2.0, 0.0);
    let corners = [(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (0.0, 1.0)];
    stage.write(|writer| {
        writer.begin_node(node);
        writer.begin_section(SectionKind::PolygonMask {
            key: ElementKey(0),
            points: corners.iter().map(|(x, y)| Point::new(*x, *y)).collect(),
        })?;
        writer.element(&colored(1, [-2.0, 0.0, 8.0, 1.0], [1.0, 0.0, 0.0, 1.0]))?;
        writer.end_section()
    });
    assert_eq!(rows(&stage.capture(8, 1).await), ["..RRRR.."]);
}

/// Atlases rotate their images.
async fn alpha_masks_look_like_the_sprite(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let o = [0; 4];
    #[rustfmt::skip]
    let pixels = [
        o, o, o, o,
        o, WHITE, o, o,
        o, WHITE, WHITE, o,
        o, o, WHITE, o,
    ];
    let id = texture(&mut world.scene.textures, 4, &pixels);
    for rotate in [GroupD8::E, GroupD8::S, GroupD8::W, GroupD8::N] {
        let is_turned = rotate == GroupD8::S || rotate == GroupD8::N;
        let [width, height] = if is_turned { [3.0, 2.0] } else { [2.0, 3.0] };
        let frame = TextureFrame {
            frame: Some(Rectangle::new(1.0, 1.0, 2.0, 3.0)),
            orig: Some(Rectangle::new(0.0, 0.0, width, height)),
            rotate,
            ..TextureFrame::default()
        };
        let sprite = world.add(root, Sprite::new(Texture::new(id, frame)));
        world.scene.set_position(sprite, [1.0, 1.0]).unwrap();
        world.scene.set_scale(sprite, [2.0, 1.0]).unwrap();
        let alone = rows(&world.capture(8, 5).await);
        assert_eq!(alone.concat().matches('W').count(), 8, "{rotate:?}");
        let square = world.rect(root, [0.0, 0.0, 8.0, 5.0], 0xffffff);
        mask(&mut world, square, Mask::new(sprite));
        assert_eq!(rows(&world.capture(8, 5).await), alone, "{rotate:?}");
        world.scene.destroy(square).unwrap();
        world.scene.destroy(sprite).unwrap();
    }
}

async fn sprites_without_size_hide_everything(backend: Backends) {
    for inverse in [false, true] {
        let mut world = World::new(backend).await;
        let root = world.root;
        let square = world.rect(root, [0.0, 0.0, 8.0, 8.0], 0xff0000);
        let picture = white(&mut world, 8);
        let sprite = world.add(root, Sprite::new(picture));
        // Its bounds are not empty.
        world.scene.set_scale(sprite, [1.0, 0.0]).unwrap();
        world.scene.set_rotation(sprite, 0.7).unwrap();
        let options = Mask {
            inverse,
            method: Some(MaskMethod::Alpha),
            ..Mask::new(sprite)
        };
        mask(&mut world, square, options);
        let expected = if inverse { "RRRRRRRR" } else { "........" };
        assert_eq!(rows(&world.capture(8, 8).await), [expected; 8]);
    }
}

/// A scene only shows the texture of a sprite as a mask, but others can write instructions as well.
async fn colors_of_alpha_masks_count(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = texture(&mut stage.builder.textures, 1, &[WHITE]);
    let [mut shape, content] = [(); 2].map(|()| stage.builder.node());
    let area = [0.0, 0.0, 4.0, 1.0];
    for (tint, alpha, color, expected) in [
        ([255; 3], 1.0, 1.0, 255),
        ([64, 255, 255], 1.0, 1.0, 64),
        // The alpha is in the red channel as well.
        ([255; 3], 0.25, 1.0, 16),
        ([255; 3], 1.0, 0.25, 64),
    ] {
        (shape.tint, shape.alpha) = (tint, alpha);
        let element = ElementDesc {
            color: ElementColor::Uniform([color, color, color, 1.0]),
            ..sprite(0, area, id)
        };
        stage.write(|writer| {
            writer.begin_node(content);
            writer.begin_section(SectionKind::Mask {
                method: MaskMethod::Alpha,
                inverse: false,
                channel: MaskChannel::Red,
            })?;
            writer.begin_node(shape);
            writer.element(&element)?;
            writer.end_node();
            writer.mask_ready()?;
            writer.element(&colored(1, area, [1.0, 0.0, 0.0, 1.0]))?;
            writer.end_section()
        });
        let all = Bounds::new(0.0, 0.0, 4.0, 1.0);
        let set = &mut stage.root().instructions;
        let index = set.sections_with_index().next().unwrap().0;
        set.set_section_bounds(index, all.clone(), all);
        let shown = stage.capture(4, 1).await;
        assert_near(pixel(&shown, 2, 0), [255, 0, 0, expected], 1);
    }
}

/// On every backend, the texture of the mask decides, and not that of the content.
async fn alpha_masks_keep_their_scale_mode(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    let picture = texture(&mut world.scene.textures, 2, &[WHITE, [0, 0, 0, 255]]);
    let sprite = world.add(root, Sprite::new(picture));
    world.scene.set_scale(sprite, [4.0, 1.0]).unwrap();
    mask(&mut world, square, Mask::new(sprite));
    assert_eq!(rows(&world.capture(8, 1).await), ["RRRR...."]);
}

async fn color_masks_and_masks_get_along(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let outer = world.container(root, 0.0, 0.0);
    let effects = Effects {
        color_mask: Some([true, false, true, true]),
        ..Effects::default()
    };
    world.scene.set_effects(outer, effects).unwrap();
    let inner = world.rect(outer, [0.0, 0.0, 8.0, 1.0], 0xffff00);
    world.rect(outer, [0.0, 1.0, 8.0, 1.0], 0x00ffff);
    let shape = sides(&mut world, root, 1.0);
    let picture = white(&mut world, 2);
    let sprite = world.add(root, Sprite::new(picture));
    for (node, expected) in [(shape, "RR..RR.."), (sprite, "RR......")] {
        mask(&mut world, inner, Mask::new(node));
        for other in [shape, sprite] {
            world.scene.set_visible(other, other == node).unwrap();
        }
        // The color mask is still there after the other one.
        assert_eq!(rows(&world.capture(8, 2).await), [expected, "BBBBBBBB"]);
    }
}

/// Nothing of what is drawn into a texture at first is missing there.
async fn color_masks_apply_to_what_has_its_own_passes(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    world.rect(root, [0.0, 0.0, 8.0, 6.0], 0xffffff);
    let outer = world.container(root, 0.0, 0.0);
    let effects = Effects {
        color_mask: Some([false, true, true, true]),
        ..Effects::default()
    };
    world.scene.set_effects(outer, effects).unwrap();
    let content: Vec<_> = (0..6)
        .map(|y| world.rect(outer, [0.0, y as f32, 8.0, 1.0], 0x000000))
        .collect();
    let scene = &mut world.scene;
    scene.set_render_group(content[1], true).unwrap();
    let options = CacheOptions::default();
    scene.set_cache(content[2], Some(options)).unwrap();
    scene.set_blend(content[3], BlendMode::Darken).unwrap();
    world.filter(content[4], [AlphaFilter::new(1.0).filter()]);
    let picture = white(&mut world, 8);
    let sprite = world.add(root, Sprite::new(picture));
    mask(&mut world, content[5], Mask::new(sprite));
    for _ in 0..2 {
        assert_eq!(rows(&world.capture(8, 6).await), ["RRRRRRRR"; 6]);
    }
}

/// Only what has to be drawn apart gets a texture, and the stencil costs no passes.
async fn masks_cost_as_little_as_possible(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let mut users = Vec::new();
    for index in 0..4 {
        let holder = world.container(root, index as f32 * 8.0, 0.0);
        let square = world.rect(holder, [0.0, 0.0, 8.0, 8.0], 0xff0000);
        let node = world.rect(holder, [1.0, 1.0, 4.0, 4.0], 0xffffff);
        users.push((square, node));
        mask(&mut world, square, Mask::new(node));
    }
    // One draw call for each rectangle, because every one has a scissor.
    world.capture(32, 8).await;
    let stats = world.renderer.stats();
    assert_eq!((stats.passes, stats.draw_calls), (1, 4));
    for (square, node) in &users {
        let options = Mask {
            inverse: true,
            ..Mask::new(*node)
        };
        mask(&mut world, *square, options);
    }
    world.capture(32, 8).await;
    let stats = world.renderer.stats();
    assert_eq!((stats.passes, stats.draw_calls), (1, 12));
    for (_, node) in &users {
        world.scene.set_position(*node, [90.0, 0.0]).unwrap();
    }
    for (square, node) in &users {
        mask(&mut world, *square, Mask::new(*node));
    }
    // Nothing of them is visible.
    world.capture(32, 8).await;
    let stats = world.renderer.stats();
    assert_eq!((stats.passes, stats.draw_calls), (1, 0));
}

/// A target can be a part of a texture.
async fn masks_know_where_the_target_begins(backend: Backends) {
    for (is_rect, expected) in [(true, "....RR......"), (false, "...RR..RR...")] {
        let mut world = World::new(backend).await;
        let root = world.root;
        let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
        let node = if is_rect {
            world.rect(root, [1.0, 0.0, 2.0, 1.0], 0xffffff)
        } else {
            sides(&mut world, root, 1.0)
        };
        mask(&mut world, square, Mask::new(node));
        let id = world.target(12, 2);
        let options = RenderOptions {
            target: RenderTarget::Texture {
                id,
                mip_level: 0,
                layer: 0,
                frame: Some(Rectangle::new(3.0, 1.0, 8.0, 1.0)),
            },
            clear: Some([0.0; 4]),
            transform: None,
        };
        let (renderer, mut frame) = world.parts();
        renderer.render(&mut frame, &options).unwrap();
        assert_eq!(rows(&world.read(id).await), ["............", expected]);
    }
}

/// A scissor and the stencil hide the same pixels, wherever the edges are.
async fn scissors_cover_the_same_as_shapes(backend: Backends) {
    for resolution in [1.0, 1.5, 2.0] {
        for antialias in [false, true] {
            let mut world = World::with(RendererOptions {
                resolution,
                ..options(backend)
            })
            .await;
            let root = world.root;
            let square = world.rect(root, [0.0, 0.0, 16.0, 16.0], 0xff0000);
            let node = world.rect(root, [0.0, 0.0, 5.0, 6.0], 0xffffff);
            let other = world.rect(root, [-9.0, -9.0, 1.0, 1.0], 0xffffff);
            let both = world.container(root, 0.0, 0.0);
            for step in 0..12 {
                let place = step as f32 * 0.37;
                world
                    .scene
                    .set_position(node, [place, 9.0 - place])
                    .unwrap();
                world
                    .scene
                    .set_scale(node, [1.0 + place / 9.0, 1.0])
                    .unwrap();
                let side = (16.0 * resolution) as u32;
                let options = CaptureOptions {
                    antialias,
                    ..image(side, side)
                };
                world.scene.add_child(root, node).unwrap();
                mask(&mut world, square, Mask::new(node));
                let scissor = world.capture_with(&options).await;
                // Together with another shape, it is not a rectangle.
                for child in [node, other] {
                    world.scene.add_child(both, child).unwrap();
                }
                mask(&mut world, square, Mask::new(both));
                let stencil = world.capture_with(&options).await;
                let pairs = scissor.pixels.iter().zip(&stencil.pixels);
                let different = pairs.filter(|(a, b)| a.abs_diff(**b) > 1).count();
                assert_eq!(different, 0, "{resolution} {antialias} {step}");
            }
        }
    }
}

/// Masks apply to everything that is drawn by itself: groups, caches, filters, other blend modes and layers.
async fn masks_apply_to_what_has_its_own_passes(backend: Backends) {
    for in_stencil in [false, true] {
        for antialias in [false, true] {
            let mut world = World::new(backend).await;
            let root = world.root;
            world.rect(root, [0.0, 0.0, 8.0, 6.0], 0x0000ff);
            let user = world.container(root, 0.0, 0.0);
            let node = if in_stencil {
                sides(&mut world, root, 6.0)
            } else {
                world.rect(root, [0.0, 0.0, 6.0, 6.0], 0xffffff)
            };
            mask(&mut world, user, Mask::new(node));
            let content: Vec<_> = (0..6)
                .map(|y| world.rect(user, [0.0, y as f32, 8.0, 1.0], 0xff0000))
                .collect();
            let scene = &mut world.scene;
            scene.set_render_group(content[1], true).unwrap();
            let options = CacheOptions::default();
            scene.set_cache(content[2], Some(options)).unwrap();
            scene.set_blend(content[4], BlendMode::Negation).unwrap();
            let layer = world.add(user, RenderLayer::new());
            world.scene.add_child(root, content[5]).unwrap();
            world.scene.attach_to_layer(layer, content[5]).unwrap();
            world.filter(content[3], [AlphaFilter::new(1.0).filter()]);
            let options = CaptureOptions {
                antialias,
                ..image(8, 6)
            };
            let shown = rows(&world.capture_with(&options).await);
            let (red, mixed) = if in_stencil {
                ("RRBBRRBB", "??BB??BB")
            } else {
                ("RRRRRRBB", "??????BB")
            };
            let mixed = mixed.replace('?', &rows_of_negation(&shown));
            assert_eq!(shown, [red, red, red, red, mixed.as_str(), red]);
        }
    }
}

/// If all of its content has passes of its own, nothing of a mask is left either.
async fn masks_of_passes_leave_nothing_behind(backend: Backends) {
    for is_filter in [false, true] {
        let mut world = World::new(backend).await;
        let root = world.root;
        for y in 0..2 {
            let user = world.container(root, 0.0, 0.0);
            let square = world.rect(user, [0.0, y as f32, 8.0, 1.0], 0xff0000);
            if y == 1 && is_filter {
                world.filter(square, [AlphaFilter::new(1.0).filter()]);
            } else if y == 1 {
                world
                    .scene
                    .set_blend(square, BlendMode::Difference)
                    .unwrap();
            }
            let node = sides(&mut world, root, 3.0);
            mask(&mut world, user, Mask::new(node));
        }
        world.rect(root, [0.0, 2.0, 8.0, 1.0], 0x0000ff);
        let shown = rows(&world.capture(8, 3).await);
        assert_eq!(shown, ["RR..RR..", "RR..RR..", "BBBBBBBB"], "{is_filter}");
    }
}

/// Something that is drawn in a pass of its own, and what comes before and after it, which has other masks. Filters can
/// begin their last pass themselves.
async fn filters_and_their_neighbors_have_their_own_masks(backend: Backends) {
    const OWN_PASS: PipeId = PipeId("own pass");
    let own_pass = FilterProgram::Pipe {
        pipe: OWN_PASS,
        parameters: Payload::new(0.0_f32),
    };
    let filters = [AlphaFilter::new(1.0).filter(), Filter::new(own_pass)];
    for (filter, is_rect) in filters.iter().flat_map(|f| [(f, false), (f, true)]) {
        for antialias in [false, true] {
            let mut world = World::new(backend).await;
            let extensions = world.renderer.extensions();
            extensions.add_filter(OWN_PASS, Show::new("texel"));
            let root = world.root;
            let node = if is_rect {
                let left = if antialias { 1.0 } else { 0.6 };
                world.rect(root, [left, 0.0, 2.0 - left, 5.0], 0xffffff)
            } else {
                sides(&mut world, root, 5.0)
            };
            let add = |world: &mut World, y: f32, color, is_masked: bool, is_filtered: bool| {
                let user = world.container(root, 0.0, y);
                let square = world.rect(user, [0.0, 0.0, 8.0, 1.0], color);
                if is_filtered {
                    world.filter(square, [filter.clone()]);
                }
                if is_masked {
                    mask(world, user, Mask::new(node));
                }
            };
            add(&mut world, 0.0, 0x00ff00, false, true);
            add(&mut world, 1.0, 0xff0000, true, true);
            add(&mut world, 2.0, 0xff0000, true, true);
            add(&mut world, 3.0, 0x00ff00, false, true);
            add(&mut world, 4.0, 0xff0000, true, false);
            add(&mut world, 5.0, 0x0000ff, false, false);
            let options = CaptureOptions {
                antialias,
                ..image(8, 6)
            };
            let shown = rows(&world.capture_with(&options).await);
            let red = if is_rect { ".R......" } else { "RR..RR.." };
            assert_eq!(shown, ["GGGGGGGG", red, red, "GGGGGGGG", red, "BBBBBBBB"]);
        }
    }
}

/// In PixiJS, filters have no effect on what follows after these, see docs/DEVIATIONS.md.
async fn filters_go_on_after_textures_of_others(backend: Backends) {
    for has_mask in [false, true] {
        let mut world = World::new(backend).await;
        let user = world.container(world.root, 0.0, 0.0);
        world.filter(user, [AlphaFilter::new(0.5).filter()]);
        let first = world.rect(user, [0.0, 0.0, 4.0, 1.0], 0xff0000);
        if has_mask {
            let node = world.rect(world.root, [0.0, 0.0, 4.0, 1.0], 0xffffff);
            let options = Mask {
                method: Some(MaskMethod::Alpha),
                ..Mask::new(node)
            };
            mask(&mut world, first, options);
        } else {
            let options = CacheOptions::default();
            world.scene.set_cache(first, Some(options)).unwrap();
        }
        world.rect(user, [4.0, 0.0, 3.0, 1.0], 0xff0000);
        assert_eq!(rows(&world.capture(8, 1).await), ["rrrrrrr."]);
    }
}

/// Masks within a mask count wherever they are.
async fn masks_in_groups_can_have_masks(backend: Backends) {
    for is_group in [false, true] {
        let mut world = World::new(backend).await;
        let root = world.root;
        let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
        let node = world.container(root, 0.0, 0.0);
        let inner = world.container(node, 0.0, 0.0);
        world.scene.set_render_group(inner, is_group).unwrap();
        // They cover each other, so the stencil cannot just count them.
        for area in [[0.0, 0.0, 6.0, 1.0], [1.0, 0.0, 7.0, 1.0]] {
            let shape = world.rect(inner, area, 0xffffff);
            let hole = sides(&mut world, root, 1.0);
            mask(&mut world, shape, Mask::new(hole));
        }
        mask(&mut world, square, Mask::new(node));
        world.rect(root, [0.0, 1.0, 8.0, 1.0], 0x0000ff);
        let shown = rows(&world.capture(8, 2).await);
        assert_eq!(shown, ["RR..RR..", "BBBBBBBB"], "{is_group}");
    }
}

/// What the mode leaves on the background, whatever that is.
fn rows_of_negation(shown: &[String]) -> String {
    let name = shown[4].chars().next().unwrap();
    assert_ne!(name, 'B');
    name.to_string()
}

/// The place of a mask that is in another render group, or in a cached one, is its own.
async fn masks_can_be_in_other_groups(backend: Backends) {
    for node_is_sprite in [false, true] {
        for [user_group, mask_group, cached] in
            [0, 1, 2, 3, 5, 7].map(|bits| [1, 2, 4].map(|bit| bits & bit != 0))
        {
            let mut world = World::new(backend).await;
            let root = world.root;
            let near = world.container(root, 1.0, 0.0);
            let far = world.container(root, 3.0, 0.0);
            let square = world.rect(near, [0.0, 0.0, 6.0, 1.0], 0xff0000);
            let node = if node_is_sprite {
                let picture = white(&mut world, 2);
                world.add(far, Sprite::new(picture))
            } else {
                world.rect(far, [0.0, 0.0, 2.0, 1.0], 0xffffff)
            };
            let scene = &mut world.scene;
            scene.set_render_group(near, user_group).unwrap();
            scene.set_render_group(far, mask_group).unwrap();
            if cached {
                scene
                    .set_cache(near, Some(CacheOptions::default()))
                    .unwrap();
            }
            mask(&mut world, square, Mask::new(node));
            assert_eq!(rows(&world.capture(8, 1).await), ["...RR..."]);
            world.scene.set_position(far, [4.0, 0.0]).unwrap();
            if cached {
                world.scene.update_cache(near).unwrap();
            }
            assert_eq!(rows(&world.capture(8, 1).await), ["....RR.."]);
            world.scene.set_position(near, [0.0, 0.0]).unwrap();
            if cached {
                world.scene.update_cache(near).unwrap();
            }
            assert_eq!(rows(&world.capture(8, 1).await), ["....RR.."]);
        }
    }
}

async fn masks_can_be_changed_at_any_time(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    let shape = sides(&mut world, root, 1.0);
    let picture = white(&mut world, 3);
    let sprite = world.add(root, Sprite::new(picture));
    let block = world.rect(root, [5.0, 0.0, 3.0, 1.0], 0xffffff);
    let hidden = [shape, sprite, block];
    let uses = [
        (Some(shape), "RR..RR.."),
        (Some(sprite), "RRR....."),
        (Some(block), ".....RRR"),
        (None, "RRRRRRRR"),
    ];
    for first in uses {
        for second in uses {
            for (node, expected) in [first, second] {
                world.scene.set_mask(square, node.map(Mask::new)).unwrap();
                for other in hidden {
                    let is_used = Some(other) == node;
                    world.scene.set_visible(other, is_used).unwrap();
                }
                assert_eq!(rows(&world.capture(8, 1).await), [expected]);
            }
        }
    }
    mask(&mut world, square, Mask::new(shape));
    world.scene.set_visible(shape, true).unwrap();
    world.capture(8, 1).await;
    world.scene.destroy(shape).unwrap();
    assert_eq!(rows(&world.capture(8, 1).await), ["RRRRRRRR"]);
}

/// With transparent edges around the picture, as in a spritesheet.
async fn masks_know_what_was_trimmed(backend: Backends) {
    let mut world = World::new(backend).await;
    let square = world.rect(world.root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    let pixels = [GREEN, WHITE, WHITE, GREEN];
    let id = texture(&mut world.scene.textures, 4, &pixels);
    let frame = TextureFrame {
        frame: Some(Rectangle::new(1.0, 0.0, 2.0, 1.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 6.0, 1.0)),
        trim: Some(Rectangle::new(3.0, 0.0, 2.0, 1.0)),
        ..TextureFrame::default()
    };
    let sprite = world.add(world.root, Sprite::new(Texture::new(id, frame)));
    mask(&mut world, square, Mask::new(sprite));
    assert_eq!(rows(&world.capture(8, 1).await), ["...RR..."]);
    world.scene.set_scale(sprite, [-1.0, 1.0]).unwrap();
    world.scene.set_position(sprite, [6.0, 0.0]).unwrap();
    assert_eq!(rows(&world.capture(8, 1).await), [".RR....."]);
}

/// The edges of a mask are smooth wherever the samples of the target are, also after a filter interrupted the pass.
async fn smooth_masks_survive_filters(backend: Backends) {
    let shown = async |is_filtered: bool| {
        let mut world = World::new(backend).await;
        let root = world.root;
        world.rect(root, [0.0, 0.0, 32.0, 32.0], 0x0000ff);
        let user = world.container(root, 0.0, 0.0);
        world.rect(user, [0.0, 0.0, 32.0, 10.0], 0xff0000);
        let middle = world.rect(user, [0.0, 10.0, 32.0, 12.0], 0xff0000);
        if is_filtered {
            world.filter(middle, [AlphaFilter::new(1.0).filter()]);
        }
        world.rect(user, [0.0, 22.0, 32.0, 10.0], 0xff0000);
        let node = circle(&mut world, root, 16.0, 16.0, 13.0);
        mask(&mut world, user, Mask::new(node));
        world.capture_with(&smooth(32)).await
    };
    let (plain, filtered) = (shown(false).await, shown(true).await);
    let pairs = plain.pixels.iter().zip(&filtered.pixels);
    assert_eq!(pairs.filter(|(a, b)| a.abs_diff(**b) > 1).count(), 0);
    let mut reds = plain.pixels.iter().step_by(4);
    assert!(reds.any(|red| (60..200).contains(red)));
}

fn half_masked(world: &mut World) -> NodeId {
    let content = world.rect(world.root, [0.0, 0.0, 32.0, 32.0], 0xff0000);
    // Not a single rectangle, so that it is not a scissor.
    let halves = [
        ([0.0, 0.0, 16.0, 16.0], 0xffffff),
        ([0.0, 16.0, 16.0, 16.0], 0xffffff),
    ];
    let node = world.rects(world.root, &halves);
    mask(world, content, Mask::new(node));
    content
}

/// The red half and the empty one.
#[track_caller]
fn assert_half(shown: &rpixi_core::interface::CapturedImage) {
    assert_eq!(pixel(shown, 8, 16), RED);
    assert_eq!(pixel(shown, 24, 16), [0; 4]);
}

/// Ported from PixiJS v8.24.0 src/rendering/mask/stencil/__tests__/StencilMaskPipe.test.ts:
/// "should track the mask stack and stencil state per render target",
/// "should restore each render target's own stencil state when switching between them"
async fn targets_have_their_own_stencil(backend: Backends) {
    let mut world = World::new(backend).await;
    let content = half_masked(&mut world);
    let node = world.scene.mask(content);
    let targets = [(); 2].map(|()| world.target(32, 32));
    for _ in 0..3 {
        for id in targets {
            world.render_to(id).unwrap();
            assert_half(&world.read(id).await);
        }
    }
    for _ in 0..2 {
        world.scene.set_mask(content, node).unwrap();
        world.render_to(targets[0]).unwrap();
        world.scene.set_mask(content, None).unwrap();
        world.scene.set_visible(node.unwrap().node, false).unwrap();
        world.render_to(targets[1]).unwrap();
        world.scene.set_visible(node.unwrap().node, true).unwrap();
        assert_half(&world.read(targets[0]).await);
        let shown = world.read(targets[1]).await;
        assert_eq!([8, 24].map(|x| pixel(&shown, x, 16)), [RED; 2]);
    }
}

/// "should keep masking into a surviving render texture after another one is destroyed",
/// "should free the tracked state with the backend object when a caller-owned target is destroyed"
async fn targets_come_and_go_with_their_stencil(backend: Backends) {
    let mut world = World::new(backend).await;
    let content = half_masked(&mut world);
    let node = world.scene.mask(content).unwrap().node;
    let first = world.target(32, 32);
    world.render_to(first).unwrap();
    let before = world.renderer.stats().live_textures;
    let second = world.target(32, 32);
    world.render_to(second).unwrap();
    world.scene.textures.destroy(second);
    world.render_to(first).unwrap();
    assert_half(&world.read(first).await);
    assert_eq!(world.renderer.stats().live_textures, before);

    let next = world.target(32, 32);
    world.scene.set_mask(content, None).unwrap();
    world.scene.set_visible(node, false).unwrap();
    world.render_to(next).unwrap();
    let shown = world.read(next).await;
    assert_eq!([8, 24].map(|x| pixel(&shown, x, 16)), [RED; 2]);
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/gpu/__tests__/GpuRenderTargetAdaptor.test.ts:
/// "should set up a depth/stencil texture added after the target was built",
/// "should keep storing msaa depth/stencil unless the colour texture is marked transient"
async fn targets_can_get_a_stencil_later(backend: Backends) {
    for antialias in [false, true] {
        let mut world = World::new(backend).await;
        let content = half_masked(&mut world);
        let node = world.scene.mask(content);
        world.scene.set_mask(content, None).unwrap();
        world.scene.set_visible(node.unwrap().node, false).unwrap();
        let descriptor = TextureDescriptor {
            antialias,
            ..TextureDescriptor::new(32, 32)
        };
        let id = world.scene.textures.create_target(descriptor).unwrap();
        world.render_to(id).unwrap();
        assert_eq!(pixel(&world.read(id).await, 24, 16), RED);
        world.scene.set_mask(content, node).unwrap();
        world.scene.set_visible(node.unwrap().node, true).unwrap();
        // A filter within the mask opens the target again.
        for is_filtered in [false, true] {
            let filter = is_filtered.then(|| AlphaFilter::new(1.0).filter());
            world.filter(content, filter);
            world.render_to(id).unwrap();
            assert_half(&world.read(id).await);
        }
    }
}

/// Two containers, each with a square and a sprite of another size as its mask.
fn siblings(world: &mut World, sizes: [u32; 2]) -> [NodeId; 2] {
    sizes.map(|size| {
        let panel = world.container(world.root, 0.0, 0.0);
        world.rect(panel, [0.0, 0.0, 8.0, 1.0], 0xff0000);
        let picture = white(world, size);
        let node = world.add(panel, Sprite::new(picture));
        mask(world, panel, Mask::new(node));
        panel
    })
}

/// Ported from PixiJS v8.24.0 src/rendering/mask/alpha/__tests__/AlphaMaskPipe.test.ts:
/// "should give each sibling sprite mask its own pooled effect within a frame",
/// "should reuse pooled effects across frames"
async fn siblings_have_their_own_masks(backend: Backends) {
    let mut world = World::new(backend).await;
    let [_, second] = siblings(&mut world, [4, 6]);
    world.scene.set_position(second, [0.0, 1.0]).unwrap();
    let mut live = Vec::new();
    for _ in 0..4 {
        let shown = rows(&world.capture(8, 2).await);
        assert_eq!(shown, ["RRRR....", "RRRRRR.."]);
        let stats = world.renderer.stats();
        live.push((stats.live_textures, stats.live_buffers));
    }
    assert_eq!(live[1], live[3]);
}

/// "should release the mask bindings when the pooled effect returns to the pool",
/// "should survive destroying a texture source that was used as a sprite mask",
/// "should survive a mask texture destroyed while still assigned to the mask sprite",
/// "should survive a mask texture destroyed and replaced between frames",
/// "should not overwrite a user sprite texture when the pooled effect is reused to render a mask"
async fn pictures_of_masks_can_go(backend: Backends) {
    let mut world = World::new(backend).await;
    let content = world.rect(world.root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    let first = white(&mut world, 4);
    let sprite = world.add(world.root, Sprite::new(first));
    mask(&mut world, content, Mask::new(sprite));
    assert_eq!(rows(&world.capture(8, 1).await), ["RRRR...."]);
    let before = world.renderer.stats().live_textures;

    // Nothing of the mask is left, and nothing keeps its texture.
    world.scene.textures.destroy(first);
    for _ in 0..2 {
        let shown = rows(&world.capture(8, 1).await);
        assert_eq!(shown, ["........"]);
    }
    assert!(world.renderer.stats().live_textures < before);

    let second = white(&mut world, 6);
    let view = world.scene.view_mut::<Sprite>(sprite).unwrap();
    view.set_texture(second);
    for _ in 0..2 {
        assert_eq!(rows(&world.capture(8, 1).await), ["RRRRRR.."]);
    }

    world.scene.set_mask(content, None).unwrap();
    world.scene.destroy(sprite).unwrap();
    world.scene.textures.destroy(second);
    let shape = world.rect(world.root, [0.0, 0.0, 2.0, 1.0], 0xff0000);
    let options = Mask {
        method: Some(MaskMethod::Alpha),
        ..Mask::new(shape)
    };
    mask(&mut world, content, options);
    assert_eq!(rows(&world.capture(8, 1).await), ["RR......"]);
    assert_eq!(world.renderer.gpu().take_errors(), [""; 0]);
}

/// Everything that a mask needs belongs to one device: its textures, its stencil and its pipelines.
async fn masks_are_there_after_a_loss(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    let other = world.rect(root, [0.0, 1.0, 8.0, 1.0], 0xff0000);
    let shape = sides(&mut world, root, 1.0);
    let picture = white(&mut world, 3);
    let sprite = world.add(root, Sprite::new(picture));
    world.scene.set_position(sprite, [0.0, 1.0]).unwrap();
    mask(&mut world, square, Mask::new(shape));
    mask(&mut world, other, Mask::new(sprite));
    for moment in 0..12 {
        let shown = rows(&world.capture(8, 2).await);
        assert_eq!(shown, ["RR..RR..", "RRR....."], "{moment}");
        replace_device(&mut world, moment).await;
    }
    assert_eq!(world.renderer.gpu().take_errors(), [""; 0]);
}

/// What is outside of a mask cannot be seen, hit, or measured.
async fn questions_respect_masks(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let user = world.container(root, 0.0, 0.0);
    world.rect(user, [0.0, 0.0, 8.0, 8.0], 0xff0000);
    let node = world.rect(root, [2.0, 3.0, 4.0, 2.0], 0xffffff);
    mask(&mut world, user, Mask::new(node));
    let shown = world.capture(8, 8).await;
    let bounds = world.scene.global_bounds(user).unwrap().rectangle();
    for y in 0..8 {
        for x in 0..8 {
            let place = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            let is_shown = pixel(&shown, x, y) == RED;
            assert_eq!(bounds.contains(place.x, place.y), is_shown);
        }
    }
}

/// A blurred square is cut off at the edges of its mask, whether it is a scissor or not.
async fn filters_end_at_the_mask(backend: Backends) {
    for node_is_rect in [true, false] {
        let mut world = World::new(backend).await;
        let root = world.root;
        let square = world.rect(root, [8.0, 8.0, 16.0, 16.0], 0xff0000);
        world.filter(square, [BlurFilter::new(4.0).filter()]);
        let node = if node_is_rect {
            world.rect(root, [0.0, 0.0, 8.0, 32.0], 0xffffff)
        } else {
            sides(&mut world, root, 32.0)
        };
        mask(&mut world, square, Mask::new(node));
        let shown = world.capture(32, 32).await;
        let alpha = |x| pixel(&shown, x, 16)[3];
        assert!(alpha(5) > 0);
        assert_eq!(alpha(9), 0);
        assert_eq!(alpha(3) > 0, node_is_rect);
    }
}

/// A mask that does nothing at the end of a frame leaves nothing for the next one.
async fn empty_content_needs_no_mask(backend: Backends) {
    let mut world = World::new(backend).await;
    let root = world.root;
    let user = world.add(root, NodeKind::Container);
    let shape = sides(&mut world, root, 1.0);
    mask(&mut world, user, Mask::new(shape));
    world.rect(root, [0.0, 0.0, 8.0, 1.0], 0x0000ff);
    assert_eq!(rows(&world.capture(8, 1).await), ["BBBBBBBB"]);
    assert_eq!(world.renderer.stats().draw_calls, 1);

    // The same between something else and the next mask.
    let user = world.add(root, NodeKind::Container);
    mask(&mut world, user, Mask::new(shape));
    let square = world.rect(root, [0.0, 0.0, 8.0, 1.0], 0xff0000);
    mask(&mut world, square, Mask::new(shape));
    assert_eq!(rows(&world.capture(8, 1).await), ["RRBBRRBB"]);
    assert_eq!(world.renderer.stats().draw_calls, 4);
}

on_all_backends!(
    every_kind_of_node_can_be_a_mask,
    alpha_masks_read_one_channel,
    colors_of_groups_do_not_change_masks,
    masks_that_miss_hide_everything,
    masks_can_be_hidden_by_their_own,
    masks_can_be_nested,
    masks_can_be_nested_deeply,
    masks_can_have_masks,
    masks_of_masks_can_be_inverse_sprites,
    scissors_can_be_nested,
    masks_are_rounded_like_what_they_hide,
    content_can_be_cut_by_polygons,
    polygons_move_with_their_node,
    alpha_masks_look_like_the_sprite,
    masks_of_passes_leave_nothing_behind,
    filters_and_their_neighbors_have_their_own_masks,
    filters_go_on_after_textures_of_others,
    sprites_without_size_hide_everything,
    colors_of_alpha_masks_count,
    masks_in_groups_can_have_masks,
    alpha_masks_keep_their_scale_mode,
    color_masks_and_masks_get_along,
    color_masks_apply_to_what_has_its_own_passes,
    masks_cost_as_little_as_possible,
    masks_know_where_the_target_begins,
    scissors_cover_the_same_as_shapes,
    masks_apply_to_what_has_its_own_passes,
    masks_can_be_in_other_groups,
    masks_can_be_changed_at_any_time,
    masks_know_what_was_trimmed,
    smooth_masks_survive_filters,
    targets_have_their_own_stencil,
    targets_come_and_go_with_their_stencil,
    targets_can_get_a_stencil_later,
    siblings_have_their_own_masks,
    pictures_of_masks_can_go,
    masks_are_there_after_a_loss,
    questions_respect_masks,
    filters_end_at_the_mask,
    empty_content_needs_no_mask,
);
