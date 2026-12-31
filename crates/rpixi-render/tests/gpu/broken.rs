//! Input that makes no sense. Whatever it does to the picture, nothing may panic or hang, and the next good frame has to
//! be right.

use std::rc::Rc;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, CacheOptions, ElementDesc, ElementKey, Filter, FilterProgram, GeometryRef, Payload,
    PipeId, RenderError, RenderFrame, RenderGroup, RenderGroupId, RenderOptions, Renderer,
    SamplerStyle, SectionKind, TextureDescriptor,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::registry::{CustomItem, CustomPipe, DrawPass, PipeContext, TargetInfo};
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::meshes::*;

const ODD: [f32; 8] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::MAX,
    f32::MIN,
    f32::MIN_POSITIVE,
    0.0,
    -5.0,
];

/// Draws whatever the stage contains, which may fail, and then something simple with the same renderer.
async fn survives(stage: &mut Stage, what: &str) {
    for _ in 0..2 {
        let mut frame = stage.builder.frame();
        _ = stage.renderer.capture(&mut frame, &image(4, 4)).await;
    }
    let mut good = rpixi_core::interface::testing::FrameBuilder::new();
    let (root, node) = (good.root(), good.node());
    let red = colored(0, [1.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(good.write(root, |writer| draw(writer, node, &[red])), []);
    let shown = stage
        .renderer
        .capture(&mut good.frame(), &image(3, 1))
        .await;
    let shown = shown.unwrap_or_else(|error| panic!("after {what}: {error}"));
    assert_eq!(rows(&shown), [".R."], "after {what}");
}

async fn odd_numbers_do_no_harm(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    for odd in ODD {
        let node = rpixi_core::interface::NodeState {
            transform: Matrix::new(odd, 0.0, 1.0, odd, 0.0, odd),
            alpha: odd,
            ..stage.builder.node()
        };
        let positions = [[odd, 0.0], [1.0, odd], [odd, odd]];
        let uvs = [[odd; 2]; 3];
        let mesh = ElementDesc {
            geometry: GeometryRef::Mesh {
                positions: &positions,
                uvs: &uvs,
                indices: &[0, 1, 2, 2, 2, 2],
            },
            ..colored(1, [0.0; 4], [odd; 4])
        };
        let elements = [colored(0, [odd, odd, 1.0, odd], [odd; 4]), mesh];
        stage.write(|writer| draw(writer, node, &elements));
        survives(&mut stage, &format!("elements with {odd}")).await;

        let root = stage.root();
        root.transform = Matrix::new(odd, odd, 0.0, 1.0, odd, 0.0);
        root.alpha = odd;
        survives(&mut stage, &format!("a root with {odd}")).await;
        let root = stage.root();
        root.transform = Matrix::IDENTITY;
        root.alpha = 1.0;
    }
}

async fn odd_areas_do_no_harm(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let white = [colored(0, [0.0, 0.0, 2.0, 2.0], [1.0; 4])];
    for odd in ODD {
        for bounds in [
            Bounds::new(odd, odd, odd, odd),
            Bounds::new(0.0, 0.0, odd, 1.0),
            Bounds::new(odd, 0.0, 1.0, 1.0),
            Bounds::new(-1e9, -1e9, 1e9, 1e9),
            Bounds::default(),
        ] {
            // A cached group.
            let cached = stage.builder.groups.insert(RenderGroup {
                bounds: bounds.clone(),
                cache: Some(CacheOptions {
                    resolution: Some(odd),
                    ..CacheOptions::default()
                }),
                ..RenderGroup::default()
            });
            stage.write_group(cached, |writer| draw(writer, node, &white));
            stage.write(|writer| {
                writer.group(cached);
                Ok(())
            });
            survives(&mut stage, &format!("a cached group with {bounds:?}")).await;
            stage.group(cached).cache = Some(CacheOptions::default());
            survives(&mut stage, &format!("another one with {bounds:?}")).await;
            stage.builder.groups.remove(cached);

            // Filters, one of which nobody knows, and content that is drawn as one.
            let unknown = FilterProgram::Pipe {
                pipe: PipeId("nobody"),
                parameters: Payload::new(()),
            };
            let filter = Filter {
                padding: odd,
                blend_required: true,
                ..Filter::new(unknown)
            };
            let filters: Rc<[Filter]> = [filter].into();
            for kind in [
                SectionKind::Filter { filters },
                SectionKind::Isolated {
                    blend: rpixi_core::interface::BlendMode::Normal,
                },
            ] {
                stage.write(|writer| {
                    writer.begin_node(node);
                    writer.begin_section(kind.clone())?;
                    writer.element(&white[0])?;
                    writer.end_section()
                });
                let set = &mut stage.root().instructions;
                let (index, _) = set.sections_with_index().next().unwrap();
                set.set_section_bounds(index, bounds.clone(), bounds.clone());
                survives(&mut stage, &format!("a section with {bounds:?}")).await;
            }
        }
    }
}

async fn odd_groups_do_no_harm(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    // Two that contain each other.
    let first = stage.builder.groups.insert(RenderGroup::default());
    let second = stage.builder.groups.insert(RenderGroup::default());
    for (outer, inner) in [(first, second), (second, first)] {
        stage.write_group(outer, |writer| {
            writer.group(inner);
            Ok(())
        });
    }
    stage.write(|writer| {
        writer.group(first);
        Ok(())
    });
    let mut frame = stage.builder.frame();
    let error = stage.renderer.capture(&mut frame, &image(1, 1)).await;
    assert!(error.is_err());
    survives(&mut stage, "a cycle").await;
    // One that does not exist any more.
    stage.builder.groups.remove(second);
    survives(&mut stage, "a missing group").await;

    // So many levels that recursion would need too much of the stack, and each with a texture of its own at the end.
    let node = stage.builder.node();
    let mut inner = stage.builder.groups.insert(RenderGroup::default());
    let green = colored(0, [0.0, 0.0, 1.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
    stage.write_group(inner, |writer| draw(writer, node, &[green]));
    for level in 0..20_000 {
        let outer = stage.builder.groups.insert(RenderGroup {
            bounds: Bounds::new(0.0, 0.0, 1.0, 1.0),
            cache: (level < 20).then(CacheOptions::default),
            ..RenderGroup::default()
        });
        stage.write_group(outer, |writer| {
            writer.group(inner);
            Ok(())
        });
        inner = outer;
    }
    stage.write(|writer| {
        writer.group(inner);
        Ok(())
    });
    assert_eq!(rows(&stage.capture(2, 1).await), ["G."]);
}

async fn odd_calls_do_no_harm(backend: Backends) {
    let mut stage = stage(backend).await;
    let node = stage.builder.node();
    let white = [colored(0, [0.0, 0.0, 2.0, 2.0], [1.0; 4])];
    stage.write(|writer| draw(writer, node, &white));
    let library = &mut stage.builder.textures;
    let id = library.create_target(TextureDescriptor::new(2, 2)).unwrap();
    for odd in ODD {
        let options = RenderOptions {
            target: target(id),
            clear: Some([odd; 4]),
            transform: Some(Matrix::new(odd, odd, odd, odd, odd, odd)),
        };
        let mut frame = RenderFrame {
            resolution: odd,
            ..stage.builder.frame()
        };
        _ = stage.renderer.render(&mut frame, &options);
        survives(&mut stage, &format!("a call with {odd}")).await;

        let options = rpixi_render::GenerateTextureOptions {
            resolution: Some(odd),
            ..rpixi_render::GenerateTextureOptions::new(Rectangle::new(odd, 0.0, odd, 2.0))
        };
        let mut frame = stage.builder.frame();
        _ = stage.renderer.generate_texture(&mut frame, &options);
        stage.renderer.resize(odd, 1.0, odd);
        survives(&mut stage, &format!("a texture with {odd}")).await;

        let style = SamplerStyle {
            lod_min_clamp: odd,
            lod_max_clamp: odd,
            ..NEAREST
        };
        let library = &mut stage.builder.textures;
        let picture = texture(library, 1, &[GREEN]);
        library.set_style(picture, style).unwrap();
        let green = sprite(0, [0.0, 0.0, 1.0, 1.0], picture);
        stage.write(|writer| draw(writer, node, &[green]));
        assert_eq!(rows(&stage.capture(1, 1).await), ["G"]);

        // Meshes that ask for more than there is.
        let plain = source(PLAIN);
        let mut mesh = flat(&plain, [odd; 4], odd, &[odd, odd], [odd; 4]);
        mesh.geometry.instance_count = Some(u32::MAX);
        mesh.geometry.count = Some(u32::MAX);
        mesh.geometry.attributes[1].offset = u32::MAX;
        mesh.state.polygon_offset = odd;
        mesh.state.depth_test = true;
        show(&mut stage, Matrix::IDENTITY, vec![mesh.clone()]);
        survives(&mut stage, &format!("a mesh with {odd}")).await;
        mesh.geometry.attributes[1].offset = 0;
        mesh.geometry.attributes[0].stride = 3;
        show(&mut stage, Matrix::IDENTITY, vec![mesh]);
        survives(&mut stage, "vertices that are not aligned").await;
        stage.write(|writer| draw(writer, node, &white));
    }
}

/// Lets browsers report what was wrong with the last frame.
async fn wait_for_errors() {
    #[cfg(target_arch = "wasm32")]
    crate::browser::sleep(50).await;
}

/// The GPU rejects all commands of a frame if a shader does not compile, and browsers only say so later. Until then, the
/// renderer believes that it drew the cached group and made the mipmaps.
const SABOTAGE: PipeId = PipeId("sabotage");

/// Its commands are invalid, which makes those of the whole frame invalid.
struct Sabotage;

impl CustomPipe for Sabotage {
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
        _: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        // There is no pipeline yet.
        pass.draw(0..3, 0..1);
        Ok(())
    }

    fn reset(&mut self) {}
}

async fn one_broken_frame_does_not_spoil_the_next(backend: Backends) {
    let broken = PLAIN.replace("return color *", "return colour *");
    let mismatched = PLAIN.replace("@location(1) aShift: vec2f", "@location(1) aShift: vec3f");
    for (wgsl, is_captured) in [
        (Some(&*broken), true),
        (Some(&broken), false),
        (Some(&mismatched), true),
        (Some(&mismatched), false),
        (None, true),
        (None, false),
    ] {
        let mut stage = stage(backend).await;
        stage.renderer.extensions().add_pipe(SABOTAGE, Sabotage);
        let nodes = [(); 2].map(|()| stage.builder.node());
        let descriptor = TextureDescriptor {
            mip_level_count: 3,
            generate_mipmaps: true,
            ..TextureDescriptor::new(4, 4)
        };
        let library = &mut stage.builder.textures;
        let picture = library.create(descriptor, RED.repeat(16)).unwrap();
        let id = library.create_target(TextureDescriptor::new(5, 1)).unwrap();
        let cached = stage.builder.groups.insert(RenderGroup {
            bounds: Bounds::new(0.0, 0.0, 1.0, 1.0),
            transform: Matrix::new(1.0, 0.0, 0.0, 1.0, 1.0, 0.0),
            cache: Some(CacheOptions::default()),
            ..RenderGroup::default()
        });
        let unit = [0.0, 0.0, 1.0, 1.0];
        stage.write_group(cached, |writer| {
            draw(writer, nodes[0], &[colored(0, unit, OPAQUE_GREEN)])
        });
        let write = |stage: &mut Stage, wgsl: Option<&str>| {
            let (pipe, payload) = match wgsl {
                Some(wgsl) => {
                    let mesh = flat(&source(wgsl), unit, 0.0, &[0.0, 0.0], OPAQUE_RED);
                    (ID, Payload::new(mesh))
                }
                None => (SABOTAGE, Payload::new(())),
            };
            stage.write(|writer| {
                writer.begin_node(nodes[1]);
                writer.custom(ElementKey(0), pipe, BlendMode::Normal, payload)?;
                writer.group(cached);
                writer.element(&sprite(1, [2.0, 0.0, 1.0, 1.0], picture))?;
                writer.element(&colored(2, [3.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]))
            });
        };
        write(&mut stage, wgsl);
        if is_captured {
            let mut frame = stage.builder.frame();
            let shown = stage.renderer.capture(&mut frame, &image(5, 1)).await;
            assert!(shown.is_err());
        } else {
            let first = stage.render_to(id, None, None);
            wait_for_errors().await;
            let second = stage.render_to(id, None, None);
            assert!(first.is_err() || second.is_err());
            wait_for_errors().await;
        }
        write(&mut stage, Some(PLAIN));
        // Reports what is left of the errors.
        _ = stage.render_to(id, Some([0.0; 4]), None);
        assert_eq!(rows(&stage.capture(5, 1).await), ["RGRB."]);
        assert_eq!(rows(&stage.read(id).await), ["RGRB."]);
    }
}

/// So many elements that the changed ones are copied into the buffer, which the GPU could reject together with the frame.
async fn changes_survive_a_broken_frame(backend: Backends) {
    let mut stage = stage(backend).await;
    let unit = [0.0, 0.0, 1.0, 1.0];
    let mesh = |wgsl: &str| Payload::new(flat(&source(wgsl), unit, 0.0, &[0.0, 0.0], OPAQUE_RED));
    let node = stage.builder.node();
    let elements: Vec<_> = (0..3000)
        .map(|key| colored(key, [(key % 4) as f32, 1.0, 1.0, 1.0], OPAQUE_GREEN))
        .collect();
    let custom = ElementKey(10_000);
    stage.write(|writer| {
        writer.begin_node(node);
        writer.custom(custom, ID, BlendMode::Normal, mesh(PLAIN))?;
        elements
            .iter()
            .try_for_each(|element| writer.element(element))
    });
    assert_eq!(rows(&stage.capture(4, 2).await), ["R...", "GGGG"]);

    let set = &mut stage.root().instructions;
    set.begin_frame();
    let slot = set.element(0).unwrap().slot;
    for key in [1, 700, 1400, 2100, 2997] {
        let blue = colored(key, [1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
        set.update_element(slot, &blue).unwrap();
    }
    let broken = mesh(&PLAIN.replace("return color *", "return colour *"));
    set.update_custom(slot, custom, broken).unwrap();
    let mut frame = stage.builder.frame();
    let shown = stage.renderer.capture(&mut frame, &image(4, 2)).await;
    assert!(shown.is_err());

    let set = &mut stage.root().instructions;
    set.begin_frame();
    set.update_custom(slot, custom, mesh(PLAIN)).unwrap();
    assert_eq!(rows(&stage.capture(4, 2).await), ["R...", "GBGG"]);
}

/// The renderer stops in the middle, after it counted changes as uploaded and gave the cached group a texture.
async fn a_missing_group_does_not_spoil_the_next_frame(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let nodes = [(); 2].map(|()| stage.builder.node());
    let groups = &mut stage.builder.groups;
    let many = groups.insert(RenderGroup::default());
    let gone = groups.insert(RenderGroup::default());
    groups.remove(gone).unwrap();
    let cached = groups.insert(RenderGroup {
        bounds: Bounds::new(0.0, 0.0, 1.0, 1.0),
        cache: Some(CacheOptions::default()),
        ..RenderGroup::default()
    });
    let red = colored(0, [0.0, 0.0, 1.0, 1.0], OPAQUE_RED);
    stage.write_group(cached, |writer| draw(writer, nodes[0], &[red]));
    // So many that the changed ones are copied into the buffer together.
    let elements: Vec<_> = (0..3000)
        .map(|key| colored(key, [(key % 4) as f32, 1.0, 1.0, 1.0], OPAQUE_GREEN))
        .collect();
    stage.write_group(many, |writer| draw(writer, nodes[1], &elements));
    let show = |stage: &mut Stage, groups: &[RenderGroupId]| {
        stage.write(|writer| {
            for group in groups {
                writer.group(*group);
            }
            Ok(())
        });
    };
    show(&mut stage, &[many]);
    assert_eq!(rows(&stage.capture(4, 2).await), ["....", "GGGG"]);

    let set = &mut stage.group(many).instructions;
    set.begin_frame();
    let slot = set.element(0).unwrap().slot;
    for key in [1, 700, 1400, 2100, 2997] {
        let blue = colored(key, [1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
        set.update_element(slot, &blue).unwrap();
    }
    show(&mut stage, &[many, cached, gone]);
    let mut frame = stage.builder.frame();
    let shown = stage.renderer.capture(&mut frame, &image(4, 2)).await;
    assert!(shown.is_err());
    stage.group(many).instructions.begin_frame();
    show(&mut stage, &[many, cached]);
    assert_eq!(rows(&stage.capture(4, 2).await), ["R...", "GBGG"]);
}

on_all_backends!(
    a_missing_group_does_not_spoil_the_next_frame,
    one_broken_frame_does_not_spoil_the_next,
    changes_survive_a_broken_frame,
    odd_numbers_do_no_harm,
    odd_areas_do_no_harm,
    odd_groups_do_no_harm,
    odd_calls_do_no_harm,
);
