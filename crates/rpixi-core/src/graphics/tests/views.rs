use std::f32::consts::PI;
use std::rc::Rc;

use super::{new_source, new_texture};
use crate::graphics::{GradientTextures, Graphics, GraphicsContext, SmoothGraphics};
use crate::interface::testing::{DrawnElement, Recording, RecordingRenderer};
use crate::interface::{
    BlendMode, ColorStop, FillStyle, FrameInput, FrameReport, Gradient, GradientKind,
    GradientOptions, LineJoin, MaterialId, NodeId, NodeKind, Paint, Pattern, RenderOptions,
    Renderer, Repetition, StrokeStyle, Texture, TextureFrame, TextureSpace, Topology, View,
    WrapMode,
};
use crate::math::{Matrix, Point};
use crate::scene::Scene;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

pub struct Stage {
    pub scene: Scene,
    pub root: NodeId,
    renderer: RecordingRenderer,
}

impl Stage {
    pub fn new() -> Self {
        let mut scene = Scene::new();
        scene.resources.insert(GradientTextures::new());
        Self {
            root: scene.create(NodeKind::Container),
            scene,
            renderer: RecordingRenderer::new(),
        }
    }

    pub fn add(&mut self, view: impl View) -> NodeId {
        let node = self.scene.create_view(view);
        self.scene.add_child(self.root, node).unwrap();
        node
    }

    /// Draws a frame. The renderer fails if a change was not listed.
    pub fn frame(&mut self) -> FrameReport {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let mut frame = self.scene.render_frame().unwrap();
        let options = RenderOptions::default();
        self.renderer.render(&mut frame, &options).unwrap();
        report
    }

    pub fn recording(&self) -> &Recording {
        self.renderer.recording()
    }

    pub fn elements(&self) -> Vec<&DrawnElement> {
        self.recording().elements().collect()
    }
}

pub fn gradient() -> Rc<Gradient> {
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(1.0, 0.0),
    };
    let stop = |offset, color| ColorStop { offset, color };
    let stops = vec![
        stop(0.0, [1.0, 0.0, 0.0, 1.0]),
        stop(1.0, [0.0, 0.0, 1.0, 1.0]),
    ];
    Rc::new(Gradient::new(kind, stops, GradientOptions::default()))
}

#[test]
fn static_shapes_are_divided_into_triangles_once() {
    let mut stage = Stage::new();
    let graphics = Graphics::new();
    let context = graphics.context().clone();
    for index in 0..10 {
        context.circle(index as f32 * 10.0, 0.0, 5.0).fill("red");
        context.stroke(StrokeStyle::new(2.0, "blue"));
    }
    let node = stage.add(graphics);
    assert_eq!(stage.frame().counters.triangulations, 20);
    for index in 0..5 {
        let moved = Matrix::new(1.0, 0.0, 0.0, 1.0, index as f32, 0.0);
        stage.scene.set_transform(node, moved).unwrap();
        stage.scene.set_alpha(node, index as f32 / 5.0).unwrap();
        stage.scene.set_tint(node, [index, 0, 0]).unwrap();
        let report = stage.frame();
        assert_eq!(report.counters.triangulations, 0);
        assert!(report.rebuilt_groups.is_empty());
    }
    context.circle(0.0, 50.0, 5.0).fill("green");
    assert_eq!(stage.frame().counters.triangulations, 21);
    assert_eq!(stage.frame().counters.triangulations, 0);
}

#[test]
fn views_share_the_triangles_of_a_context() {
    let mut stage = Stage::new();
    let context = GraphicsContext::new();
    context.circle(0.0, 0.0, 5.0).fill("red");
    for _ in 0..100 {
        stage.add(Graphics::from_context(context.clone()));
    }
    assert_eq!(stage.frame().counters.triangulations, 1);
    assert_eq!(stage.elements().len(), 100);

    context.clear().rect(0.0, 0.0, 10.0, 10.0).fill("blue");
    let report = stage.frame();
    assert_eq!(report.counters.triangulations, 1);
    let is_blue = |element: &&DrawnElement| element.colors == [[0.0, 0.0, 1.0, 1.0]; 4];
    assert!(stage.elements().iter().all(is_blue));
}

/// As animated drawings do every frame.
fn redraw(context: &GraphicsContext, time: f32) {
    context.clear();
    context
        .rect(time, 0.0, 50.0, 50.0)
        .fill([time / 10.0, 0.5, 0.5]);
    context
        .move_to(0.0, 0.0)
        .bezier_curve_to(50.0, 0.0, 50.0, 80.0, 0.0, 80.0, Some(0.2));
    context
        .line_to(time, 200.0)
        .stroke(StrokeStyle::new(5.0, [0.5, time / 10.0, 0.0]));
    context
        .poly([0.0, 0.0, 100.0, 0.0, 50.0, 20.0 + time], true)
        .fill("red");
}

#[test]
fn drawing_the_same_shapes_again_keeps_instructions_and_memory() {
    let mut stage = Stage::new();
    let graphics = Graphics::new();
    let context = graphics.context().clone();
    redraw(&context, 0.0);
    let node = stage.add(graphics);
    stage.frame();

    let mut addresses = Vec::new();
    for time in 1..10 {
        redraw(&context, time as f32);
        let report = stage.frame();
        assert!(report.rebuilt_groups.is_empty());
        assert_eq!(report.updated_views, [node]);
        assert_eq!(stage.elements()[0].positions[0], [time as f32, 0.0]);

        let counters = &mut crate::interface::Counters::default();
        let geometry = context.geometry(false, &mut stage.scene.textures, counters);
        let vertices = geometry.runs()[0].vertices.clone();
        addresses.push(geometry.positions(&vertices).as_ptr());
    }
    assert_eq!(
        addresses[2..]
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        2
    );

    // Another number of vertices is a new structure.
    context.circle(0.0, 0.0, 5.0).fill("red");
    assert_eq!(stage.frame().rebuilt_groups.len(), 1);
}

#[test]
fn a_node_can_show_another_context() {
    let mut stage = Stage::new();
    let [first, second] = [10.0, 20.0].map(|size| {
        let context = GraphicsContext::new();
        context.rect(0.0, 0.0, size, size).fill("red");
        context
    });
    let node = stage.add(Graphics::from_context(first.clone()));
    stage.frame();
    let view = stage.scene.view_mut::<Graphics>(node).unwrap();
    view.set_context(second.clone());
    stage.scene.mark_changed(node).unwrap();
    stage.frame();
    assert_eq!(stage.elements()[0].positions[3], [20.0, 20.0]);

    first.rect(0.0, 0.0, 99.0, 99.0).fill("red");
    assert!(stage.frame().updated_views.is_empty());
    second.rect(0.0, 0.0, 30.0, 30.0).fill("red");
    stage.frame();
    assert_eq!(stage.scene.local_bounds(node).unwrap().width(), 30.0);
}

/// Each context counts its own changes, so the same number does not mean the same elements.
#[test]
fn a_context_with_other_elements_replaces_all_elements() {
    let mut stage = Stage::new();
    let texture = new_texture(&mut stage.scene.textures, 4, 4);
    let first = GraphicsContext::new();
    first.rect(0.0, 0.0, 10.0, 10.0).fill(&texture);
    let second = GraphicsContext::new();
    second.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    second.rect(0.0, 0.0, 10.0, 10.0).fill(gradient());
    let node = stage.add(Graphics::from_context(first));
    stage.frame();
    assert_eq!(stage.elements().len(), 1);

    let view = stage.scene.view_mut::<Graphics>(node).unwrap();
    view.set_context(second);
    stage.scene.mark_changed(node).unwrap();
    assert_eq!(stage.frame().rebuilt_groups.len(), 1);
    assert_eq!(stage.elements().len(), 2);

    // Only the first context used this texture.
    texture.set_frame(TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, 2.0, 2.0)),
        ..TextureFrame::default()
    });
    let report = stage.frame();
    assert!(report.updated_views.is_empty() && report.rebuilt_groups.is_empty());
}

#[test]
fn removed_nodes_do_not_listen_any_more() {
    let mut stage = Stage::new();
    let texture = new_texture(&mut stage.scene.textures, 4, 4);
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill(&texture);
    let node = stage.add(Graphics::from_context(context.clone()));
    stage.frame();
    stage.scene.destroy(node).unwrap();
    stage.frame();
    context.clear();
    texture.set_frame(TextureFrame::default());
    assert!(!stage.frame().needs_frame);
}

#[test]
fn shapes_with_the_same_texture_are_one_element() {
    let mut stage = Stage::new();
    let texture = new_texture(&mut stage.scene.textures, 4, 4);
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    graphics.rect(20.0, 0.0, 10.0, 10.0).fill("blue");
    graphics.rect(40.0, 0.0, 10.0, 10.0).fill(&texture);
    graphics.rect(60.0, 0.0, 10.0, 10.0).fill("green");
    stage.add(graphics);
    stage.frame();
    let elements = stage.elements();
    assert_eq!(elements.len(), 3);
    assert_eq!(elements[0].colors[0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(elements[0].colors[7], [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(elements[1].texture, Some(texture.source()));
    assert!(
        elements
            .iter()
            .all(|element| element.blend == BlendMode::Normal)
    );
}

#[test]
fn tint_and_alpha_of_the_node_are_applied() {
    let mut stage = Stage::new();
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, 10.0, 10.0).fill_with_current();
    let node = stage.add(graphics);
    stage.frame();
    assert_eq!(stage.elements()[0].colors[0], [1.0; 4]);
    let red = crate::color::Color::new("red").unwrap();
    stage
        .scene
        .set_tint(node, red.to_uint8_rgb_array())
        .unwrap();
    stage.scene.set_alpha(node, 0.5).unwrap();
    stage.frame();
    assert_eq!(stage.elements()[0].colors[0], [1.0, 0.0, 0.0, 0.5]);
}

/// As upstream, there is only a warning.
#[test]
fn graphics_are_not_meant_to_have_children_but_can() {
    let mut stage = Stage::new();
    let node = stage.add(Graphics::new());
    assert!(!stage.scene.kind(node).unwrap().accepts_children());
    let child = stage.scene.create(NodeKind::Container);
    assert_eq!(stage.scene.add_child(node, child), Ok(()));
    assert_eq!(stage.scene.children(node), [child]);
}

#[test]
fn hits_and_bounds_of_a_node() {
    let mut stage = Stage::new();
    let graphics = Graphics::new();
    graphics.circle(50.0, 50.0, 50.0).fill("red");
    graphics.circle(50.0, 50.0, 20.0).cut();
    let node = stage.add(graphics);
    let mut is_hit = |x, y| stage.scene.view_contains(node, Point::new(x, y)).unwrap();
    assert!(is_hit(10.0, 50.0));
    assert!(!is_hit(50.0, 50.0));
    assert!(!is_hit(2.0, 2.0));
}

#[test]
fn gradient_textures_live_as_long_as_their_gradient() {
    let mut stage = Stage::new();
    let graphics = Graphics::new();
    let context = graphics.context().clone();
    let gradient = gradient();
    context.rect(0.0, 0.0, 10.0, 10.0).fill(&gradient);
    stage.add(graphics);
    stage.frame();
    let texture = stage.elements()[0].texture.unwrap();
    assert_eq!(stage.elements()[0].uvs[0], [0.0, 0.0]);
    assert_eq!(stage.elements()[0].uvs[1], [1.0, 0.0]);

    // Drawing with the same gradient again needs no new texture.
    context.clear().rect(0.0, 0.0, 20.0, 10.0).fill(&gradient);
    let report = stage.frame();
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(stage.elements()[0].texture, Some(texture));
    assert_eq!(stage.scene.textures.len(), 1);

    drop(gradient);
    context.clear();
    // The triangles from before the last change are kept until the next one.
    context.fill("red").clear();
    for _ in 0..3 {
        stage.frame();
    }
    context.rect(0.0, 0.0, 1.0, 1.0).fill("red");
    for _ in 0..3 {
        context.clear().rect(0.0, 0.0, 1.0, 1.0).fill("red");
        stage.frame();
    }
    assert!(!stage.scene.textures.contains(texture));
}

#[test]
fn a_scene_without_gradient_textures_reports_it_and_draws_the_color() {
    let mut stage = Stage::new();
    stage.scene.resources.remove::<GradientTextures>();
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, 10.0, 10.0).fill(gradient());
    stage.add(graphics);
    let report = stage.scene.update(&FrameInput {
        root: stage.root,
        resolution: 1.0,
        delta_ms: 16.0,
    });
    assert_eq!(report.errors.len(), 1);
    let mut frame = stage.scene.render_frame().unwrap();
    let options = RenderOptions::default();
    stage.renderer.render(&mut frame, &options).unwrap();
    let elements = stage.elements();
    assert_eq!(elements.len(), 1);
    assert_eq!(elements[0].texture, None);
    assert_eq!(elements[0].colors, [[1.0; 4]; 4]);
}

#[test]
fn texture_coordinates_follow_the_texture() {
    let mut stage = Stage::new();
    let source = new_source(&mut stage.scene.textures, 100, 100);
    let frame = |width| TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, width, 50.0)),
        ..TextureFrame::default()
    };
    let texture = Texture::new(source, frame(50.0));
    let graphics = Graphics::new();
    graphics.texture(&texture, "white", 10.0, 0.0, None, None);
    let node = stage.add(graphics);
    stage.frame();
    assert_eq!(stage.elements()[0].uvs[3], [0.5, 0.5]);
    assert_eq!(stage.scene.local_bounds(node).unwrap().width(), 50.0);

    texture.set_frame(frame(80.0));
    let report = stage.frame();
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(stage.elements()[0].uvs[3], [0.8, 0.5]);
    assert_eq!(stage.scene.local_bounds(node).unwrap().width(), 80.0);

    stage.scene.textures.set_resolution(source, 2.0).unwrap();
    stage.frame();
    assert_eq!(stage.elements()[0].uvs[3], [1.6, 1.0]);
}

#[test]
fn a_texture_without_a_frame_has_the_size_of_its_source() {
    let mut stage = Stage::new();
    let texture = new_texture(&mut stage.scene.textures, 30, 20);
    let context = GraphicsContext::new();
    context.translate(100.0, 0.0).scale(2.0, 2.0);
    context.texture(&texture, "yellow", 0.0, 0.0, None, None);
    let node = stage.add(Graphics::from_context(context));
    let bounds = stage.scene.local_bounds(node).unwrap();
    assert_eq!(
        [bounds.min_x, bounds.max_x, bounds.max_y],
        [200.0, 260.0, 40.0]
    );
}

#[test]
fn patterns_repeat_in_their_direction() {
    let mut stage = Stage::new();
    let graphics = Graphics::new();
    let mut sources = Vec::new();
    for repetition in [Repetition::Repeat, Repetition::RepeatX] {
        let texture = new_texture(&mut stage.scene.textures, 10, 10);
        sources.push(texture.source());
        let pattern = Pattern {
            repetition,
            ..Pattern::new(texture)
        };
        graphics.rect(0.0, 0.0, 20.0, 20.0).fill(pattern);
    }
    stage.add(graphics);
    stage.frame();
    assert_eq!(stage.elements()[0].uvs[3], [2.0, 2.0]);
    let wrap = |index: usize| {
        let source = stage.scene.textures.get(sources[index]).unwrap();
        source.descriptor().style.wrap
    };
    assert_eq!(wrap(0), [WrapMode::Repeat; 3]);
    assert_eq!(wrap(1)[..2], [WrapMode::Repeat, WrapMode::ClampToEdge]);
}

#[test]
fn local_patterns_cover_each_shape_with_a_copy() {
    let mut stage = Stage::new();
    let source = new_source(&mut stage.scene.textures, 100, 100);
    let frame = TextureFrame {
        frame: Some(Rectangle::new(0.0, 0.0, 50.0, 20.0)),
        ..TextureFrame::default()
    };
    // The frame has no effect on the size of the copies.
    let global = Pattern::new(Texture::new(source, frame));
    let local = Pattern {
        space: TextureSpace::Local,
        ..global.clone()
    };
    let quartered = Pattern {
        transform: Matrix::new(0.5, 0.0, 0.0, 0.5, 0.0, 0.0),
        ..local.clone()
    };
    let context = GraphicsContext::new();
    context.rect(10.0, 0.0, 30.0, 10.0).fill(local.clone());
    context.rect(200.0, 50.0, 5.0, 5.0).fill(local.clone());
    context.rect(10.0, 0.0, 30.0, 10.0).fill(quartered);
    context.rect(100.0, 0.0, 50.0, 20.0).fill(global);
    stage.add(Graphics::from_context(context.clone()));
    stage.frame();
    let elements = stage.elements();
    let corners = |quad: usize| {
        let uvs = &elements[0].uvs[quad * 4..][..4];
        [uvs[0], uvs[3]]
    };
    assert_eq!(corners(0), [[0.0, 0.0], [1.0, 1.0]]);
    assert_eq!(corners(1), [[0.0, 0.0], [1.0, 1.0]]);
    assert_eq!(corners(2), [[0.0, 0.0], [2.0, 2.0]]);
    assert_eq!(corners(3), [[1.0, 0.0], [1.5, 0.2]]);

    // Lines are padded by their whole width, although only half of it is outside.
    context.clear().rect(10.0, 10.0, 80.0, 80.0);
    context.stroke(StrokeStyle {
        width: 10.0,
        fill: FillStyle {
            paint: Paint::Pattern(Rc::new(local)),
            ..FillStyle::default()
        },
        ..StrokeStyle::default()
    });
    stage.frame();
    let uvs = stage.elements()[0].uvs.iter().flatten();
    let [low, high] = uvs.fold([f32::MAX, f32::MIN], |[low, high], uv| {
        [low.min(*uv), high.max(*uv)]
    });
    assert!((low - 0.05).abs() < 1.0e-6 && (high - 0.95).abs() < 1.0e-6);
}

fn geometry(context: &GraphicsContext) -> Rc<crate::graphics::build::GraphicsGeometry> {
    let mut library = crate::interface::TextureLibrary::default();
    context.geometry(
        false,
        &mut library,
        &mut crate::interface::Counters::default(),
    )
}

fn positions(geometry: &crate::graphics::build::GraphicsGeometry) -> Vec<[f32; 2]> {
    let runs = geometry.runs().iter();
    let positions = runs.flat_map(|run| geometry.positions(&run.vertices));
    positions.copied().collect()
}

#[test]
fn pixel_lines_are_lines() {
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0);
    context.stroke(StrokeStyle {
        pixel_line: true,
        ..StrokeStyle::default()
    });
    let geometry = geometry(&context);
    let run = &geometry.runs()[0];
    assert_eq!(run.topology, Topology::LineList);
    assert_eq!(geometry.indices(&run.indices).len(), 8);
}

/// As in the demo `graphics_fill_stroke_gradient`, whose animation goes through 0.
#[test]
fn strokes_can_have_a_negative_width() {
    let sorted_positions = |width, join| {
        let context = GraphicsContext::new();
        context
            .move_to(0.0, 0.0)
            .line_to(100.0, 0.0)
            .line_to(100.0, 100.0);
        context.stroke(StrokeStyle {
            join,
            ..StrokeStyle::new(width, "red")
        });
        let geometry = geometry(&context);
        let mut positions = positions(&geometry);
        positions.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        positions
    };
    for join in [LineJoin::Miter, LineJoin::Bevel, LineJoin::Round] {
        for width in [-10.0, -0.5, -0.0, 0.0] {
            let positions = sorted_positions(width, join);
            assert!(
                positions.iter().flatten().all(|value| value.is_finite()),
                "{width} {join:?}"
            );
        }
    }

    let mut stage = Stage::new();
    let graphics = Graphics::new();
    let context = graphics.context().clone();
    stage.add(graphics);
    let gradient = gradient();
    for time in 0..20 {
        context.clear().circle(0.0, 0.0, 50.0).fill(&gradient);
        context.stroke(StrokeStyle::new(
            (time as f32 * PI / 5.0).sin() * 100.0,
            &gradient,
        ));
        stage.frame();
    }
}

#[test]
fn another_material_is_used_for_all_elements() {
    let mut stage = Stage::new();
    let graphics = Graphics::new();
    let context = graphics.context().clone();
    context.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    stage.add(graphics);
    stage.frame();
    assert_eq!(stage.elements()[0].material, MaterialId::DEFAULT);
    context.set_material(Some(MaterialId("dashes")));
    assert_eq!(stage.frame().rebuilt_groups.len(), 1);
    assert_eq!(stage.elements()[0].material, MaterialId("dashes"));
}

#[test]
fn smooth_graphics_have_extra_numbers_for_every_vertex() {
    let mut stage = Stage::new();
    let texture = new_texture(&mut stage.scene.textures, 4, 4);
    let graphics = SmoothGraphics::new();
    graphics.circle(0.0, 0.0, 10.0).fill("red");
    graphics.star(0.0, 0.0, 5, 40.0, 20.0, 0.0).fill("red");
    graphics.move_to(0.0, 0.0).line_to(10.0, 0.0).stroke("blue");
    graphics.rect(0.0, 0.0, 10.0, 10.0).fill(&texture);
    let node = stage.add(graphics);
    assert_eq!(stage.frame().counters.triangulations, 4);
    let elements = stage.elements();
    assert_eq!(elements.len(), 2);
    for (element, material, count) in [
        (elements[0], SmoothGraphics::MATERIAL, 10),
        (elements[1], SmoothGraphics::TEXTURED_MATERIAL, 16),
    ] {
        assert_eq!(element.material, material);
        assert_eq!(element.extras.len(), element.positions.len() * count * 4);
    }
    assert_eq!(stage.frame().counters.triangulations, 0);
    let bounds = stage.scene.local_bounds(node).unwrap();
    assert_eq!(bounds.min_y, -40.0);
}
