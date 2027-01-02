//! Elements, textures and how they are divided into draw calls.

use rpixi_core::interface::{
    AlphaMode, BatchMaterial, BatchPlacement, BlendMode, CaptureOptions, ElementDesc, ElementKey,
    ElementRef, GeometryRef, MaterialId, NodeState, SamplerStyle, ScaleMode, TextureDescriptor,
    TextureId, Topology, VertexFormat, VertexLayout, WrapMode,
};
use rpixi_core::math::Matrix;
use rpixi_render::shader::batch_prelude;
use rpixi_render::wgpu::Backends;

use crate::harness::*;

fn moved(node: NodeState, x: f32, y: f32) -> NodeState {
    NodeState {
        transform: Matrix::new(1.0, 0.0, 0.0, 1.0, x, y),
        ..node
    }
}

async fn elements_show_textures_and_colors(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let image = texture(
        &mut stage.builder.textures,
        2,
        &[RED, GREEN, BLUE, [255, 255, 255, 128]],
    );
    let nodes = [(); 3].map(|()| stage.builder.node());
    let tinted = NodeState {
        tint: [0, 255, 255],
        alpha: 0.5,
        ..moved(nodes[2], 5.0, 0.0)
    };
    stage.write(|writer| {
        draw(writer, nodes[0], &[sprite(0, [0.0, 0.0, 2.0, 2.0], image)])?;
        draw(
            writer,
            moved(nodes[1], 3.0, 0.0),
            &[quad(0, [0.0, 0.0, 1.0, 2.0])],
        )?;
        draw(writer, tinted, &[sprite(0, [0.0, 0.0, 2.0, 2.0], image)])
    });
    let image = stage.capture(7, 2).await;
    let pictures = rows(&image);
    assert_eq!(pictures[0][..5], *"RG.W.");
    assert_eq!(pictures[1][..5], *"Bw.W.");
    // Red is gone, green stays.
    assert_near(pixel(&image, 5, 0), [0, 0, 0, 127], 1);
    assert_near(pixel(&image, 6, 0), [0, 255, 0, 127], 1);
    assert_near(pixel(&image, 6, 1), [0, 255, 255, 64], 2);
    let stats = stage.renderer.stats();
    assert_eq!((stats.elements, stats.draw_calls), (3, 1));
    assert_eq!(stats.texture_uploads, 1);
}

fn stripes(textures: &[TextureId]) -> Vec<ElementDesc<'static>> {
    let elements = (0..).zip(textures);
    elements
        .map(|(index, id)| sprite(index, [index as f32, 0.0, 1.0, 1.0], *id))
        .collect()
}

async fn static_frames_upload_nothing(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let colors = [RED, GREEN, BLUE, WHITE];
    let textures: Vec<_> = (0..20)
        .map(|index| texture(&mut stage.builder.textures, 1, &[colors[index % 4]]))
        .collect();
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &stripes(&textures)));
    let expected = ["RGBWRGBWRGBWRGBWRGBW"];
    assert_eq!(rows(&stage.capture(20, 1).await), expected);
    let stats = *stage.renderer.stats();
    assert_eq!((stats.elements, stats.draw_calls), (20, 2));
    assert_eq!(stats.texture_uploads, 20);

    assert_eq!(rows(&stage.capture(20, 1).await), expected);
    let stats = *stage.renderer.stats();
    assert_eq!((stats.elements, stats.draw_calls), (20, 2));
    assert_eq!((stats.buffer_uploads, stats.texture_uploads), (0, 0));

    // Moving the whole group only changes the uniforms.
    stage.root().transform.tx = 1.0;
    assert_eq!(rows(&stage.capture(20, 1).await), [".RGBWRGBWRGBWRGBWRGB"]);
    let stats = *stage.renderer.stats();
    assert_eq!(stats.buffer_uploads, 1);
    assert!(stats.uploaded_bytes <= 1024);
}

/// So many that sending every change on its own, or everything between them, would take longer.
async fn scattered_changes_are_uploaded_alone(backend: Backends) {
    const SIDE: usize = 128;
    let mut stage = Stage::new(backend).await;
    let nodes: Vec<_> = (0..SIDE * SIDE).map(|_| stage.builder.node()).collect();
    let place = |index: usize| ((index % SIDE) as f32, (index / SIDE) as f32);
    stage.write(|writer| {
        for (index, node) in nodes.iter().enumerate() {
            let (x, y) = place(index);
            draw(writer, moved(*node, x, y), &[quad(0, [0.0, 0.0, 1.0, 1.0])])?;
        }
        Ok(())
    });
    let size = SIDE as u32;
    assert_eq!(
        rows(&stage.capture(size, size).await),
        vec!["W".repeat(SIDE); SIDE]
    );
    let set = &mut stage.root().instructions;
    set.begin_frame();
    let changed = (5..SIDE * SIDE).step_by(211);
    for index in changed.clone() {
        let slot = set.element(index as u32).unwrap().slot;
        let (x, y) = place(index);
        let transform = Matrix::new(1.0, 0.0, 0.0, 1.0, x, y);
        set.set_node(slot, transform, [255, 0, 0], 1.0, false);
    }
    let shown = rows(&stage.capture(size, size).await).concat();
    let red: Vec<_> = shown.match_indices('R').map(|(index, _)| index).collect();
    assert_eq!(red, changed.collect::<Vec<_>>());
    assert_eq!(shown.matches('W').count(), SIDE * SIDE - red.len());
    let stats = stage.renderer.stats();
    assert_eq!(stats.buffer_uploads, 1);
    assert!(stats.uploaded_bytes < 32 * 1024, "{}", stats.uploaded_bytes);
}

/// The instructions stay as they are, only the batches change.
async fn textures_can_be_swapped(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let colors = [RED, GREEN, BLUE, WHITE];
    let textures: Vec<_> = (0..40)
        .map(|index| texture(&mut stage.builder.textures, 1, &[colors[index % 4]]))
        .collect();
    let node = stage.builder.node();
    let mut shown = [0_usize; 20];
    let name = |index: usize| ['R', 'G', 'B', 'W'][index % 4];
    let mut elements = stripes(&[textures[0]; 20]);
    stage.write(|writer| draw(writer, node, &elements));
    for step in 0..60 {
        let set = &mut stage.root().instructions;
        set.begin_frame();
        let slot = set.element(0).unwrap().slot;
        for change in 0..step % 7 {
            let element = (step * 7 + change * 3) % 20;
            shown[element] = (step * 11 + change * 5) % 40;
            elements[element].texture = Some(textures[shown[element]]);
            set.update_element(slot, &elements[element]).unwrap();
        }
        let expected: String = shown.map(name).iter().collect();
        assert_eq!(rows(&stage.capture(20, 1).await), [expected], "step {step}");
    }
}

/// A node can move while all or only some of its elements get another texture.
async fn moved_elements_include_their_texture_changes(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let [red, green, blue] =
        [RED, GREEN, BLUE].map(|color| texture(&mut stage.builder.textures, 1, &[color]));
    let node = stage.builder.node();
    let mut elements = stripes(&[red, green]);
    stage.write(|writer| draw(writer, node, &elements));
    assert_eq!(rows(&stage.capture(3, 1).await), ["RG."]);
    for (x, updates, expected) in [
        (1.0, [(1, blue), (0, green)], ".GB"),
        (0.0, [(0, blue), (0, red)], "RB."),
    ] {
        let set = &mut stage.root().instructions;
        set.begin_frame();
        let slot = set.element(0).unwrap().slot;
        for (index, texture) in updates {
            elements[index].texture = Some(texture);
            set.update_element(slot, &elements[index]).unwrap();
        }
        set.set_node(slot, moved(node, x, 0.).transform, [255; 3], 1., false);
        assert_eq!(rows(&stage.capture(3, 1).await), [expected]);
    }
}

/// Blue takes the last red element's slot. Red returns in another slot,
/// then in another batch, while the blue element is still drawn.
async fn texture_slots_survive_repeated_swaps(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let [red, green, blue] =
        [RED, GREEN, BLUE].map(|color| texture(&mut stage.builder.textures, 1, &[color]));
    let node = stage.builder.node();
    let mut elements = stripes(&[red, green, green, green]);
    elements[3].blend = BlendMode::Add;
    stage.write(|writer| draw(writer, node, &elements));
    assert_eq!(rows(&stage.capture(4, 1).await), ["RGGG"]);
    for (index, texture, expected) in [
        (0, blue, "BGGG"),
        (1, red, "BRGG"),
        (2, red, "BRRG"),
        (3, red, "BRRR"),
        (2, blue, "BRBR"),
        (2, red, "BRRR"),
    ] {
        let set = &mut stage.root().instructions;
        set.begin_frame();
        let slot = set.element(0).unwrap().slot;
        elements[index].texture = Some(texture);
        set.update_element(slot, &elements[index]).unwrap();
        assert_eq!(rows(&stage.capture(4, 1).await), [expected]);
        assert_eq!(stage.renderer.stats().draw_calls, 2);
    }
}

/// A texture that is gone takes its elements with it, but nothing else.
async fn destroyed_textures_are_left_out(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let library = &mut stage.builder.textures;
    let textures = [RED, GREEN, BLUE].map(|color| texture(library, 1, &[color]));
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &stripes(&textures)));
    assert_eq!(rows(&stage.capture(3, 1).await), ["RGB"]);
    let live = stage.renderer.stats().live_textures;
    stage.builder.textures.unload(textures[0]).unwrap();
    assert_eq!(rows(&stage.capture(3, 1).await), ["RGB"]);
    assert_eq!(stage.renderer.stats().texture_uploads, 1);
    stage.builder.textures.destroy(textures[1]);
    assert_eq!(rows(&stage.capture(3, 1).await), ["R.B"]);
    assert_eq!(stage.renderer.stats().live_textures, live - 1);

    // A texture that is no longer shown can be destroyed too.
    let set = &mut stage.root().instructions;
    set.begin_frame();
    let slot = set.element(0).unwrap().slot;
    let mut elements = stripes(&[textures[2]; 3]);
    set.update_element(slot, &elements.remove(0)).unwrap();
    stage.builder.textures.destroy(textures[0]);
    assert_eq!(rows(&stage.capture(3, 1).await), ["B.B"]);
}

/// The blend equation depends on the texture too.
async fn swapped_textures_can_have_straight_alpha(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let library = &mut stage.builder.textures;
    let blue = texture(library, 1, &[BLUE]);
    let red = texture(library, 1, &[RED]);
    let descriptor = TextureDescriptor {
        alpha_mode: AlphaMode::Straight,
        ..TextureDescriptor::new(1, 1)
    };
    let half = library.create(descriptor, vec![255, 0, 0, 128]).unwrap();
    let node = stage.builder.node();
    let area = [0.0, 0.0, 1.0, 1.0];
    stage.write(|writer| draw(writer, node, &[sprite(0, area, blue), sprite(1, area, red)]));
    assert_eq!(rows(&stage.capture(1, 1).await), ["R"]);
    for (id, expected) in [
        (half, [128, 0, 127, 255]),
        (red, RED),
        (half, [128, 0, 127, 255]),
    ] {
        let set = &mut stage.root().instructions;
        set.begin_frame();
        let slot = set.element(1).unwrap().slot;
        set.update_element(slot, &sprite(1, area, id)).unwrap();
        assert_near(pixel(&stage.capture(1, 1).await, 0, 0), expected, 1);
    }
}

/// Strips in the same draw call would be connected, and everything else would be read in the wrong way.
async fn topologies_have_their_own_batches(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let places = [2.0, 5.0].map(|x: f32| [[x, 0.0], [x + 2.0, 0.0], [x, 2.0], [x + 2.0, 2.0]]);
    let red = |key, x| colored(key, [x, 0.0, 1.0, 2.0], [1.0, 0.0, 0.0, 1.0]);
    let strip = |key, positions| ElementDesc {
        geometry: GeometryRef::Mesh {
            positions,
            uvs: &WHOLE,
            indices: &[0, 1, 2, 3],
        },
        topology: Topology::TriangleStrip,
        ..red(key, 0.0)
    };
    let elements = [
        red(0, 0.0),
        strip(1, &places[0]),
        strip(2, &places[1]),
        red(3, 8.0),
    ];
    stage.write(|writer| draw(writer, node, &elements));
    assert_eq!(rows(&stage.capture(9, 2).await), ["R.RR.RR.R"; 2]);
    assert_eq!(stage.renderer.stats().draw_calls, 4);

    let places = [0.0, 5.0].map(|x: f32| [[x, 0.5], [x + 4.0, 0.5]]);
    let line = |key, positions, topology| ElementDesc {
        geometry: GeometryRef::Mesh {
            positions,
            uvs: &[[0.0; 2]; 2],
            indices: &[0, 1],
        },
        topology,
        ..red(key, 0.0)
    };
    for (topology, draws) in [(Topology::LineStrip, 2), (Topology::LineList, 1)] {
        let elements = [line(0, &places[0], topology), line(1, &places[1], topology)];
        stage.write(|writer| draw(writer, node, &elements));
        let shown = stage.capture(9, 1).await;
        // The ends of a line are up to the GPU.
        for (x, expected) in [(2, RED), (4, [0; 4]), (7, RED)] {
            assert_eq!(pixel(&shown, x, 0), expected, "{topology:?} at {x}");
        }
        assert_eq!(stage.renderer.stats().draw_calls, draws);
    }
}

/// The number of textures in a batch decides which shader draws it, and must not show. Apple GPUs shade a pixel only once
/// that the diagonal of a quad divides, unless the shader uses a flat value.
async fn diagonals_look_the_same_in_every_batch(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let library = &mut stage.builder.textures;
    let descriptor = TextureDescriptor {
        style: SamplerStyle::new(WrapMode::Repeat, ScaleMode::Nearest),
        ..TextureDescriptor::new(2, 1)
    };
    let pixels = [RED, GREEN].as_flattened().to_vec();
    let image = library.create(descriptor, pixels).unwrap();
    let others = [(); 2].map(|()| texture(library, 1, &[WHITE]));
    // Both triangles are red at the diagonal, but each one is green where it would continue on the other side.
    let bent = ElementDesc {
        texture: Some(image),
        ..ElementDesc::new(
            ElementKey(0),
            GeometryRef::Mesh {
                positions: &[[1.0, 0.0], [15.0, 3.0], [13.0, 16.0], [2.0, 12.0]],
                uvs: &[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
                indices: &[0, 1, 2, 0, 2, 3],
            },
        )
    };
    let node = stage.builder.node();
    for antialias in [false, true] {
        let mut shown = Vec::new();
        for count in 0..=others.len() {
            let outside = (1..).zip(&others[..count]);
            let outside = outside.map(|(key, id)| sprite(key, [-9.0, 0.0, 1.0, 1.0], *id));
            let elements: Vec<_> = std::iter::once(bent).chain(outside).collect();
            stage.write(|writer| draw(writer, node, &elements));
            let options = CaptureOptions {
                antialias,
                ..crate::harness::image(16, 16)
            };
            shown.push(stage.capture_with(&options).await.pixels);
            assert_eq!(stage.renderer.stats().draw_calls, 1);
        }
        assert!(shown[1] == shown[0], "with two textures, {antialias}");
        assert!(shown[2] == shown[0], "with three textures, {antialias}");
    }
}

async fn blend_modes_use_their_equations(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let modes = [
        (BlendMode::Normal, [128, 0, 127, 255]),
        (BlendMode::Add, [128, 0, 255, 255]),
        (BlendMode::Multiply, [0, 0, 127, 255]),
        (BlendMode::Screen, [128, 0, 255, 255]),
        (BlendMode::Erase, [0, 0, 255, 127]),
        (BlendMode::None, [255, 0, 0, 128]),
        (BlendMode::Max, [128, 0, 255, 255]),
    ];
    let node = stage.builder.node();
    let mut elements = vec![colored(
        100,
        [0.0, 0.0, modes.len() as f32, 1.0],
        [0.0, 0.0, 1.0, 1.0],
    )];
    for (index, (blend, _)) in (0..).zip(modes) {
        let red = [1.0, 0.0, 0.0, 0.503];
        elements.push(ElementDesc {
            blend,
            ..colored(index, [index as f32, 0.0, 1.0, 1.0], red)
        });
    }
    stage.write(|writer| draw(writer, node, &elements));
    let image = stage.capture(modes.len() as u32, 1).await;
    for (x, (_, expected)) in (0..).zip(modes) {
        assert_near(pixel(&image, x, 0), expected, 2);
    }
    assert_eq!(stage.renderer.stats().draw_calls, modes.len() as u32);
}

/// Ported from PixiJS v8.24.0 src/rendering/batcher/__tests__/Batcher.test.ts and checkCanUseTexture.test.ts.
async fn batches_reuse_their_textures(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let library = &mut stage.builder.textures;
    let colors = [RED, GREEN, BLUE, WHITE];
    let textures: Vec<_> = (0..18)
        .map(|index| texture(library, 1, &[colors[index % 4]]))
        .collect();
    let mut check = async |elements: &[ElementDesc<'_>], expected: &str, draws: u32| {
        stage.write(|writer| draw(writer, node, elements));
        let shown = stage.capture(expected.len() as u32, 1).await;
        assert_eq!(rows(&shown), [expected]);
        assert_eq!(stage.renderer.stats().draw_calls, draws);
    };
    // The shader has 1, 2, 4, 8 or 16 slots.
    for count in 1..=16 {
        let expected = &"RGBW".repeat(4)[..count];
        check(&stripes(&textures[..count]), expected, 1).await;
    }
    // The 17th texture opens a batch, and the elements after it stay in it.
    let mut many = textures[..17].to_vec();
    many.extend([textures[16]; 3]);
    check(&stripes(&many), "RGBWRGBWRGBWRGBWRRRR", 2).await;
    many.extend([textures[17], textures[0]]);
    check(&stripes(&many), "RGBWRGBWRGBWRGBWRRRRGR", 2).await;
    // Another blend mode opens one too.
    let mut same = stripes(&[textures[0]; 3]);
    same[1].blend = BlendMode::Add;
    same[2].blend = BlendMode::Add;
    check(&same, "RRR", 2).await;
    // No matter how often two textures alternate, one batch is enough.
    let order: Vec<_> = (0..64).map(|index| textures[index % 2]).collect();
    check(&stripes(&order), &"RG".repeat(32), 1).await;
}

/// More vertices than 16-bit indices can tell apart.
async fn buffers_grow_with_their_content(backend: Backends) {
    const SIDE: usize = 150;
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let mut live = Vec::new();
    // The last step is so small that the buffers of the one before have room for it.
    for count in [1, 30, 34, 36, 19_999, 20_000] {
        stage.write(|writer| {
            writer.begin_node(node);
            for index in 0..count {
                let (x, y) = ((index % SIDE) as f32, (index / SIDE) as f32);
                let color = if index + 1 == count {
                    [1.0, 0.0, 0.0, 1.0]
                } else {
                    [1.0; 4]
                };
                writer.element(&colored(index as u64, [x, y, 1.0, 1.0], color))?;
            }
            Ok(())
        });
        let shown = rows(&stage.capture(SIDE as u32, SIDE as u32).await).concat();
        let white = "W".repeat(count - 1);
        let rest = ".".repeat(SIDE * SIDE - count);
        assert!(shown == format!("{white}R{rest}"), "{count}");
        let stats = stage.renderer.stats();
        assert_eq!((stats.elements, stats.draw_calls), (count as u32, 1));
        live.push(stats.live_buffers);
    }
    assert!(live.iter().all(|buffers| *buffers == live[0]), "{live:?}");
}

/// Shows two colors, one from the largest level of a texture, whatever its size is, and one from the extra data.
struct Halves;

impl BatchMaterial for Halves {
    fn id(&self) -> MaterialId {
        MaterialId("halves")
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
            ],
        }
    }

    fn extra_stride(&self) -> usize {
        4
    }

    fn wgsl(&self, max_textures: usize) -> String {
        batch_prelude(max_textures)
            + "
            struct Varying {
                @builtin(position) position: vec4f,
                @location(0) uv: vec2f,
                @location(1) color: vec4f,
            }
            @vertex fn vs_main(
                @location(0) position: vec2f,
                @location(1) uv: vec2f,
                @location(2) color: vec4f,
            ) -> Varying {
                return Varying(toClipSpace(position, false), uv, color);
            }
            @fragment fn fs_main(in: Varying) -> @location(0) vec4f {
                let texel = sampleTexture(0u, in.uv, vec2f(), vec2f());
                return select(texel, in.color, in.uv.y > 0.5);
            }"
    }

    fn pack(&self, element: &ElementRef<'_>, _: &BatchPlacement, out: &mut [u8]) {
        let node = element.node.transform;
        for (index, out) in out.chunks_mut(20).enumerate() {
            let ([x, y], uv) = element.geometry.vertex(index).unwrap();
            let place = [node.a * x + node.tx, node.d * y + node.ty];
            out[..8].copy_from_slice(bytemuck::bytes_of(&place));
            out[8..16].copy_from_slice(bytemuck::bytes_of(&uv));
            out[16..].copy_from_slice(&element.extras[index * 4..][..4]);
        }
    }
}

async fn materials_have_their_own_vertices(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = Halves.id();
    let descriptor = TextureDescriptor {
        mip_level_count: 2,
        style: NEAREST,
        ..TextureDescriptor::new(2, 2)
    };
    let levels = vec![BLUE.repeat(4), RED.to_vec()];
    let library = &mut stage.builder.textures;
    let blue = library.create_with_mipmaps(descriptor, levels).unwrap();
    let node = moved(stage.builder.node(), 1.0, 0.0);
    let extras = [GREEN; 4];
    let mut custom = ElementDesc {
        material: id,
        extras: extras.as_flattened(),
        ..sprite(1, [1.0, 0.0, 1.0, 2.0], blue)
    };
    let around = [0.0, 2.0].map(|x| colored(x as u64, [x, 0.0, 1.0, 2.0], [1.0; 4]));
    let show = |stage: &mut Stage, custom: &ElementDesc<'_>| {
        let [before, after] = &around;
        stage.write(|writer| {
            draw(writer, node, &[*before, *custom])?;
            writer.element(&ElementDesc {
                key: rpixi_core::interface::ElementKey(9),
                ..*after
            })
        });
    };
    // Nobody knows it yet, which is no reason to leave out the others.
    show(&mut stage, &custom);
    assert_eq!(rows(&stage.capture(4, 2).await), [".W.W", ".W.W"]);
    assert!(stage.renderer.extensions().add_material(Halves).is_none());
    assert_eq!(rows(&stage.capture(4, 2).await), [".WBW", ".WGW"]);
    assert_eq!(stage.renderer.stats().draw_calls, 3);
    // Not enough extra data.
    custom.extras = &extras.as_flattened()[..12];
    show(&mut stage, &custom);
    assert_eq!(rows(&stage.capture(4, 2).await), [".W.W", ".W.W"]);
}

on_all_backends!(
    batches_reuse_their_textures,
    buffers_grow_with_their_content,
    materials_have_their_own_vertices,
    swapped_textures_can_have_straight_alpha,
    topologies_have_their_own_batches,
    scattered_changes_are_uploaded_alone,
    elements_show_textures_and_colors,
    static_frames_upload_nothing,
    textures_can_be_swapped,
    moved_elements_include_their_texture_changes,
    texture_slots_survive_repeated_swaps,
    destroyed_textures_are_left_out,
    diagonals_look_the_same_in_every_batch,
    blend_modes_use_their_equations,
);
