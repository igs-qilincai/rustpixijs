//! Several calls per frame, targets, and what is kept between calls.

use rpixi_core::interface::{
    RenderError, RenderOptions, RenderTarget, Renderer, TextureDescriptor,
};
use rpixi_core::math::Matrix;
use rpixi_render::stats::RenderStats;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::world::World;

fn shift(x: f32, y: f32) -> Option<Matrix> {
    Some(Matrix::new(1.0, 0.0, 0.0, 1.0, x, y))
}

/// Uploads take effect with the next submission, so a call must not change what an earlier one of the same frame
/// draws.
async fn calls_do_not_disturb_each_other(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let targets = [(); 3].map(|()| {
        let descriptor = TextureDescriptor::new(3, 1);
        stage.builder.textures.create_target(descriptor).unwrap()
    });
    let node = stage.builder.node();
    let red = [1.0, 0.0, 0.0, 1.0];
    stage.write(|writer| draw(writer, node, &[colored(0, [0.0, 0.0, 1.0, 1.0], red)]));

    let clear = Some([0.0; 4]);
    stage.render_to(targets[0], clear, shift(0.0, 0.0)).unwrap();
    stage.render_to(targets[1], clear, shift(2.0, 0.0)).unwrap();
    let set = &mut stage.root().instructions;
    set.begin_frame();
    let blue = colored(0, [0.0, 0.0, 2.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let slot = set.element(0).unwrap().slot;
    set.update_element(slot, &blue).unwrap();
    stage.render_to(targets[2], clear, shift(1.0, 0.0)).unwrap();

    let mut pictures = Vec::new();
    for target in targets {
        pictures.extend(rows(&stage.read(target).await));
    }
    assert_eq!(pictures, ["R..", "..R", ".BB"]);
}

async fn new_targets_are_transparent(backend: Backends) {
    for antialias in [false, true] {
        let mut stage = Stage::new(backend).await;
        let descriptor = TextureDescriptor {
            antialias,
            ..TextureDescriptor::new(3, 1)
        };
        let id = stage.builder.textures.create_target(descriptor).unwrap();
        let node = stage.builder.node();
        let quad = colored(0, [0.0, 0.0, 1.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
        stage.write(|writer| draw(writer, node, &[quad]));

        stage.render_to(id, None, None).unwrap();
        assert_eq!(rows(&stage.read(id).await), ["G.."]);
        // What was drawn stays.
        stage.render_to(id, None, shift(2.0, 0.0)).unwrap();
        assert_eq!(rows(&stage.read(id).await), ["G.G"]);
        stage
            .render_to(id, Some([1.0, 0.0, 0.0, 0.5]), shift(1.0, 0.0))
            .unwrap();
        assert_eq!(rows(&stage.read(id).await), ["rGr"]);
        // Nothing stays unless it is asked for.
        let options = RenderOptions {
            target: target(id),
            ..RenderOptions::default()
        };
        let mut frame = stage.builder.frame();
        stage.renderer.render(&mut frame, &options).unwrap();
        assert_eq!(rows(&stage.read(id).await), ["G.."]);

        // Another size drops the content.
        stage.builder.textures.resize_target(id, 2, 1).unwrap();
        stage.render_to(id, None, None).unwrap();
        assert_eq!(rows(&stage.read(id).await), ["G."]);
    }
}

/// Two halves that share a slanted edge leave no gap, but only if the second one is drawn onto the samples of the first.
async fn samples_survive_between_calls(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let descriptor = TextureDescriptor {
        antialias: true,
        ..TextureDescriptor::new(8, 8)
    };
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    let node = stage.builder.node();
    let half = |indices: &'static [u32]| rpixi_core::interface::ElementDesc {
        geometry: rpixi_core::interface::GeometryRef::Mesh {
            positions: &[
                [0.0, 0.0],
                [8.0, 0.0],
                [8.0, 8.0],
                [0.0, 8.0],
                [3.0, 0.0],
                [5.0, 8.0],
            ],
            uvs: &[[0.0; 2]; 6],
            indices,
        },
        ..colored(0, [0.0; 4], [1.0, 0.0, 0.0, 1.0])
    };
    stage.write(|writer| draw(writer, node, &[half(&[0, 4, 5, 0, 5, 3])]));
    stage.render_to(id, Some([0.0; 4]), None).unwrap();
    let left = stage.read(id).await;
    let edge = left.pixels.as_chunks::<4>().0.iter();
    let edge = edge.filter(|[.., alpha]| (1..255).contains(alpha)).count();
    assert!(edge > 4, "only {edge} pixels of the edge are smooth");

    stage.write(|writer| draw(writer, node, &[half(&[4, 1, 2, 4, 2, 5])]));
    stage.render_to(id, None, None).unwrap();
    assert_eq!(rows(&stage.read(id).await), ["RRRRRRRR"; 8]);
}

async fn impossible_targets_are_errors(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let image_id = texture(&mut stage.builder.textures, 1, &[RED]);
    let error = stage.render_to(image_id, None, None);
    assert_eq!(error, Err(RenderError::Target(image_id)));
    let descriptor = TextureDescriptor::new(2, 2);
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    for (mip_level, layer) in [(1, 0), (0, 1), (u32::MAX, u32::MAX)] {
        let options = RenderOptions {
            target: RenderTarget::Texture {
                id,
                mip_level,
                layer,
                frame: None,
            },
            ..RenderOptions::default()
        };
        let error = stage.renderer.render(&mut stage.builder.frame(), &options);
        assert_eq!(error, Err(RenderError::Target(id)));
    }
    stage.builder.textures.destroy(id);
    assert_eq!(
        stage.render_to(id, None, None),
        Err(RenderError::Target(id))
    );
    let options = RenderOptions::default();
    let error = stage.renderer.render(&mut stage.builder.frame(), &options);
    assert_eq!(error, Err(RenderError::NoScreen));

    let max = stage.renderer.info().max_texture_size;
    for (width, height) in [(0, 1), (1, 0), (max + 1, 1), (u32::MAX, u32::MAX)] {
        let mut frame = stage.builder.frame();
        let image = stage
            .renderer
            .capture(&mut frame, &image(width, height))
            .await;
        assert_eq!(image, Err(RenderError::Size { width, height }));
    }
    let mut late = image(1, 1);
    late.timeout = std::time::Duration::ZERO;
    let mut frame = stage.builder.frame();
    let image = stage.renderer.capture(&mut frame, &late).await;
    assert_eq!(image, Err(RenderError::Timeout(late.timeout)));
}

/// The premultiplied result is divided by alpha exactly once.
async fn captures_have_straight_alpha(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let half = [0.0, 0.0, 1.0, 0.5];
    stage.write(|writer| draw(writer, node, &[colored(0, [1.0, 0.0, 1.0, 1.0], half)]));
    let mut options = image(3, 1);
    options.clear = [1.0, 0.0, 0.0, 0.5];
    let image = stage.capture_with(&options).await;
    assert_near(pixel(&image, 0, 0), [255, 0, 0, 128], 1);
    // Half of blue over half of red: (0.25, 0, 0.5) with an alpha of 0.75.
    assert_near(pixel(&image, 1, 0), [85, 0, 170, 191], 2);
    assert_eq!(rows(&stage.capture(3, 1).await), [".b."]);
}

async fn captures_show_the_moment_of_the_call(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let quad = |color| colored(0, [0.0, 0.0, 1.0, 1.0], color);
    stage.write(|writer| draw(writer, node, &[quad([1.0, 0.0, 0.0, 1.0])]));
    let mut frame = stage.builder.frame();
    let first = stage.renderer.capture(&mut frame, &image(2, 1));
    stage.write(|writer| draw(writer, node, &[quad([0.0, 1.0, 0.0, 1.0])]));
    let mut frame = stage.builder.frame();
    let second = stage.renderer.capture(&mut frame, &image(1, 1));
    let descriptor = TextureDescriptor::new(1, 1);
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    stage.render_to(id, None, None).unwrap();

    assert_eq!(rows(&second.await.unwrap()), ["G"]);
    assert_eq!(rows(&first.await.unwrap()), ["R."]);
    // The buffers of finished captures are freed by the next call, and those nobody waits for too.
    let mut frame = stage.builder.frame();
    drop(stage.renderer.capture(&mut frame, &image(1, 1)));
    stage.render_to(id, None, None).unwrap();
    let buffers = stage.renderer.stats().live_buffers;
    stage.capture(1, 1).await;
    stage.render_to(id, None, None).unwrap();
    assert_eq!(stage.renderer.stats().live_buffers, buffers);
}

/// Without any other call in between.
async fn reading_again_and_again_keeps_one_buffer(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let descriptor = TextureDescriptor::new(1, 1);
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    stage.render_to(id, Some([1.0; 4]), None).unwrap();
    let buffers = stage.renderer.stats().live_buffers;
    for _ in 0..5 {
        assert_eq!(rows(&stage.read(id).await), ["W"]);
        assert_eq!(stage.renderer.stats().live_buffers, buffers + 1);
    }
}

/// A frame can take several calls.
async fn what_all_calls_did_is_counted(backend: Backends) {
    let mut world = World::new(backend).await;
    world.with_effects([None, None, None]);
    let id = world.target(16, 16);
    world.render_to(id).unwrap();
    let first = *world.renderer.stats();
    assert!(first.draw_calls > 5 && first.passes > 5 && first.texture_uploads == 0);
    world.capture(16, 16).await;
    let second = *world.renderer.stats();
    let sum = RenderStats {
        elements: first.elements + second.elements,
        draw_calls: first.draw_calls + second.draw_calls,
        texture_uploads: first.texture_uploads + second.texture_uploads,
        buffer_uploads: first.buffer_uploads + second.buffer_uploads,
        uploaded_bytes: first.uploaded_bytes + second.uploaded_bytes,
        passes: first.passes + second.passes,
        triangulations: first.triangulations + second.triangulations,
        glyph_rasterizations: first.glyph_rasterizations + second.glyph_rasterizations,
        ..second
    };
    assert_eq!(world.renderer.take_stats(), sum);

    let nothing = RenderStats {
        live_textures: second.live_textures,
        live_buffers: second.live_buffers,
        ..RenderStats::default()
    };
    assert_eq!(world.renderer.take_stats(), nothing);
    world.render_to(id).unwrap();
    let third = *world.renderer.stats();
    assert!(third.draw_calls > 0);
    assert_eq!(world.renderer.take_stats(), third);
}

on_all_backends!(
    what_all_calls_did_is_counted,
    calls_do_not_disturb_each_other,
    new_targets_are_transparent,
    samples_survive_between_calls,
    impossible_targets_are_errors,
    captures_have_straight_alpha,
    reading_again_and_again_keeps_one_buffer,
    captures_show_the_moment_of_the_call,
);
