//! Elements, textures and how they are divided into draw calls.

use rpixi_core::interface::{BlendMode, ElementDesc, NodeState, TextureId};
use rpixi_core::math::Matrix;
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

/// The instructions stay as they are, only the batches change.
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

on_all_backends!(
    scattered_changes_are_uploaded_alone,
    elements_show_textures_and_colors,
    static_frames_upload_nothing,
    textures_can_be_swapped,
    destroyed_textures_are_left_out,
    blend_modes_use_their_equations,
);
