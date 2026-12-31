use super::views::{Part, Puppet, Row, Sketch, UVS};
use super::{Log, Stage};
use crate::bounds::Bounds;
use crate::interface::{
    BlendMode, Effects, ElementDesc, ElementKey, EmitContext, Filter, FilterProgram, FrameInput,
    GeometryRef, NodeKind, Payload, PipeId, Structure, TextureDescriptor, UpdateContext,
    ValidateContext, View,
};
use crate::math::Matrix;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn a_new_texture_updates_by_key_without_a_rebuild() {
    let mut stage = Stage::new();
    let mut texture = |size: u32| {
        let pixels = vec![0; (size * size * 4) as usize];
        let descriptor = TextureDescriptor::new(size, size);
        stage.scene.textures.create(descriptor, pixels).unwrap()
    };
    let (first, second) = (texture(4), texture(8));
    let log = Log::default();
    let parts: Vec<_> = (0..40).map(|key| Part::new(key, 0.0)).collect();
    let node = stage.add(Puppet::new("a", &log, &parts));
    stage.frame();

    let view = stage.scene.view_mut::<Puppet>(node).unwrap();
    view.parts[7].texture = Some(first);
    view.parts[30].color = [1.0, 0.0, 0.0, 1.0];
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 7).texture, Some(first));
    assert_eq!(stage.element(node, 30).colors[0], [1.0, 0.0, 0.0, 1.0]);

    stage.scene.view_mut::<Puppet>(node).unwrap().parts[7].texture = Some(second);
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 7).texture, Some(second));
}

#[test]
fn moving_tinting_and_fading_leaves_views_alone() {
    let mut stage = Stage::new();
    let log = Log::default();
    let parent = stage.container();
    let node = stage.add_to(parent, Puppet::new("a", &log, &[Part::new(0, 0.0)]));
    stage.frame();
    log.take();

    stage.move_to(parent, 100.0, 0.0);
    stage.move_to(node, 10.0, 1.0);
    stage.scene.set_alpha(parent, 0.5).unwrap();
    stage.scene.set_tint(node, [255, 0, 255]).unwrap();
    assert!(!stage.frame());
    assert_eq!(log.take(), [""; 0]);
    let element = stage.element(node, 0);
    assert_eq!(element.positions[0], [110.0, 1.0]);
    assert_eq!(element.colors[0], [1.0, 0.0, 1.0, 0.5]);
    let recording = stage.renderer.recording();
    assert_eq!(
        (recording.changed_nodes, recording.changed_elements),
        (1, 0)
    );

    // Nothing is left for a frame without changes.
    stage.frame();
    assert_eq!(stage.renderer.recording().changed_nodes, 0);
}

#[test]
fn a_node_can_move_in_every_frame() {
    let mut stage = Stage::new();
    let node = stage.add(Puppet::new("", &Log::default(), &[Part::new(0, 0.0)]));
    stage.frame();
    for x in [1.0, 2.0, 3.0] {
        stage.move_to(node, x, 0.0);
        assert!(!stage.frame());
        assert_eq!(stage.element(node, 0).positions[0], [x, 0.0]);
        assert_eq!(stage.renderer.recording().changed_nodes, 1);
    }
}

#[test]
fn extra_data_is_updated_with_the_element() {
    let mut stage = Stage::new();
    fn desc(data: &[u8; 4]) -> ElementDesc<'_> {
        let geometry = GeometryRef::Quad {
            rect: Rectangle::EMPTY,
            uvs: UVS,
        };
        ElementDesc {
            extras: data,
            ..ElementDesc::new(ElementKey(0), geometry)
        }
    }
    let node = stage.add(Sketch {
        data: [1; 4],
        emit: |data, ctx| ctx.element(&desc(data)),
        update: |data, ctx| ctx.element(&desc(data)),
    });
    stage.frame();
    let view = stage.scene.view_mut::<Sketch<[u8; 4]>>(node).unwrap();
    view.data = [1, 2, 3, 4];
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 0).extras, [1, 2, 3, 4]);
}

#[test]
fn transforms_without_a_meaning_do_no_harm() {
    let mut stage = Stage::new();
    let node = stage.add(Puppet::new("", &Log::default(), &[Part::new(0, 0.0)]));
    let filter = Filter::new(FilterProgram::Pipe {
        pipe: PipeId("filter"),
        parameters: Payload::new(()),
    });
    let effects = Effects {
        filters: Some([filter].into()),
        ..Effects::default()
    };
    stage.scene.set_effects(node, effects).unwrap();
    for value in [f32::NAN, f32::INFINITY, 0.0] {
        stage.move_to(node, value, 1.0);
        for _ in 0..2 {
            stage.frame();
            let [x, _] = stage.element(node, 0).positions[0];
            assert_eq!(x.is_finite(), value.is_finite());
        }
    }
}

#[test]
fn a_render_group_moves_without_touching_its_instructions() {
    let mut stage = Stage::new();
    let log = Log::default();
    let group = stage.container();
    stage.scene.set_render_group(group, true).unwrap();
    let node = stage.add_to(group, Puppet::new("a", &log, &[Part::new(0, 0.0)]));
    stage.frame();

    stage.move_to(group, 7.0, 0.0);
    stage.scene.set_alpha(group, 0.25).unwrap();
    assert!(!stage.frame());
    let recording = stage.renderer.recording();
    assert_eq!(recording.changed_nodes, 0);
    assert_eq!(stage.element(node, 0).positions[0], [7.0, 0.0]);
    assert_eq!(stage.element(node, 0).colors[0][3], 0.25);
}

#[test]
fn hiding_changing_blend_modes_and_reordering_rebuild() {
    let mut stage = Stage::new();
    let log = Log::default();
    let a = stage.add(Puppet::new("a", &log, &[Part::new(0, 0.0)]));
    let b = stage.add(Puppet::new("b", &log, &[Part::new(0, 0.0)]));
    stage.frame();

    stage.scene.set_visible(a, false).unwrap();
    assert!(stage.frame());
    assert_eq!(stage.renderer.recording().order(), [(b, 0)]);

    // A hidden view waits until it is shown.
    log.take();
    stage.scene.view_mut::<Puppet>(a).unwrap().parts[0].x = 1.0;
    assert!(!stage.frame());
    assert_eq!(log.take(), [""; 0]);
    stage.scene.set_visible(a, true).unwrap();
    assert!(stage.frame());
    assert_eq!(stage.element(a, 0).positions[0], [1.0, 0.0]);

    stage.scene.set_blend(b, BlendMode::Add).unwrap();
    assert!(stage.frame());
    assert_eq!(stage.element(b, 0).blend, BlendMode::Add);

    log.take();
    stage.scene.add_child(stage.root, a).unwrap();
    assert!(stage.frame());
    assert_eq!(stage.renderer.recording().order(), [(b, 0), (a, 0)]);
    assert!(!log.take().contains(&"removed a".into()));
}

#[test]
fn a_hidden_root_is_not_drawn_but_a_transparent_one_is() {
    let mut stage = Stage::new();
    stage.add(Puppet::new("a", &Log::default(), &[Part::new(0, 0.0)]));
    stage.scene.set_alpha(stage.root, 0.0).unwrap();
    stage.frame();
    assert_eq!(stage.renderer.recording().elements().count(), 1);
    stage.scene.set_visible(stage.root, false).unwrap();
    assert!(stage.update().errors.is_empty());
    assert!(stage.scene.render_frame().is_none());
}

/// Remembers what it has read while it validated.
struct Reader {
    log: Log,
    read: fn(&ValidateContext<'_>) -> String,
}

impl View for Reader {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        self.log.add((self.read)(ctx));
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

#[test]
fn reading_a_value_subscribes_to_it() {
    let mut stage = Stage::new();
    let logs: [Log; 4] = Default::default();
    let reads: [fn(&ValidateContext<'_>) -> String; 4] = [
        |ctx| ctx.alpha().to_string(),
        |ctx| format!("{:?}", ctx.blend()),
        |ctx| ctx.resolution().to_string(),
        |ctx| ctx.world_transform().tx.to_string(),
    ];
    let group = stage.container();
    stage.scene.set_render_group(group, true).unwrap();
    let inner = stage.container();
    stage.scene.add_child(group, inner).unwrap();
    for (log, read) in logs.iter().zip(reads) {
        let log = log.clone();
        stage.add_to(inner, Reader { log, read });
    }
    let seen = |stage: &mut Stage| {
        stage.frame();
        logs.each_ref().map(|log| log.take().join(","))
    };
    assert_eq!(seen(&mut stage), ["1", "Normal", "1", "0"]);
    assert_eq!(seen(&mut stage), [""; 4]);

    stage.scene.set_alpha(stage.root, 0.5).unwrap();
    assert_eq!(seen(&mut stage), ["0.5", "", "", ""]);
    stage.scene.set_blend(inner, BlendMode::Screen).unwrap();
    assert_eq!(seen(&mut stage), ["", "Screen", "", ""]);
    stage.resolution = 2.0;
    assert_eq!(seen(&mut stage), ["", "", "2", ""]);
    stage.move_to(stage.root, 3.0, 0.0);
    assert_eq!(seen(&mut stage), ["", "", "", "3"]);
    assert_eq!(seen(&mut stage), [""; 4]);
}

#[test]
fn views_do_not_see_what_is_around_the_root() {
    let mut stage = Stage::new();
    let row = stage.add(Row::new(&Log::default()));
    stage.move_to(row, 100.0, 0.0);
    let log = Log::default();
    let [_, node] = [(); 2].map(|()| {
        let read = |ctx: &ValidateContext<'_>| ctx.world_transform().tx.to_string();
        let log = log.clone();
        stage.add_to(row, Reader { log, read })
    });
    stage.move_to(node, 1.0, 0.0);
    stage.frame();
    assert_eq!(log.take(), ["100", "111"]);
    stage.root = node;
    stage.frame();
    assert_eq!(log.take(), ["1"]);
}

#[test]
fn any_node_can_be_the_root_of_a_frame() {
    let mut stage = Stage::new();
    let parent = stage.container();
    stage.move_to(parent, 100.0, 0.0);
    let node = stage.add_to(
        parent,
        Puppet::new("a", &Log::default(), &[Part::new(0, 0.0)]),
    );
    stage.move_to(node, 1.0, 0.0);
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [101.0, 0.0]);

    let root = std::mem::replace(&mut stage.root, node);
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [1.0, 0.0]);
    stage.root = root;
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [101.0, 0.0]);

    let missing = stage.scene.create(NodeKind::Container);
    stage.scene.destroy(missing).unwrap();
    let report = stage.scene.update(&FrameInput {
        root: missing,
        resolution: 1.0,
        delta_ms: 0.0,
    });
    assert_eq!(report.errors.len(), 1);
    assert!(stage.scene.render_frame().is_none());
    assert!(
        stage
            .scene
            .set_transform(missing, Matrix::IDENTITY)
            .is_err()
    );
}
