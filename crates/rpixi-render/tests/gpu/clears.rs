//! Clearing in the middle of a frame, like `renderer.clear` of PixiJS in a render container.
//!
//! Ported from PixiJS v8.24.0 tests/visual/scenes/container/custom-render.scene.ts and the parts about
//! clearing in src/rendering/renderers/__tests__/RenderTargetSystem.test.ts.

use std::collections::HashMap;

use rpixi_core::color::Color;
use rpixi_core::interface::{
    AlphaMode, BlendMode, Custom, ElementKey, Payload, PipeId, RenderError, State,
    TextureDescriptor, TextureId,
};
use rpixi_core::math::Matrix;
use rpixi_render::registry::{Clear, CustomItem, CustomPipe, DrawPass, PipeContext, TargetInfo};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;
use crate::meshes::*;

const CLEAR: PipeId = PipeId("clear");
const OPAQUE_BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

struct Order {
    clear: Clear,
    is_declared: bool,
}

struct ClearPipe;

impl CustomPipe for ClearPipe {
    fn clears(&self, custom: &Custom) -> bool {
        custom.payload.get::<Order>().unwrap().is_declared
    }

    fn prepare(
        &mut self,
        _: &mut PipeContext<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        item: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        let order = item.custom.payload.get::<Order>().unwrap();
        pass.clear(ctx, &order.clear)
    }

    fn reset(&mut self) {}
}

const STENCIL: PipeId = PipeId("stencil");

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Stencil {
    /// Counts up everywhere, without a color.
    Raise,
    /// Red where the stencil is not 0.
    Show,
}

#[derive(Default)]
struct StencilPipe(HashMap<(Stencil, u32), wgpu::RenderPipeline>);

impl CustomPipe for StencilPipe {
    fn uses_depth(&self, _: &Custom) -> bool {
        true
    }

    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        let what = *item.custom.payload.get::<Stencil>().unwrap();
        let face = match what {
            Stencil::Raise => wgpu::StencilFaceState {
                pass_op: wgpu::StencilOperation::IncrementClamp,
                ..wgpu::StencilFaceState::IGNORE
            },
            Stencil::Show => wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::NotEqual,
                ..wgpu::StencilFaceState::IGNORE
            },
        };
        let device = ctx.gpu.device();
        self.0
            .entry((what, target.sample_count))
            .or_insert_with(|| {
                let source = "
                @vertex
                fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
                    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
                    return vec4f(corner * 4.0 - 1.0, 0.5, 1.0);
                }

                @fragment
                fn fs_main() -> @location(0) vec4f {
                    return vec4f(1.0, 0.0, 0.0, 1.0);
                }";
                let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: None,
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: None,
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: None,
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: target.depth_stencil.map(|format| wgpu::DepthStencilState {
                        format,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Always),
                        stencil: wgpu::StencilState {
                            front: face,
                            back: face,
                            read_mask: 0xff,
                            write_mask: 0xff,
                        },
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: target.sample_count,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: None,
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: target.format,
                            blend: None,
                            write_mask: match what {
                                Stencil::Raise => wgpu::ColorWrites::empty(),
                                Stencil::Show => wgpu::ColorWrites::ALL,
                            },
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            });
        Ok(())
    }

    fn draw(
        &mut self,
        _: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        let what = *item.custom.payload.get::<Stencil>().unwrap();
        pass.set_pipeline(&self.0[&(what, target.sample_count)]);
        pass.draw(0..3, 0..1);
        Ok(())
    }

    fn reset(&mut self) {
        self.0.clear();
    }
}

enum Item {
    Mesh(Mesh),
    Stencil(Stencil),
    Clear(Clear),
    Undeclared(Clear),
}

async fn clearing_stage(backend: Backends) -> Stage {
    let mut stage = stage(backend).await;
    stage.renderer.extensions().add_pipe(CLEAR, ClearPipe);
    let pipe = StencilPipe::default();
    stage.renderer.extensions().add_pipe(STENCIL, pipe);
    stage
}

fn write(stage: &mut Stage, items: Vec<Item>) {
    let node = stage.builder.node();
    stage.write(|writer| {
        writer.begin_node(node);
        for (key, item) in (0..).zip(items) {
            let (pipe, payload) = match item {
                Item::Mesh(mesh) => (ID, Payload::new(mesh)),
                Item::Stencil(what) => (STENCIL, Payload::new(what)),
                Item::Clear(clear) => {
                    let is_declared = true;
                    (CLEAR, Payload::new(Order { clear, is_declared }))
                }
                Item::Undeclared(clear) => {
                    let is_declared = false;
                    (CLEAR, Payload::new(Order { clear, is_declared }))
                }
            };
            writer.custom(ElementKey(key), pipe, BlendMode::Normal, payload)?;
        }
        Ok(())
    });
}

fn target_of(stage: &mut Stage, size: u32, antialias: bool) -> TextureId {
    let descriptor = TextureDescriptor {
        antialias,
        ..TextureDescriptor::new(size, size)
    };
    stage.builder.textures.create_target(descriptor).unwrap()
}

async fn everything_is_cleared_on_its_own(backend: Backends) {
    let mut stage = clearing_stage(backend).await;
    let plain = source(PLAIN);
    let layer = |x: f32, z, color| {
        let mesh = flat(&plain, [x, 0.0, 4.0, 4.0], z, &[0.0, 0.0], color);
        Item::Mesh(Mesh {
            state: State {
                depth_test: true,
                depth_write: true,
                ..State::default()
            },
            ..mesh
        })
    };
    let nothing = Clear::default();
    let color = Some(OPAQUE_BLUE);
    for antialias in [false, true] {
        let id = target_of(&mut stage, 4, antialias);
        for (clear, expected, passes) in [
            // Red is in front of green, as long as the depth is there.
            (nothing, "GGRR", 0),
            (Clear { color, ..nothing }, "GGBB", 1),
            (
                Clear {
                    depth: true,
                    ..nothing
                },
                "GGGG",
                1,
            ),
            (
                Clear {
                    stencil: true,
                    ..nothing
                },
                "GGRR",
                1,
            ),
            (Clear::all(OPAQUE_BLUE), "GGGG", 1),
            (Clear::all([0.0; 4]), "GGGG", 1),
        ] {
            let items = vec![
                layer(2.0, 0.2, OPAQUE_RED),
                Item::Clear(clear),
                layer(0.0, 0.8, OPAQUE_GREEN),
            ];
            write(&mut stage, items);
            stage.render_to(id, Some([1.0; 4]), None).unwrap();
            assert_eq!(stage.renderer.stats().passes, 1 + passes);
            assert_eq!(rows(&stage.read(id).await), [expected; 4], "{clear:?}");
            // Later calls continue with what the last pass left, and here green is not in front of itself.
            write(&mut stage, vec![layer(3.0, 0.9, [1.0; 4])]);
            stage.render_to(id, None, None).unwrap();
            assert_eq!(rows(&stage.read(id).await), [expected; 4], "{clear:?}");

            let items = vec![
                layer(2.0, 0.2, OPAQUE_RED),
                Item::Clear(clear),
                layer(0.0, 0.8, OPAQUE_GREEN),
            ];
            write(&mut stage, items);
            let mut options = image(4, 4);
            options.antialias = antialias;
            assert_eq!(rows(&stage.capture_with(&options).await), [expected; 4]);
        }
    }
}

/// One job contains more clears than Metal takes in a submission. The first color has to survive all of them.
async fn one_job_can_clear_many_times(backend: Backends) {
    let mut stage = clearing_stage(backend).await;
    let count = 2100;
    let stencil = Clear {
        stencil: true,
        ..Clear::default()
    };
    let mut items = vec![
        Item::Clear(Clear::all(OPAQUE_BLUE)),
        Item::Stencil(Stencil::Raise),
    ];
    items.extend((1..count).map(|_| Item::Clear(stencil)));
    items.push(Item::Stencil(Stencil::Show));
    write(&mut stage, items);
    let picture = stage.capture(1, 1).await;
    assert_eq!(stage.renderer.stats().passes, 1 + count);
    assert_eq!(rows(&picture), ["B"]);
}

/// Within a call and from one call to the next.
async fn the_stencil_stays_until_it_is_cleared(backend: Backends) {
    let mut stage = clearing_stage(backend).await;
    let nothing = Clear::default();
    let color = Some(OPAQUE_BLUE);
    let depth = Clear {
        depth: true,
        ..nothing
    };
    let stencil = Clear {
        stencil: true,
        ..nothing
    };
    for antialias in [false, true] {
        let id = target_of(&mut stage, 1, antialias);
        for (clear, expected) in [
            (nothing, "R"),
            (Clear { color, ..nothing }, "R"),
            (depth, "R"),
            (stencil, "."),
            (Clear::all(OPAQUE_BLUE), "B"),
        ] {
            let raise = || Item::Stencil(Stencil::Raise);
            let show = || Item::Stencil(Stencil::Show);
            write(&mut stage, vec![raise(), Item::Clear(clear), show()]);
            stage.render_to(id, Some([0.0; 4]), None).unwrap();
            assert_eq!(rows(&stage.read(id).await), [expected], "{clear:?}");

            write(&mut stage, vec![raise(), Item::Clear(clear)]);
            stage.render_to(id, Some([0.0; 4]), None).unwrap();
            write(&mut stage, vec![show()]);
            stage.render_to(id, None, None).unwrap();
            assert_eq!(rows(&stage.read(id).await), [expected], "{clear:?}");
            // A background clears the stencil too.
            stage.render_to(id, Some([0.0; 4]), None).unwrap();
            assert_eq!(rows(&stage.read(id).await), ["."], "{clear:?}");
        }
    }
}

/// Pipelines and bind groups are set again for whatever follows.
async fn drawing_goes_on_after_clearing(backend: Backends) {
    let mut stage = clearing_stage(backend).await;
    let nodes = [(); 2].map(|()| stage.builder.node());
    let clear = |color| {
        let order = Order {
            clear: Clear::all(color),
            is_declared: true,
        };
        Payload::new(order)
    };
    stage.write(|writer| {
        let red = colored(0, [0.0, 0.0, 4.0, 1.0], OPAQUE_RED);
        draw(writer, nodes[0], &[red])?;
        writer.custom(ElementKey(1), CLEAR, BlendMode::Normal, clear(OPAQUE_BLUE))?;
        writer.element(&colored(2, [1.0, 0.0, 1.0, 1.0], OPAQUE_GREEN))?;
        let half = clear([1.0, 0.0, 0.0, 0.5]);
        writer.custom(ElementKey(3), CLEAR, BlendMode::Normal, half)?;
        let white = colored(0, [2.0, 0.0, 1.0, 1.0], [1.0; 4]);
        draw(writer, nodes[1], &[white])
    });
    // The color is straight, like that of the background.
    assert_eq!(rows(&stage.capture(4, 1).await), ["rrWr"]);
    assert_eq!(stage.renderer.stats().passes, 3);
}

/// Straight colors are not premultiplied, neither when they are written nor when they are read.
async fn straight_targets_get_straight_colors(backend: Backends) {
    let mut stage = clearing_stage(backend).await;
    let color = [1.0, 0.6, 0.0, 0.5];
    for (alpha_mode, antialias) in [
        (AlphaMode::Straight, false),
        (AlphaMode::Straight, true),
        (AlphaMode::Premultiplied, false),
    ] {
        let descriptor = TextureDescriptor {
            alpha_mode,
            antialias,
            ..TextureDescriptor::new(1, 1)
        };
        let id = stage.builder.textures.create_target(descriptor).unwrap();
        for (background, items) in [
            (color, vec![]),
            (OPAQUE_BLUE, vec![Item::Clear(Clear::all(color))]),
        ] {
            write(&mut stage, items);
            stage.render_to(id, Some(background), None).unwrap();
            let shown = stage.read(id).await;
            assert_eq!(shown.pixels, [255, 153, 0, 128], "{alpha_mode:?}");
        }
        // Something that takes the pixels as they are.
        let node = stage.builder.node();
        let copy = sprite(0, [0.0, 0.0, 1.0, 1.0], id);
        stage.write(|writer| draw(writer, node, &[copy]));
        let shown = stage.capture(1, 1).await;
        assert_eq!(shown.pixels, [255, 153, 0, 128], "{alpha_mode:?}");
    }
}

async fn undeclared_clears_are_errors(backend: Backends) {
    let mut stage = clearing_stage(backend).await;
    let id = target_of(&mut stage, 1, false);
    write(&mut stage, vec![Item::Undeclared(Clear::all([1.0; 4]))]);
    let Err(RenderError::Gpu(reason)) = stage.render_to(id, None, None) else {
        panic!("it was cleared");
    };
    assert!(reason.contains("CustomPipe::clears"), "{reason}");
    // The renderer still works, and colors that are no numbers do no harm.
    let color = [f32::NAN, f32::INFINITY, -1.0, 1.0];
    write(&mut stage, vec![Item::Clear(Clear::all(color))]);
    stage.render_to(id, None, None).unwrap();
    write(&mut stage, vec![Item::Clear(Clear::all(OPAQUE_BLUE))]);
    assert_eq!(rows(&stage.capture(1, 1).await), ["B"]);
}

/// The background and everything before the container disappear, and the sprite after it stays.
async fn render_containers_can_clear_the_scene(backend: Backends) {
    let mut stage = clearing_stage(backend).await;
    let sprite_id = texture(&mut stage.builder.textures, 26, &[WHITE; 26 * 37]);
    let node = stage.builder.node();
    let green = Color::new("green").unwrap().to_array();
    stage.write(|writer| {
        let before = colored(0, [0.0, 0.0, 50.0, 50.0], OPAQUE_RED);
        draw(writer, node, &[before])?;
        let order = Order {
            clear: Clear::all(green),
            is_declared: true,
        };
        writer.custom(ElementKey(1), CLEAR, BlendMode::Normal, Payload::new(order))?;
        writer.element(&sprite(2, [51.0, 45.5, 26.0, 37.0], sprite_id))
    });
    let id = target_of(&mut stage, 128, true);
    let transform = Some(Matrix::IDENTITY);
    stage.render_to(id, Some([1.0; 4]), transform).unwrap();
    let shown = stage.read(id).await;
    for (x, y, expected) in [
        (0, 0, [0, 128, 0, 255]),
        (127, 127, [0, 128, 0, 255]),
        (50, 64, [0, 128, 0, 255]),
        (51, 64, WHITE),
        (76, 64, WHITE),
        (77, 64, [0, 128, 0, 255]),
        (64, 44, [0, 128, 0, 255]),
        (64, 83, [0, 128, 0, 255]),
    ] {
        assert_near(pixel(&shown, x, y), expected, 1);
    }
}

async fn explicit_clears_keep_each_attachments_load_and_color(backend: Backends) {
    use rpixi_core::interface::{
        AttachmentSet, ColorAttachment, RenderOptions, RenderTarget, Renderer,
    };
    let mut stage = clearing_stage(backend).await;
    for antialias in [false, true] {
        let [a, b, c] = [(); 3].map(|_| target_of(&mut stage, 1, antialias));
        write(&mut stage, vec![]);
        stage.render_to(b, Some(OPAQUE_BLUE), None).unwrap();
        let id = stage.builder.textures.create_attachment_set(AttachmentSet {
            colors: vec![
                ColorAttachment::new(a),
                ColorAttachment {
                    load: true,
                    ..ColorAttachment::new(b)
                },
                ColorAttachment {
                    clear_value: Some([1., 0., 0., 1.]),
                    ..ColorAttachment::new(c)
                },
            ],
            depth_stencil: None,
        });
        let options = RenderOptions {
            target: RenderTarget::attachments(id),
            clear: None,
            transform: None,
        };
        write(
            &mut stage,
            vec![Item::Clear(Clear {
                color: Some([0., 1., 0., 1.]),
                ..Default::default()
            })],
        );
        stage
            .renderer
            .render(&mut stage.builder.frame(), &options)
            .unwrap();
        for (color, expected) in [(a, "G"), (b, "B"), (c, "R")] {
            assert_eq!(rows(&stage.read(color).await), [expected]);
        }
    }
    assert!(stage.renderer.gpu().take_errors().is_empty());
}

on_all_backends!(
    explicit_clears_keep_each_attachments_load_and_color,
    everything_is_cleared_on_its_own,
    one_job_can_clear_many_times,
    the_stencil_stays_until_it_is_cleared,
    drawing_goes_on_after_clearing,
    straight_targets_get_straight_colors,
    undeclared_clears_are_errors,
    render_containers_can_clear_the_scene,
);
