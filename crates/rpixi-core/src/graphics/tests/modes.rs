//! Which graphics are batched, and what the others leave for their pipe.
//!
//! Partly ported from PixiJS v8.24.0 src/scene/graphics/shared/__tests__/GraphicsContextSystem.test.ts,
//! src/scene/graphics/__tests__/Graphics.Destroy.test.ts, src/scene/__tests__/roundPixels.test.ts and
//! src/scene/graphics-smooth/__tests__/SmoothGraphics.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use super::new_texture;
use super::views::{Stage, gradient};
use crate::graphics::{
    BatchMode, DashLineShader, Graphics, GraphicsContext, GraphicsDrawing, SmoothGraphics,
};
use crate::interface::testing::Step;
use crate::interface::{
    BlendMode, Counters, ElementDesc, ElementKey, FillStyle, MaterialId, NodeId, Paint, Payload,
    StrokeStyle, TextureLibrary,
};
use crate::math::Matrix;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// What was left for pipes in the last frame.
fn customs(stage: &Stage) -> Vec<(NodeId, Payload)> {
    let steps = stage.recording().steps.iter();
    let customs = steps.filter_map(|step| match step {
        Step::Custom {
            node,
            key,
            pipe,
            blend,
            payload,
        } => {
            assert_eq!((*key, *pipe), (ElementKey(0), GraphicsDrawing::PIPE));
            assert_eq!(*blend, BlendMode::Normal);
            Some((*node, payload.clone()))
        }
        _ => None,
    });
    customs.collect()
}

fn drawing(stage: &Stage) -> Payload {
    let customs = customs(stage);
    assert_eq!(customs.len(), 1);
    assert_eq!(stage.elements().len(), 0);
    customs[0].1.clone()
}

fn vertices(drawing: &GraphicsDrawing) -> Vec<[f32; 2]> {
    let mut positions = Vec::new();
    drawing.elements(|element: &ElementDesc<'_>| {
        let count = element.geometry.vertex_count();
        positions.extend((0..count).filter_map(|index| Some(element.geometry.vertex(index)?.0)));
    });
    positions
}

fn squares(context: &GraphicsContext, count: usize) {
    for index in 0..count {
        context.rect(index as f32, 0.0, 1.0, 1.0).fill("red");
    }
}

#[test]
fn small_graphics_are_batched() {
    // PixiJS counts coordinates of plain graphics, but vertices of smooth ones.
    let count = |context: &GraphicsContext, is_smooth| {
        let (library, counters) = (&mut TextureLibrary::default(), &mut Counters::default());
        context
            .geometry(is_smooth, library, counters)
            .vertex_count()
    };
    let mut stage = Stage::new();
    let plain = Graphics::new();
    squares(&plain, 49);
    assert_eq!(count(&plain, false), 196);
    let context = plain.context().clone();
    let node = stage.add(plain);
    stage.frame();
    assert_eq!((customs(&stage).len(), stage.elements().len()), (0, 1));
    squares(&context, 1);
    assert_eq!(stage.frame().rebuilt_groups.len(), 1);
    assert_eq!(vertices(drawing(&stage).get().unwrap()).len(), 200);
    context.clear();
    assert_eq!(stage.frame().rebuilt_groups.len(), 1);
    assert_eq!((customs(&stage).len(), stage.elements().len()), (0, 0));
    stage.scene.destroy(node).unwrap();

    let smooth = SmoothGraphics::new();
    let context = smooth.context().clone();
    stage.add(smooth);
    while count(&context, true) < 400 {
        assert_eq!(customs(&stage).len(), 0);
        squares(&context, 1);
        stage.frame();
    }
    let drawing = drawing(&stage);
    let drawing = drawing.get::<GraphicsDrawing>().unwrap();
    assert!(drawing.is_smooth());
    assert_eq!(drawing.vertex_count(), vertices(drawing).len());
}

#[test]
fn batch_modes() {
    let mut stage = Stage::new();
    let context = GraphicsContext::new();
    context.set_batch_mode(BatchMode::Batch);
    context
        .rect(0.0, 0.0, 50.0, 50.0)
        .rect(70.0, 70.0, 10.0, 10.0)
        .fill(0x000033);
    stage.add(Graphics::from_context(context.clone()));
    stage.frame();
    assert_eq!((customs(&stage).len(), stage.elements().len()), (0, 1));
    context.set_batch_mode(BatchMode::NoBatch);
    stage.frame();
    drawing(&stage);
    context.set_batch_mode(BatchMode::Auto);
    stage.frame();
    assert_eq!((customs(&stage).len(), stage.elements().len()), (0, 1));
    squares(&context, 100);
    stage.frame();
    drawing(&stage);
    context.set_batch_mode(BatchMode::Batch);
    stage.frame();
    assert_eq!((customs(&stage).len(), stage.elements().len()), (0, 1));
    // The pipe does not know any other materials.
    context.set_batch_mode(BatchMode::NoBatch);
    context.set_material(Some(MaterialId("mine")));
    stage.frame();
    assert_eq!(stage.elements()[0].material, MaterialId("mine"));
    context.set_material(None);
    stage.frame();
    drawing(&stage);
}

#[test]
fn large_graphics_only_change_their_drawing() {
    let mut stage = Stage::new();
    let texture = new_texture(&mut stage.scene.textures, 4, 4);
    let context = GraphicsContext::new();
    context.set_batch_mode(BatchMode::NoBatch);
    context.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    let nodes = [(); 2].map(|()| stage.add(Graphics::from_context(context.clone())));
    stage.frame();
    let shown = customs(&stage);
    assert_eq!([shown[0].0, shown[1].0], nodes);
    let get = |index: usize| shown[index].1.get::<GraphicsDrawing>().unwrap();
    assert_eq!(get(0).context().id(), get(1).context().id());
    assert_eq!(get(0).revision(), get(1).revision());
    assert!(get(0).context().is_alive());

    // Another number of elements and vertices is not another structure.
    context.circle(0.0, 0.0, 10.0).fill(&texture);
    context.rect(0.0, 0.0, 10.0, 10.0).fill(gradient());
    let report = stage.frame();
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(report.counters.triangulations, 3);
    let changed = customs(&stage);
    let new = changed[0].1.get::<GraphicsDrawing>().unwrap();
    assert_ne!(new.revision(), get(0).revision());
    assert_eq!(new.textures().len(), 3);
    assert_eq!(new.textures()[1], Some(texture.source()));
    let mut count = 0;
    new.elements(|element| {
        assert_eq!(element.texture, new.textures()[count]);
        count += 1;
    });
    assert_eq!(count, 3);

    // The pipe applies what the node has.
    stage.scene.set_alpha(nodes[0], 0.5).unwrap();
    let moved = Matrix::new(2.0, 0.0, 0.0, 1.0, 1.0, 0.0);
    stage.scene.set_transform(nodes[1], moved).unwrap();
    let report = stage.frame();
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(report.counters.triangulations, 0);
    let same = customs(&stage);
    let same = same[1].1.get::<GraphicsDrawing>().unwrap();
    assert_eq!(same.revision(), new.revision());
}

#[test]
fn lengths_of_dashes_are_read_when_drawing() {
    let mut stage = Stage::new();
    let dashes = DashLineShader::default();
    assert_eq!((dashes.dash(), dashes.gap()), (8.0, 5.0));
    let graphics = SmoothGraphics::new();
    graphics.set_dash_line(Some(&dashes));
    graphics
        .move_to(0.0, 0.0)
        .line_to(100.0, 0.0)
        .stroke(StrokeStyle::new(2.0, "red"));
    let context = graphics.context().clone();
    let copy = context.deep_clone();
    assert!(copy.dash_line().unwrap().same_as(&dashes));
    stage.add(graphics);
    stage.frame();
    let shown = drawing(&stage);
    let line = shown.get::<GraphicsDrawing>().unwrap().dash_line().unwrap();
    dashes.set_dash(20.0);
    dashes.set_gap(3.0);
    assert_eq!((line.dash(), line.gap()), (20.0, 3.0));
    assert!(!stage.frame().needs_frame);

    context.set_dash_line(None);
    stage.frame();
    assert_eq!((customs(&stage).len(), stage.elements().len()), (0, 1));
    // Plain graphics have no lines to dash.
    context.set_dash_line(Some(&dashes));
    stage.scene.remove_children(stage.root, 0..1).unwrap();
    stage.add(Graphics::from_context(context));
    stage.frame();
    assert_eq!((customs(&stage).len(), stage.elements().len()), (0, 1));
}

/// From "should be a Graphics with its own render pipe", "should clone into a SmoothGraphics sharing the context" and
/// "should keep the custom shader of the context in a deep clone". Copies are made of the context here.
#[test]
fn smooth_graphics_are_copied_with_their_context() {
    let mut stage = Stage::new();
    let dashes = DashLineShader::new(10.0, 10.0);
    let graphics = SmoothGraphics::new();
    graphics.rect(0.0, 0.0, 10.0, 10.0).fill(0xff0000);
    graphics.set_dash_line(Some(&dashes));
    let copy = SmoothGraphics::from_context(graphics.context().clone());
    let deep_copy = SmoothGraphics::from_context(graphics.context().deep_clone());
    assert!(copy.context().same_as(graphics.context()));
    assert!(!deep_copy.context().same_as(graphics.context()));

    let node = stage.add(graphics);
    assert_eq!(stage.scene.label(node), Some("SmoothGraphics"));
    stage.scene.set_label(node, "mine").unwrap();
    assert_eq!(stage.scene.label(node), Some("mine"));
    stage.frame();
    stage.scene.destroy(node).unwrap();
    for context in [copy.context(), deep_copy.context()] {
        assert_eq!(context.bounds().width(), 10.0);
        assert!(context.dash_line().unwrap().same_as(&dashes));
    }
    deep_copy.clear();
    assert_eq!(copy.context().bounds().width(), 10.0);
}

fn counts(context: &GraphicsContext) -> (usize, usize) {
    let (library, counters) = (&mut TextureLibrary::default(), &mut Counters::default());
    let geometry = context.geometry(false, library, counters);
    (geometry.batches().len(), geometry.vertex_count() * 2)
}

#[test]
fn should_successfully_build_shapes() {
    let context = GraphicsContext::new();
    assert_eq!(counts(&context), (0, 0));
    context
        .rect(0.0, 0.0, 50.0, 50.0)
        .rect(70.0, 70.0, 10.0, 10.0)
        .fill_with_current();
    assert_eq!(counts(&context), (2, 16));
    context.clear();
    assert_eq!(counts(&context), (0, 0));
    context.circle(30.0, 30.0, 3.0).fill(0x00ff00);
    assert_eq!(counts(&context).0, 1);
    context.round_rect(0.0, 0.0, 30.0, 30.0, 5.0).fill(0x00ff00);
    assert_eq!(counts(&context).0, 2);
    context
        .round_rect(0.0, 0.0, 30.0, 30.0, 0.0)
        .fill_with_current();
    assert_eq!(counts(&context).0, 3);
    context
        .round_rect(50.0, 10.0, 30.0, 30.0, -100.0)
        .fill_with_current();
    assert_eq!(counts(&context).0, 4);
    context.ellipse(90.0, 90.0, 12.0, 15.0).fill(0);
    assert_eq!(counts(&context).0, 5);
}

#[test]
fn should_skip_shapes_correctly() {
    let context = GraphicsContext::new();
    context
        .rect(0.0, 0.0, 50.0, 50.0)
        .rect(100.0, 20.0, 0.0, 15.0)
        .rect(4.0, 4.0, 10.0, -2.0)
        .rect(70.0, 70.0, 10.0, 10.0)
        .fill_with_current();
    assert_eq!(counts(&context), (2, 16));
    context.circle(30.0, 30.0, 0.0).fill(0x00ff00);
    assert_eq!(counts(&context), (2, 16));
    context.circle(130.0, 130.0, -2.0).fill(0x00ff00);
    assert_eq!(counts(&context), (2, 16));
    context.ellipse(90.0, 90.0, 0.0, 15.0).fill(0);
    assert_eq!(counts(&context), (2, 16));
    context.ellipse(90.0, 90.0, 12.0, -15.0).fill(0);
    assert_eq!(counts(&context), (2, 16));
}

#[test]
fn contexts_live_as_long_as_somebody_has_them() {
    let mut stage = Stage::new();
    // Nothing was drawn yet.
    let node = stage.add(Graphics::new());
    stage.scene.destroy(node).unwrap();

    for is_drawn in [false, true] {
        let graphics = Graphics::new();
        graphics.rect(0.0, 0.0, 100.0, 100.0).fill(0xff0000);
        let own = graphics.context().downgrade();
        let parent = stage.scene.create(crate::interface::NodeKind::Container);
        stage.scene.add_child(stage.root, parent).unwrap();
        let node = stage.scene.create_view(graphics);
        stage.scene.add_child(parent, node).unwrap();
        if is_drawn {
            stage.frame();
            stage.frame();
        }
        assert!(own.is_alive());
        // Together with its parent.
        stage.scene.destroy(parent).unwrap();
        stage.frame();
        assert!(!own.is_alive());
    }

    // Somebody else has it.
    let context = GraphicsContext::new();
    let nodes = [(); 2].map(|()| stage.add(Graphics::from_context(context.clone())));
    stage.frame();
    assert_eq!(context.observers().len(), 2);
    stage.scene.destroy(nodes[0]).unwrap();
    assert!(context.downgrade().is_alive());
    assert_eq!(context.observers().len(), 1);
    stage.frame();
    context.rect(0.0, 0.0, 10.0, 10.0).fill(0xff0000);
    assert_eq!(stage.frame().counters.triangulations, 1);
    assert_eq!(stage.elements().len(), 1);
    stage.scene.destroy(nodes[1]).unwrap();
    assert_eq!(context.observers().len(), 0);
}

#[test]
fn textures_are_only_destroyed_by_their_library() {
    let mut stage = Stage::new();
    let library = &mut stage.scene.textures;
    let [fill, stroke] = [(); 2].map(|()| new_texture(library, 2, 2));
    let pattern = Rc::new(crate::interface::Pattern::new(fill.clone()));
    let style = |paint| FillStyle {
        paint,
        ..FillStyle::default()
    };
    let parent = stage.scene.create(crate::interface::NodeKind::Container);
    stage.scene.add_child(stage.root, parent).unwrap();
    for _ in 0..2 {
        let graphics = Graphics::new();
        graphics
            .rect(0.0, 0.0, 10.0, 10.0)
            .fill(&pattern)
            .stroke(StrokeStyle {
                fill: style(Paint::Pattern(Rc::clone(&pattern))),
                ..StrokeStyle::default()
            });
        graphics
            .rect(0.0, 0.0, 10.0, 10.0)
            .fill(&fill)
            .stroke(StrokeStyle {
                fill: style(Paint::Texture {
                    texture: stroke.clone(),
                    matrix: None,
                    space: Default::default(),
                }),
                ..StrokeStyle::default()
            });
        let node = stage.scene.create_view(graphics);
        stage.scene.add_child(parent, node).unwrap();
    }
    stage.frame();
    stage.scene.destroy(parent).unwrap();
    stage.frame();
    for texture in [fill, stroke] {
        assert!(stage.scene.textures.contains(texture.source()));
        stage.scene.textures.destroy(texture.source());
    }
    assert!(!stage.frame().needs_frame);
    assert!(stage.scene.textures.is_empty());
}

#[test]
fn nodes_of_graphics_have_round_pixels() {
    let mut stage = Stage::new();
    let node = stage.add(Graphics::new());
    assert!(!stage.scene.round_pixels(node));
    stage.scene.set_round_pixels(node, true).unwrap();
    assert!(stage.scene.round_pixels(node));
}
