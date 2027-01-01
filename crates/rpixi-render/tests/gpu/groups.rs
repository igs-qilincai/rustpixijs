//! Render groups, sections, and how long the renderer keeps what belongs to them.

use std::rc::Rc;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, CacheOptions, CaptureOptions, ContractError, ElementDesc, ElementKey,
    InstructionWriter, NodeState, Payload, RenderFrame, RenderGroup, RenderGroupId, Renderer,
    Revision, ScaleMode, SectionKind, TextureDescriptor, TextureFormat,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;
use rpixi_render::{GenerateTextureOptions, RendererOptions};

use crate::harness::*;
use crate::meshes;

const RED_COLOR: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN_COLOR: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE_COLOR: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

const fn at(x: f32, y: f32) -> Matrix {
    Matrix::new(1.0, 0.0, 0.0, 1.0, x, y)
}

/// Adds a group that the root shows between a blue quad and a white one.
fn between(stage: &mut Stage, group: RenderGroup) -> RenderGroupId {
    let id = stage.builder.groups.insert(group);
    let node = stage.builder.node();
    stage.write(|writer| {
        writer.begin_node(node);
        writer.element(&colored(0, [0.0, 0.0, 4.0, 1.0], BLUE_COLOR))?;
        writer.group(id);
        writer.element(&colored(1, [3.0, 0.0, 1.0, 1.0], [1.0; 4]))
    });
    id
}

async fn groups_have_their_own_transform_and_color(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let outer = between(
        &mut stage,
        RenderGroup {
            transform: at(1.0, 0.0),
            tint: [255, 0, 0],
            ..RenderGroup::default()
        },
    );
    let inner = stage.builder.groups.insert(RenderGroup {
        transform: at(2.0, 0.0),
        alpha: 0.5,
        ..RenderGroup::default()
    });
    let nodes = [(); 2].map(|()| stage.builder.node());
    let white = |x| colored(0, [x, 0.0, 1.0, 1.0], [1.0; 4]);
    stage.write_group(outer, |writer| {
        draw(writer, nodes[0], &[white(0.0)])?;
        writer.group(inner);
        Ok(())
    });
    stage.write_group(inner, |writer| draw(writer, nodes[1], &[white(-1.0)]));
    // As the interface says, the transform of the inner group is relative to the root.
    let shown = stage.capture(4, 1).await;
    assert_eq!(rows(&shown)[0].replace('?', "x"), "BxBW");
    assert_near(pixel(&shown, 1, 0), [255, 128, 128, 255], 2);

    stage.group(inner).transform = at(3.0, 0.0);
    stage.group(inner).alpha = 1.0;
    assert_eq!(rows(&stage.capture(4, 1).await), ["BRWW"]);
    assert_eq!(stage.renderer.stats().draw_calls, 4);
}

/// Draw calls of a group that stays the same are recorded. What they depend on can still change.
async fn groups_can_be_drawn_in_new_places(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let [many, one] = [(); 2].map(|()| stage.builder.groups.insert(RenderGroup::default()));
    let [first, isolated, second] = [(); 3].map(|()| stage.builder.node());
    let row = |y: f32| {
        // Each has a blend mode of its own, and so a draw call.
        let element = move |x: u8| ElementDesc {
            blend: [BlendMode::Add, BlendMode::Normal][usize::from(x % 2)],
            ..colored(x.into(), [x.into(), y, 1.0, 1.0], RED_COLOR)
        };
        (0..10).map(element).collect::<Vec<_>>()
    };
    stage.write_group(many, |writer| {
        draw(writer, first, &row(0.0))?;
        writer.begin_node(NodeState {
            alpha: 0.5,
            ..isolated
        });
        writer.begin_section(SectionKind::Isolated {
            blend: BlendMode::Normal,
        })?;
        for element in row(1.0) {
            writer.element(&element)?;
        }
        writer.end_section()
    });
    let set = &mut stage.group(many).instructions;
    let (index, _) = set.sections_with_index().next().unwrap();
    set.set_section_bounds(index, Bounds::new(0.0, 0.0, 10.0, 2.0), Bounds::default());
    stage.write_group(one, |writer| {
        let green = colored(0, [0.0, 0.0, 1.0, 2.0], GREEN_COLOR);
        draw(writer, second, &[green])
    });
    let place = |stage: &mut Stage, groups: &[RenderGroupId]| {
        stage.write(|writer| {
            for group in groups {
                writer.group(*group);
            }
            Ok(())
        });
    };

    place(&mut stage, &[many, one]);
    for _ in 0..3 {
        let shown = rows(&stage.capture(10, 2).await);
        assert_eq!(shown, ["GRRRRRRRRR", "Grrrrrrrrr"]);
        assert_eq!(stage.renderer.stats().draw_calls, 22);
    }
    // The uniforms of the group are now behind those of the other one.
    stage.group(many).transform = at(1.0, 0.0);
    place(&mut stage, &[one, many]);
    for _ in 0..3 {
        let shown = rows(&stage.capture(10, 2).await);
        assert_eq!(shown, ["GRRRRRRRRR", "Grrrrrrrrr"]);
    }
    stage.group(many).alpha = 0.5;
    assert_eq!(rows(&stage.capture(9, 1).await), ["Grrrrrrrr"]);

    // Another kind of target.
    let options = CaptureOptions {
        antialias: true,
        ..image(9, 1)
    };
    for _ in 0..3 {
        assert_eq!(rows(&stage.capture_with(&options).await), ["Grrrrrrrr"]);
        assert_eq!(rows(&stage.capture(9, 1).await), ["Grrrrrrrr"]);
    }
}

/// What the draw calls of a group need can change while the group itself stays the same.
async fn recorded_groups_follow_what_is_around_them(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let [many, other] = [(); 2].map(|()| stage.builder.groups.insert(RenderGroup::default()));
    let [usual, isolated, last, red] = [(); 4].map(|()| stage.builder.node());
    let row = |y: f32| {
        // Each has a blend mode of its own, and so a draw call.
        let element = move |x: u8| ElementDesc {
            blend: [BlendMode::Add, BlendMode::Normal][usize::from(x % 2)],
            ..colored(x.into(), [x.into(), y, 1.0, 1.0], [1.0; 4])
        };
        (0..10).map(element).collect::<Vec<_>>()
    };
    let everywhere = Bounds::new(0.0, 0.0, 10.0, 2.0);
    stage.write_group(many, |writer| {
        draw(writer, usual, &row(0.0))?;
        writer.begin_node(isolated);
        writer.begin_section(SectionKind::Isolated {
            blend: BlendMode::Normal,
        })?;
        for element in row(1.0) {
            writer.element(&element)?;
        }
        writer.end_section()
    });
    let set = &mut stage.group(many).instructions;
    let (index, _) = set.sections_with_index().next().unwrap();
    set.set_section_bounds(index, everywhere.clone(), Bounds::default());
    stage.write_group(other, |writer| {
        draw(writer, last, &[colored(0, [20.0, 0.0, 1.0, 1.0], [1.0; 4])])
    });
    let white = ["WWWWWWWWWW"; 2];

    // The second row needs uniforms without the alpha of the group. If that is 1, both rows use the same. With the other
    // group before this one, always one of the two places stays the same.
    for alpha in [1.0, 0.5, 1.0, 0.5] {
        stage.group(many).alpha = alpha;
        stage.write(|writer| {
            if alpha == 1.0 {
                writer.group(other);
            }
            writer.group(many);
            Ok(())
        });
        for _ in 0..3 {
            let expected = if alpha == 1.0 {
                white
            } else {
                ["wwwwwwwwww"; 2]
            };
            assert_eq!(rows(&stage.capture(10, 2).await), expected);
        }
    }
    stage.group(many).alpha = 1.0;

    for is_red in [false, true, false, true] {
        stage.write(|writer| {
            if is_red {
                writer.begin_node(red);
                writer.begin_section(SectionKind::ColorMask {
                    channels: [true, false, false, true],
                })?;
            }
            writer.group(many);
            if is_red {
                writer.end_section()?;
            }
            Ok(())
        });
        let set = &mut stage.root().instructions;
        let sections: Vec<_> = set.sections_with_index().map(|(index, _)| index).collect();
        for index in sections {
            set.set_section_bounds(index, everywhere.clone(), Bounds::default());
        }
        for _ in 0..3 {
            let shown = rows(&stage.capture(10, 2).await);
            assert_eq!(shown[0], if is_red { "RRRRRRRRRR" } else { white[0] });
        }
    }

    // So many groups need a larger buffer for their uniforms.
    for (count, x) in [(1, 0.0), (2_000, 1.0), (2_000, 2.0)] {
        stage.group(many).transform = at(x, 0.0);
        stage.write(|writer| {
            writer.group(many);
            for _ in 0..count {
                writer.group(other);
            }
            Ok(())
        });
        for _ in 0..3 {
            let shown = rows(&stage.capture(10, 2).await);
            let empty = ".".repeat(x as usize);
            assert_eq!(shown[1], empty.clone() + &white[1][empty.len()..]);
        }
    }

    stage.group(many).transform = Matrix::IDENTITY;
    stage.write(|writer| {
        writer.group(many);
        Ok(())
    });
    let targets = [TextureFormat::Rgba8Unorm, TextureFormat::Bgra8Unorm].map(|format| {
        let descriptor = TextureDescriptor {
            format,
            ..TextureDescriptor::new(10, 2)
        };
        stage.builder.textures.create_target(descriptor).unwrap()
    });
    for _ in 0..4 {
        for target in targets {
            stage.render_to(target, Some([0.0; 4]), None).unwrap();
            assert_eq!(rows(&stage.read(target).await), white);
        }
    }
}

async fn cached_groups_are_textures(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = between(
        &mut stage,
        RenderGroup {
            cache: Some(CacheOptions {
                scale_mode: ScaleMode::Nearest,
                ..CacheOptions::default()
            }),
            bounds: Bounds::new(0.0, 0.0, 2.0, 1.0),
            transform: at(1.0, 0.0),
            ..RenderGroup::default()
        },
    );
    let node = stage.builder.node();
    let fill = |stage: &mut Stage, color| {
        stage.write_group(id, |writer| {
            let both = colored(0, [0.0, 0.0, 2.0, 1.0], color);
            draw(
                writer,
                node,
                &[both, colored(1, [1.0, 0.0, 1.0, 1.0], RED_COLOR)],
            )
        });
    };
    fill(&mut stage, GREEN_COLOR);
    assert_eq!(rows(&stage.capture(4, 1).await), ["BGRW"]);
    let (passes, textures) = (
        stage.renderer.stats().passes,
        stage.renderer.stats().live_textures,
    );

    // Neither the content nor moving it is a reason to draw it again.
    fill(&mut stage, RED_COLOR);
    stage.group(id).transform = at(0.0, 0.0);
    assert_eq!(rows(&stage.capture(4, 1).await), ["GRBW"]);
    assert_eq!(stage.renderer.stats().passes, passes - 1);
    // The parts do not show through each other.
    stage.group(id).alpha = 0.5;
    let shown = stage.capture(4, 1).await;
    assert_near(pixel(&shown, 0, 0), [0, 128, 127, 255], 1);
    assert_near(pixel(&shown, 1, 0), [128, 0, 127, 255], 1);

    stage.group(id).alpha = 1.0;
    stage.group(id).cache.as_mut().unwrap().revision = Revision::next();
    assert_eq!(rows(&stage.capture(4, 1).await), ["RRBW"]);
    assert_eq!(stage.renderer.stats().passes, passes);

    // Without the option it is an ordinary group again, and its texture is freed.
    stage.group(id).cache = None;
    fill(&mut stage, GREEN_COLOR);
    assert_eq!(rows(&stage.capture(4, 1).await), ["GRBW"]);
    stage.capture(4, 1).await;
    assert!(stage.renderer.stats().live_textures < textures);
}

/// A pixel drawn by a pipe.
fn red_mesh(writer: &mut InstructionWriter, x: f32) -> Result<(), ContractError> {
    let source = meshes::source(meshes::PLAIN);
    let mesh = meshes::flat(&source, [x, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], RED_COLOR);
    writer.custom(
        ElementKey(100),
        meshes::ID,
        BlendMode::Normal,
        Payload::new(mesh),
    )
}

/// The texture covers whole units and whole pixels, and is drawn again for another resolution.
async fn cached_groups_have_whole_pixels(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let cached = |stage: &mut Stage, bounds, resolution, elements: &[ElementDesc<'_>]| {
        let id = stage.builder.groups.insert(RenderGroup {
            bounds,
            cache: Some(CacheOptions {
                resolution,
                scale_mode: ScaleMode::Nearest,
                ..CacheOptions::default()
            }),
            ..RenderGroup::default()
        });
        stage.write_group(id, |writer| draw(writer, node, elements));
        stage.write(|writer| {
            writer.group(id);
            Ok(())
        });
    };
    // The bounds become 0 to 2.
    let elements = [
        colored(0, [0.25, 0.0, 0.4, 1.0], RED_COLOR),
        colored(1, [0.65, 0.0, 1.1, 1.0], GREEN_COLOR),
    ];
    cached(
        &mut stage,
        Bounds::new(0.25, 0.0, 1.75, 1.0),
        None,
        &elements,
    );
    assert_eq!(rows(&stage.capture(3, 1).await), ["RG."]);

    // One and a half pixels become two, but only the part inside of the bounds is shown.
    let elements = [
        colored(0, [0.0, 0.0, 2.0, 2.0], RED_COLOR),
        colored(1, [2.0, 0.0, 6.0, 2.0], GREEN_COLOR),
        colored(2, [0.0, 2.0, 2.0, 6.0], BLUE_COLOR),
        colored(3, [2.0, 2.0, 6.0, 6.0], [1.0; 4]),
    ];
    cached(
        &mut stage,
        Bounds::new(0.0, 0.0, 3.0, 3.0),
        Some(0.5),
        &elements,
    );
    let expected = ["RRG..", "RRG..", "BBW..", ".....", "....."];
    assert_eq!(rows(&stage.capture(5, 5).await), expected);

    // Details that only show with two pixels per unit.
    let elements = [
        colored(0, [0.0, 0.0, 0.5, 1.0], RED_COLOR),
        colored(1, [0.5, 0.0, 0.5, 1.0], GREEN_COLOR),
    ];
    cached(&mut stage, Bounds::new(0.0, 0.0, 1.0, 1.0), None, &elements);
    stage.capture(1, 1).await;
    let mut frame = RenderFrame {
        resolution: 2.0,
        ..stage.builder.frame()
    };
    let shown = stage.renderer.capture(&mut frame, &image(3, 1)).await;
    assert_eq!(rows(&shown.unwrap()), ["RG."]);

    // More pixels than a texture can have.
    let max = stage.renderer.gpu().max_texture_size() as f32;
    let elements = [
        colored(0, [0.0, 0.0, 2.0 * max, 4.0], RED_COLOR),
        colored(1, [2.0 * max, 0.0, 2.0 * max, 4.0], GREEN_COLOR),
    ];
    cached(
        &mut stage,
        Bounds::new(0.0, 0.0, 4.0 * max, 4.0),
        None,
        &elements,
    );
    let options = CaptureOptions {
        transform: Some(Matrix::new(max.recip(), 0.0, 0.0, 0.25, 0.0, 0.0)),
        ..image(4, 1)
    };
    assert_eq!(rows(&stage.capture_with(&options).await), ["RRGG"]);
}

async fn cached_groups_are_blended_as_a_whole(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let id = between(
        &mut stage,
        RenderGroup {
            blend: BlendMode::Add,
            cache: Some(CacheOptions::default()),
            bounds: Bounds::new(0.0, 0.0, 1.0, 1.0),
            ..RenderGroup::default()
        },
    );
    let green = colored(0, [0.0, 0.0, 1.0, 1.0], GREEN_COLOR);
    stage.write_group(id, |writer| draw(writer, node, &[green]));
    // The first time with the texture that was just drawn, then with the one from before.
    for _ in 0..2 {
        let shown = stage.capture(4, 1).await;
        assert_eq!(pixel(&shown, 0, 0), [0, 255, 255, 255]);
        assert_eq!(pixel(&shown, 1, 0), BLUE);
    }
}

async fn textures_of_cached_groups_are_freed(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let id = between(
        &mut stage,
        RenderGroup {
            cache: Some(CacheOptions::default()),
            bounds: Bounds::new(0.0, 0.0, 1.0, 1.0),
            ..RenderGroup::default()
        },
    );
    let green = colored(0, [0.0, 0.0, 1.0, 1.0], GREEN_COLOR);
    stage.write_group(id, |writer| draw(writer, node, &[green]));
    assert_eq!(rows(&stage.capture(4, 1).await), ["GBBW"]);
    let textures = stage.renderer.stats().live_textures;
    // Each size needs another one.
    for size in [30.0, 5.0, 100.0] {
        let group = stage.group(id);
        group.bounds = Bounds::new(0.0, 0.0, size, size);
        group.cache.as_mut().unwrap().revision = Revision::next();
        assert_eq!(rows(&stage.capture(4, 1).await), ["GBBW"]);
        assert_eq!(stage.renderer.stats().live_textures, textures);
    }
    stage.write(|writer| draw(writer, node, &[green]));
    stage.builder.groups.remove(id).unwrap();
    assert_eq!(rows(&stage.capture(4, 1).await), ["G..."]);
    assert_eq!(stage.renderer.stats().live_textures, textures - 1);
}

/// PixiJS takes textures with powers of two as sizes. What is larger than its content fades at the right and the bottom.
async fn cached_groups_fade_like_in_pixi(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    for (size, last) in [(3.0, 191_u8), (4.0, 255), (5.0, 191)] {
        let id = stage.builder.groups.insert(RenderGroup {
            bounds: Bounds::new(0.0, 0.0, size, size),
            transform: Matrix::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0),
            cache: Some(CacheOptions::default()),
            ..RenderGroup::default()
        });
        let all = [0.0, 0.0, size, size];
        stage.write_group(id, |writer| {
            draw(writer, node, &[colored(0, all, [1.0; 4])])
        });
        stage.write(|writer| {
            writer.group(id);
            Ok(())
        });
        let shown = stage.capture(12, 12).await;
        let end = 2 * size as u32;
        for (x, y, alpha) in [
            (0, 0, 255),
            (end - 2, end - 2, 255),
            (end - 1, 0, last),
            (0, end - 1, last),
            (end, 0, 0),
            (0, end, 0),
        ] {
            let alpha_shown = pixel(&shown, x, y)[3];
            assert!(
                alpha.abs_diff(alpha_shown) <= 2,
                "{size}: {alpha_shown} at {x}, {y}"
            );
        }
    }
}

/// The texture ends with a whole pixel, but nothing is shown outside of the bounds. Less than half of a pixel at the end
/// stays empty, with antialiasing too.
async fn cached_groups_end_with_their_bounds(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    // 3.75 and 1.25 pixels. Each one is 3.2 on the target.
    let cases = [
        (3.0, false, "RRRRRRRRRRRR.."),
        (1.0, false, "RRR..........."),
        (1.0, true, "RRR..........."),
    ];
    for (size, antialias, expected) in cases {
        let id = stage.builder.groups.insert(RenderGroup {
            bounds: Bounds::new(0.0, 0.0, size, size),
            transform: Matrix::new(4.0, 0.0, 0.0, 4.0, 0.0, 0.0),
            cache: Some(CacheOptions {
                resolution: Some(1.25),
                antialias: Some(antialias),
                scale_mode: ScaleMode::Nearest,
                ..CacheOptions::default()
            }),
            ..RenderGroup::default()
        });
        let red = colored(0, [0.0, 0.0, size, size], RED_COLOR);
        stage.write_group(id, |writer| draw(writer, node, &[red]));
        stage.write(|writer| {
            writer.group(id);
            Ok(())
        });
        let shown = rows(&stage.capture(14, 14).await);
        let filled = expected.matches('R').count();
        for (y, row) in shown.iter().enumerate() {
            let empty = "..............";
            assert_eq!(row, if y < filled { expected } else { empty }, "row {y}");
        }
    }
}

/// A cached group gets its texture before it is known whether anybody sees it. Its content comes when somebody does.
async fn caches_wait_in_hidden_sections(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let around = stage.builder.node();
    let cached = stage.builder.groups.insert(RenderGroup {
        cache: Some(CacheOptions::default()),
        ..RenderGroup::default()
    });
    for (alpha, width, expected) in [(0.0, 1.0, "...."), (0.0, 1.0, "...."), (1.0, 2.0, "GG..")] {
        stage.group(cached).bounds = Bounds::new(0.0, 0.0, width, 1.0);
        let green = colored(0, [0.0, 0.0, width, 1.0], GREEN_COLOR);
        stage.write_group(cached, |writer| draw(writer, node, &[green]));
        stage.write(|writer| {
            writer.begin_node(NodeState { alpha, ..around });
            writer.begin_section(SectionKind::Isolated {
                blend: BlendMode::Normal,
            })?;
            writer.group(cached);
            writer.end_section()
        });
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, Bounds::new(0.0, 0.0, 4.0, 1.0), Bounds::default());
        assert_eq!(rows(&stage.capture(4, 1).await), [expected]);
        let passes = if alpha == 0.0 { 1 } else { 3 };
        assert_eq!(stage.renderer.stats().passes, passes);
    }
}

/// The tint and the alpha of a cached group apply to its texture, and not once more to what is in it.
async fn cached_groups_have_their_colors_once(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let bounds = Bounds::new(0.0, 0.0, 2.0, 1.0);
    let inner = stage.builder.groups.insert(RenderGroup {
        bounds: bounds.clone(),
        ..RenderGroup::default()
    });
    let cached = stage.builder.groups.insert(RenderGroup {
        bounds,
        tint: [128, 255, 0],
        alpha: 0.5,
        cache: Some(CacheOptions::default()),
        ..RenderGroup::default()
    });
    let white = |x| colored(0, [x, 0.0, 1.0, 1.0], [1.0; 4]);
    stage.write_group(inner, |writer| draw(writer, node, &[white(1.0)]));
    stage.write_group(cached, |writer| {
        draw(writer, node, &[white(0.0)])?;
        writer.group(inner);
        Ok(())
    });
    stage.write(|writer| {
        writer.group(cached);
        Ok(())
    });
    let shown = stage.capture(2, 1).await;
    for x in 0..2 {
        assert_near(pixel(&shown, x, 0), [128, 255, 0, 128], 1);
    }
}

/// Transforms outside of a cached group move its texture, not what is in it.
async fn cached_groups_can_contain_others(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let nodes = [(); 3].map(|()| stage.builder.node());
    let cached = RenderGroup {
        cache: Some(CacheOptions {
            scale_mode: ScaleMode::Nearest,
            ..CacheOptions::default()
        }),
        bounds: Bounds::new(0.0, 0.0, 2.0, 1.0),
        transform: at(1.0, 0.0),
        ..RenderGroup::default()
    };
    let outer = stage.builder.groups.insert(cached);
    let inner = stage.builder.groups.insert(RenderGroup {
        transform: at(1.0, 0.0),
        ..RenderGroup::default()
    });
    let dot = |color| [colored(0, [0.0, 0.0, 1.0, 1.0], color)];
    stage.write_group(inner, |writer| draw(writer, nodes[0], &dot(BLUE_COLOR)));
    stage.write_group(outer, |writer| {
        draw(writer, nodes[1], &dot(RED_COLOR))?;
        writer.group(inner);
        Ok(())
    });
    stage.write(|writer| {
        draw(writer, nodes[2], &dot(GREEN_COLOR))?;
        writer.group(outer);
        Ok(())
    });
    let again = |stage: &mut Stage| {
        stage.group(outer).cache.as_mut().unwrap().revision = Revision::next();
    };
    let options = GenerateTextureOptions::new(Rectangle::new(1.0, 0.0, 2.0, 1.0));
    let mut frame = stage.builder.frame();
    let id = stage.renderer.generate_texture(&mut frame, &options);
    assert_eq!(rows(&stage.read(id.unwrap()).await), ["RB"]);
    assert_eq!(rows(&stage.capture(5, 1).await), ["GRB.."]);
    again(&mut stage);
    let moved = CaptureOptions {
        transform: Some(at(1.0, 0.0)),
        ..image(5, 1)
    };
    assert_eq!(rows(&stage.capture_with(&moved).await), [".GRB."]);
    assert_eq!(rows(&stage.capture(5, 1).await), ["GRB.."]);
    again(&mut stage);
    stage.root().transform = at(2.0, 0.0);
    assert_eq!(rows(&stage.capture(5, 1).await), ["..GRB"]);
}

async fn customs_in_cached_groups_move_with_the_texture(backend: Backends) {
    let mut stage = meshes::stage(backend).await;
    let nodes = [(); 2].map(|()| stage.builder.node());
    let group = stage.builder.groups.insert(RenderGroup {
        cache: Some(CacheOptions {
            scale_mode: ScaleMode::Nearest,
            ..CacheOptions::default()
        }),
        bounds: Bounds::new(0.0, 0.0, 2.0, 1.0),
        transform: at(2.0, 0.0),
        ..RenderGroup::default()
    });
    stage.write_group(group, |writer| {
        draw(
            writer,
            nodes[0],
            &[colored(0, [0.0, 0.0, 1.0, 1.0], GREEN_COLOR)],
        )?;
        red_mesh(writer, 1.0)
    });
    stage.write(|writer| {
        writer.begin_node(nodes[1]);
        writer.group(group);
        Ok(())
    });
    assert_eq!(rows(&stage.capture(5, 1).await), ["..GR."]);
}

async fn isolated_sections_are_drawn_as_one(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let nodes = [(); 2].map(|()| stage.builder.node());
    let faded = NodeState {
        alpha: 0.5,
        transform: at(1.0, 0.0),
        ..nodes[1]
    };
    for (blend, expected) in [
        (BlendMode::Normal, [[127, 128, 0, 255], [255, 0, 0, 255]]),
        (BlendMode::Add, [[255, 128, 0, 255], [255, 0, 0, 255]]),
    ] {
        stage.write(|writer| {
            draw(
                writer,
                nodes[0],
                &[colored(0, [0.0, 0.0, 4.0, 1.0], RED_COLOR)],
            )?;
            writer.begin_node(faded);
            writer.begin_section(SectionKind::Isolated { blend })?;
            // Only the last one of both is visible, although the node is half transparent.
            writer.element(&colored(0, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]))?;
            writer.element(&colored(1, [0.0, 0.0, 1.0, 1.0], GREEN_COLOR))?;
            writer.end_section()
        });
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, Bounds::new(1.0, 0.0, 2.0, 1.0), Bounds::default());
        let shown = stage.capture(4, 1).await;
        assert_near(pixel(&shown, 1, 0), expected[0], 1);
        assert_near(pixel(&shown, 2, 0), expected[1], 0);
    }
}

/// Another node inside of the section keeps its alpha and that of the group. Only sets that were written by hand can
/// contain such a thing.
async fn isolated_sections_only_replace_the_alpha_of_their_own_node(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let nodes = [(); 2].map(|()| stage.builder.node());
    let red = |key, x| colored(key, [x, 0.0, 1.0, 1.0], RED_COLOR);
    stage.root().alpha = 0.5;
    for (alpha, expected, passes) in [(0.5, [64, 32, 64, 0], 2), (0.0, [0; 4], 1)] {
        let own = NodeState { alpha, ..nodes[0] };
        stage.write(|writer| {
            writer.begin_node(own);
            let blend = BlendMode::Normal;
            writer.begin_section(SectionKind::Isolated { blend })?;
            writer.element(&red(0, 0.0))?;
            draw(writer, nodes[1], &[red(0, 1.0)])?;
            writer.end_node();
            writer.element(&red(1, 2.0))?;
            writer.end_section()
        });
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, Bounds::new(0.0, 0.0, 3.0, 1.0), Bounds::default());
        let shown = stage.capture(4, 1).await;
        for (x, expected) in (0..).zip(expected) {
            let alpha = pixel(&shown, x, 0)[3];
            assert!(alpha.abs_diff(expected) <= 1, "{alpha} at {x}");
        }
        // What nobody can see gets no texture.
        assert_eq!(stage.renderer.stats().passes, passes);
    }
}

/// The alpha of the node and of the group belongs to the whole section.
async fn customs_in_isolated_sections_fade_with_them(backend: Backends) {
    let mut stage = meshes::stage(backend).await;
    let opaque = stage.builder.node();
    let half = NodeState {
        alpha: 0.5,
        ..opaque
    };
    for (node, group_alpha) in [(half, 1.0), (opaque, 0.5)] {
        stage.root().alpha = group_alpha;
        stage.write(|writer| {
            writer.begin_node(node);
            let blend = BlendMode::Normal;
            writer.begin_section(SectionKind::Isolated { blend })?;
            writer.element(&colored(0, [0.0, 0.0, 1.0, 1.0], RED_COLOR))?;
            red_mesh(writer, 1.0)?;
            writer.end_section()
        });
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, Bounds::new(0.0, 0.0, 2.0, 1.0), Bounds::default());
        assert_eq!(rows(&stage.capture(3, 1).await), ["rr."]);
    }
    // What else is in the section has its own alpha.
    let child = NodeState {
        alpha: 0.5,
        ..stage.builder.node()
    };
    stage.root().alpha = 1.0;
    stage.write(|writer| {
        writer.begin_node(opaque);
        let blend = BlendMode::Normal;
        writer.begin_section(SectionKind::Isolated { blend })?;
        writer.begin_node(child);
        red_mesh(writer, 0.0)?;
        writer.end_node();
        writer.end_section()
    });
    let set = &mut stage.root().instructions;
    let (index, _) = set.sections_with_index().next().unwrap();
    set.set_section_bounds(index, Bounds::new(0.0, 0.0, 1.0, 1.0), Bounds::default());
    assert_near(pixel(&stage.capture(1, 1).await, 0, 0), [255, 0, 0, 128], 1);

    // Outside of the section, both apply.
    stage.root().alpha = 0.5;
    stage.write(|writer| {
        writer.begin_node(half);
        red_mesh(writer, 0.0)
    });
    assert_near(pixel(&stage.capture(1, 1).await, 0, 0), [255, 0, 0, 64], 1);
}

async fn customs_have_the_tint_of_their_group(backend: Backends) {
    let mut stage = meshes::stage(backend).await;
    let node = NodeState {
        tint: [255, 255, 0],
        ..stage.builder.node()
    };
    let area = [0.0, 0.0, 1.0, 1.0];
    let white = meshes::flat(
        &meshes::source(meshes::PLAIN),
        area,
        0.0,
        &[0.0; 2],
        [1.0; 4],
    );
    stage.root().tint = [255, 0, 255];
    stage.write(|writer| {
        writer.begin_node(node);
        let payload = Payload::new(white);
        writer.custom(ElementKey(0), meshes::ID, BlendMode::Normal, payload)
    });
    assert_eq!(rows(&stage.capture(1, 1).await), ["R"]);
}

/// A frame often has several calls with other roots, so not being drawn is no reason to forget a group.
async fn groups_are_kept_while_they_exist(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let nodes = [(); 2].map(|()| stage.builder.node());
    let red = colored(0, [0.0, 0.0, 1.0, 1.0], RED_COLOR);
    stage.write(|writer| draw(writer, nodes[0], &[red]));
    let other = stage.builder.groups.insert(RenderGroup::default());
    let green = colored(0, [0.0, 0.0, 1.0, 1.0], GREEN_COLOR);
    stage.write_group(other, |writer| draw(writer, nodes[1], &[green]));

    let root = stage.builder.root();
    for round in 0..3 {
        for (root, expected) in [(root, "R"), (other, "G")] {
            let mut frame = RenderFrame {
                root,
                ..stage.builder.frame()
            };
            let shown = stage
                .renderer
                .capture(&mut frame, &image(1, 1))
                .await
                .unwrap();
            assert_eq!(rows(&shown), [expected]);
            if round > 0 {
                assert_eq!(
                    stage.renderer.stats().uploaded_bytes,
                    0,
                    "{round} {expected}"
                );
            }
        }
    }
    stage.capture(1, 1).await;
    let buffers = stage.renderer.stats().live_buffers;
    stage.builder.groups.remove(other).unwrap();
    stage.capture(1, 1).await;
    assert!(stage.renderer.stats().live_buffers < buffers);
    assert_eq!(stage.renderer.stats().uploaded_bytes, 0);
}

async fn regions_become_textures(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let elements = [
        colored(0, [2.0, 1.0, 1.0, 1.0], RED_COLOR),
        colored(1, [3.0, 1.0, 1.0, 1.0], GREEN_COLOR),
    ];
    stage.write(|writer| draw(writer, node, &elements));
    let options = GenerateTextureOptions {
        resolution: Some(2.0),
        ..GenerateTextureOptions::new(Rectangle::new(2.0, 1.0, 2.0, 1.0))
    };
    let mut frame = stage.builder.frame();
    let id = stage
        .renderer
        .generate_texture(&mut frame, &options)
        .unwrap();
    assert_eq!(rows(&stage.read(id).await), ["RRGG", "RRGG"]);
    let descriptor = stage.builder.textures.get(id).unwrap().descriptor();
    assert_eq!((descriptor.width, descriptor.height), (4, 2));
    assert_eq!(descriptor.resolution, 2.0);

    // The size is cut off in units, and then rounded in pixels.
    for (size, resolution, expected) in [
        ([19.0, 10.0], 0.5, (10, 5)),
        ([10.6, 9.99], 1.0, (10, 9)),
        ([10.6, 9.99], 2.0, (20, 18)),
        ([3.0, 5.0], 1.5, (5, 8)),
        ([0.4, 1.0], 2.0, (1, 2)),
        ([2.0, 40.0], 0.1, (1, 4)),
    ] {
        let options = GenerateTextureOptions {
            resolution: Some(resolution),
            ..GenerateTextureOptions::new(Rectangle::new(0.0, 0.0, size[0], size[1]))
        };
        let mut frame = stage.builder.frame();
        let id = stage.renderer.generate_texture(&mut frame, &options);
        let descriptor = stage.builder.textures.get(id.unwrap()).unwrap();
        let descriptor = descriptor.descriptor();
        let pixels = (descriptor.width, descriptor.height);
        assert_eq!(pixels, expected, "{size:?} {resolution}");
    }

    // The resolution of the screen is the default.
    stage.renderer.resize(8.0, 6.0, 3.0);
    let options = GenerateTextureOptions::new(Rectangle::new(2.0, 1.0, 2.0, 1.0));
    let mut frame = stage.builder.frame();
    let id = stage.renderer.generate_texture(&mut frame, &options);
    let shown = stage.read(id.unwrap()).await;
    assert_eq!(rows(&shown), ["RRRGGG"; 3]);
    stage.renderer.resize(8.0, 6.0, 1.0);

    // Nothing at all still makes a pixel, but too much is an error and leaves no texture behind.
    let count = stage.builder.textures.len();
    let empty = GenerateTextureOptions::new(Rectangle::new(0.0, 0.0, 0.0, 0.0));
    let mut frame = stage.builder.frame();
    let id = stage.renderer.generate_texture(&mut frame, &empty).unwrap();
    assert_eq!(rows(&stage.read(id).await), ["."]);
    let huge = GenerateTextureOptions::new(Rectangle::new(0.0, 0.0, 1e9, f32::NAN));
    let mut frame = stage.builder.frame();
    assert!(stage.renderer.generate_texture(&mut frame, &huge).is_err());
    assert_eq!(stage.builder.textures.len(), count + 1);
}

async fn idle_resources_are_freed(backend: Backends) {
    let clock = ManualClock::default();
    let mut stage = Stage::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(60_000.0),
        ..options(backend)
    })
    .await;
    let kept = texture(&mut stage.builder.textures, 1, &[RED]);
    let idle = texture(&mut stage.builder.textures, 1, &[GREEN]);
    let node = stage.builder.node();
    let show = |stage: &mut Stage, textures: &[_]| {
        let elements: Vec<_> = (0..)
            .zip(textures)
            .map(|(index, id)| sprite(index, [index as f32, 0.0, 1.0, 1.0], *id))
            .collect();
        stage.write(|writer| draw(writer, node, &elements));
    };
    show(&mut stage, &[kept, idle]);
    assert_eq!(rows(&stage.capture(2, 1).await), ["RG"]);
    let live = stage.renderer.stats().live_textures;
    show(&mut stage, &[kept]);
    for _ in 0..3 {
        clock.advance(31_000.0);
        assert_eq!(rows(&stage.capture(2, 1).await), ["R."]);
        assert_eq!(stage.renderer.stats().texture_uploads, 0);
    }
    assert!(stage.renderer.stats().live_textures < live);
    // It comes back by itself.
    show(&mut stage, &[kept, idle]);
    assert_eq!(rows(&stage.capture(2, 1).await), ["RG"]);
    assert_eq!(stage.renderer.stats().texture_uploads, 1);
}

/// Nobody could draw their content again.
async fn idle_targets_are_kept(backend: Backends) {
    let clock = ManualClock::default();
    let mut stage = Stage::with(RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(60_000.0),
        ..options(backend)
    })
    .await;
    let library = &mut stage.builder.textures;
    let id = library.create_target(TextureDescriptor::new(1, 1)).unwrap();
    stage.render_to(id, Some(GREEN_COLOR), None).unwrap();
    for _ in 0..3 {
        clock.advance(100_000.0);
        assert_eq!(rows(&stage.capture(1, 1).await), ["."]);
    }
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 1.0, 1.0], id)]));
    assert_eq!(rows(&stage.capture(1, 1).await), ["G"]);
}

/// Neither takes the changes away from the other.
async fn renderers_can_share_a_scene(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let mut other = open(backend).await;
    let id = texture(&mut stage.builder.textures, 1, &[RED]);
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 1.0, 1.0], id)]));
    let mut both = async |stage: &mut Stage, expected: &str| {
        assert_eq!(rows(&stage.capture(2, 1).await), [expected]);
        let mut frame = stage.builder.frame();
        let shown = other.capture(&mut frame, &image(2, 1)).await.unwrap();
        assert_eq!(rows(&shown), [expected]);
    };
    both(&mut stage, "R.").await;
    let whole = rpixi_core::interface::TextureRegion {
        width: 1,
        height: 1,
        ..Default::default()
    };
    stage.builder.textures.write(id, whole, &GREEN).unwrap();
    both(&mut stage, "G.").await;
    let set = &mut stage.root().instructions;
    set.begin_frame();
    let slot = set.element(0).unwrap().slot;
    set.set_node(slot, at(1.0, 0.0), [255; 3], 1.0, false);
    both(&mut stage, ".G").await;
}

async fn resolutions_only_change_the_size_in_pixels(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let half = colored(0, [0.5, 0.0, 1.0, 0.5], RED_COLOR);
    stage.write(|writer| draw(writer, node, &[half]));
    let mut frame = RenderFrame {
        resolution: 2.0,
        ..stage.builder.frame()
    };
    let shown = stage
        .renderer
        .capture(&mut frame, &image(4, 2))
        .await
        .unwrap();
    assert_eq!(rows(&shown), [".RR.", "...."]);
}

async fn vertices_can_snap_to_pixels(backend: Backends) {
    for whole_renderer in [false, true] {
        let mut stage = Stage::with(RendererOptions {
            round_pixels: whole_renderer,
            ..options(backend)
        })
        .await;
        let node = NodeState {
            transform: at(0.7, 0.3),
            round_pixels: !whole_renderer,
            ..stage.builder.node()
        };
        let id = texture(&mut stage.builder.textures, 2, &[RED, GREEN]);
        stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 2.0, 1.0], id)]));
        // Otherwise the edges would only be covered in part.
        let options = CaptureOptions {
            antialias: true,
            ..image(4, 2)
        };
        assert_eq!(rows(&stage.capture_with(&options).await), [".RG.", "...."]);
    }
}

/// Every cached group begins a texture with its own origin, which its children and siblings must not notice.
///
/// Ported from PixiJS v8.24.0 src/rendering/renderers/__tests__/GlobalUniformSystem.test.ts.
async fn cached_groups_can_be_nested(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let nodes = [(); 5].map(|()| stage.builder.node());
    let cached = |x, bounds: [f32; 2]| RenderGroup {
        cache: Some(CacheOptions {
            scale_mode: ScaleMode::Nearest,
            ..CacheOptions::default()
        }),
        bounds: Bounds::new(bounds[0], 0.0, bounds[1], 1.0),
        transform: at(x, 0.0),
        ..RenderGroup::default()
    };
    let groups = &mut stage.builder.groups;
    let outer = groups.insert(cached(2.0, [-1.0, 5.0]));
    let inner = groups.insert(cached(1.0, [-1.0, 1.0]));
    // Relative to the next cached group.
    let plain = groups.insert(RenderGroup {
        transform: at(3.0, 0.0),
        ..RenderGroup::default()
    });
    let dot = |x, color| [colored(0, [x, 0.0, 1.0, 1.0], color)];
    stage.write_group(inner, |writer| {
        draw(writer, nodes[0], &dot(-1.0, GREEN_COLOR))?;
        draw(writer, nodes[1], &dot(0.0, BLUE_COLOR))
    });
    stage.write_group(plain, |writer| draw(writer, nodes[2], &dot(0.0, [1.0; 4])));
    stage.write_group(outer, |writer| {
        draw(writer, nodes[3], &dot(-1.0, RED_COLOR))?;
        writer.group(inner);
        writer.group(plain);
        writer.element(&colored(1, [4.0, 0.0, 1.0, 1.0], RED_COLOR))
    });
    stage.write(|writer| {
        writer.begin_node(nodes[4]);
        writer.group(outer);
        writer.element(&dot(7.0, BLUE_COLOR)[0])
    });
    assert_eq!(rows(&stage.capture(8, 1).await), [".RGB.WRB"]);
    let live = stage.renderer.stats().live_buffers;

    // Alpha only counts for the group and what it contains.
    stage.group(inner).alpha = 0.0;
    stage.group(outer).cache.as_mut().unwrap().revision = Revision::next();
    assert_eq!(rows(&stage.capture(8, 1).await), [".R...WRB"]);
    stage.group(inner).alpha = 1.0;
    stage.group(outer).cache.as_mut().unwrap().revision = Revision::next();
    assert_eq!(rows(&stage.capture(8, 1).await), [".RGB.WRB"]);
    assert_eq!(stage.renderer.stats().live_buffers, live);
}

async fn sections_can_protect_channels(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let white = |key, x| colored(key, [x, 0.0, 1.0, 1.0], [1.0; 4]);
    let channels = |on: [bool; 4]| SectionKind::ColorMask { channels: on };
    stage.write(|writer| {
        draw(writer, node, &[white(0, 0.0)])?;
        writer.begin_section(channels([true, false, false, true]))?;
        writer.element(&white(1, 1.0))?;
        // Only what both allow, which is alpha.
        writer.begin_section(channels([false, true, true, true]))?;
        writer.element(&white(2, 2.0))?;
        writer.end_section()?;
        writer.element(&white(3, 3.0))?;
        writer.end_section()?;
        writer.element(&white(4, 4.0))
    });
    assert_eq!(rows(&stage.capture(5, 1).await), ["WRKRW"]);
}

on_all_backends!(
    cached_groups_can_be_nested,
    sections_can_protect_channels,
    groups_have_their_own_transform_and_color,
    groups_can_be_drawn_in_new_places,
    recorded_groups_follow_what_is_around_them,
    cached_groups_are_textures,
    caches_wait_in_hidden_sections,
    cached_groups_end_with_their_bounds,
    cached_groups_fade_like_in_pixi,
    cached_groups_have_their_colors_once,
    cached_groups_have_whole_pixels,
    cached_groups_are_blended_as_a_whole,
    textures_of_cached_groups_are_freed,
    isolated_sections_only_replace_the_alpha_of_their_own_node,
    customs_have_the_tint_of_their_group,
    idle_targets_are_kept,
    cached_groups_can_contain_others,
    customs_in_cached_groups_move_with_the_texture,
    isolated_sections_are_drawn_as_one,
    customs_in_isolated_sections_fade_with_them,
    groups_are_kept_while_they_exist,
    regions_become_textures,
    idle_resources_are_freed,
    renderers_can_share_a_scene,
    resolutions_only_change_the_size_in_pixels,
    vertices_can_snap_to_pixels,
);
