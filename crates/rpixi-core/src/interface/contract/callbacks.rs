use std::cell::Cell;
use std::rc::Rc;

use super::views::{Part, Puppet};
use super::{Log, Stage};
use crate::interface::{
    FrameErrorKind, FrameInput, NodeId, OnRender, OnRenderContext, Texture, TextureDescriptor,
    TextureFrame,
};
use crate::scene::{Scene, Sprite};
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn callback(run: impl FnMut(&mut Scene, &OnRenderContext) + 'static) -> Option<OnRender> {
    Some(Box::new(run))
}

fn add_part(stage: &mut Stage, log: &Log) -> NodeId {
    stage.add(Puppet::new("a", log, &[Part::new(0, 0.0)]))
}

#[test]
fn changes_made_in_on_render_are_drawn_in_the_same_frame() {
    let mut stage = Stage::new();
    let log = Log::default();
    let node = add_part(&mut stage, &log);
    let mut time = 0.0;
    let run = callback(move |scene, ctx| {
        time += ctx.delta_ms;
        scene.view_mut::<Puppet>(ctx.node).unwrap().parts[0].x = time;
        if time > 40.0 {
            let node = scene.create_view(Puppet::new("new", &Log::default(), &[Part::new(0, 0.0)]));
            let parent = scene.parent(ctx.node).unwrap();
            scene.add_child(parent, node).unwrap();
        }
    });
    stage.scene.set_on_render(node, run).unwrap();
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [16.0, 0.0]);
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 0).positions[0], [32.0, 0.0]);
    assert!(stage.frame());
    assert_eq!(stage.renderer.recording().elements().count(), 2);
}

#[test]
fn shared_content_can_change_in_on_render() {
    let mut stage = Stage::new();
    let descriptor = TextureDescriptor::new(4, 4);
    let id = stage.scene.textures.create(descriptor, vec![0; 64]);
    let texture = Texture::from(id.unwrap());
    let node = stage.scene.create(Sprite::new(texture.clone()));
    stage.scene.add_child(stage.root, node).unwrap();
    let mut width = 0.0;
    let run = callback(move |_, _| {
        width += 1.0;
        texture.set_frame(TextureFrame {
            frame: Some(Rectangle::new(0.0, 0.0, width, 1.0)),
            ..TextureFrame::default()
        });
    });
    stage.scene.set_on_render(stage.root, run).unwrap();
    for width in [1.0, 2.0, 3.0] {
        assert!(!stage.update().needs_frame);
        stage.draw();
        assert_eq!(stage.element(node, 0).positions[2], [width, 1.0]);
    }
}

#[test]
fn callbacks_run_once_per_frame_for_everything_in_the_scene() {
    let mut stage = Stage::new();
    let count = Rc::new(Cell::new(0));
    let hidden = stage.container();
    stage.scene.set_visible(hidden, false).unwrap();
    let group = stage.container();
    stage.scene.set_render_group(group, true).unwrap();
    let detached = stage.container();
    stage.scene.detach(detached).unwrap();
    for node in [hidden, group, detached] {
        let count = count.clone();
        let run = callback(move |scene, ctx| {
            count.set(count.get() + 1);
            // Reordering does not make it run again.
            let parent = scene.parent(ctx.node).unwrap();
            scene.add_child(parent, ctx.node).unwrap();
        });
        stage.scene.set_on_render(node, run).unwrap();
    }
    stage.frame();
    assert_eq!(count.get(), 2);
    stage.frame();
    assert_eq!(count.get(), 4);
}

#[test]
fn a_callback_can_remove_replace_and_delete_itself() {
    let mut stage = Stage::new();
    let log = Log::default();
    let [removing, replacing, deleting] = [(); 3].map(|()| stage.container());

    let entry = log.clone();
    let run = callback(move |scene, ctx| {
        entry.add("removing");
        scene.set_on_render(ctx.node, None).unwrap();
    });
    stage.scene.set_on_render(removing, run).unwrap();

    let entry = log.clone();
    let run = callback(move |scene, ctx| {
        entry.add("old");
        let entry = entry.clone();
        let run = callback(move |_, _| entry.add("new"));
        scene.set_on_render(ctx.node, run).unwrap();
    });
    stage.scene.set_on_render(replacing, run).unwrap();

    let entry = log.clone();
    let run = callback(move |scene, ctx| {
        entry.add("deleting");
        scene.destroy(ctx.node).unwrap();
    });
    stage.scene.set_on_render(deleting, run).unwrap();

    stage.frame();
    assert_eq!(log.take(), ["removing", "old", "deleting"]);
    assert!(!stage.scene.contains(deleting));
    stage.frame();
    assert_eq!(log.take(), ["new"]);
}

/// PixiJS gives the renderer to the callback. Here, a frame within a frame is refused.
#[test]
fn a_callback_cannot_update_the_scene() {
    let mut stage = Stage::new();
    let log = Log::default();
    let node = add_part(&mut stage, &log);
    let other = stage.container();
    let nested = Rc::new(Cell::new(0));
    for root in [stage.root, other] {
        let nested = nested.clone();
        let run = callback(move |scene, ctx| {
            let report = scene.update(&FrameInput {
                root,
                resolution: ctx.resolution,
                delta_ms: ctx.delta_ms,
            });
            assert_eq!(report.errors.len(), 1);
            let kind = &report.errors[0].kind;
            assert!(matches!(kind, FrameErrorKind::UpdateInCallback));
            assert!(report.rebuilt_groups.is_empty() && report.updated_views.is_empty());
            nested.set(nested.get() + 1);
            // Everything else is still possible.
            scene.view_mut::<Puppet>(node).unwrap().parts[0].x += 1.0;
        });
        stage.scene.set_on_render(root, run).unwrap();
    }
    for (count, x) in [(2, 2.0), (4, 4.0)] {
        let report = stage.update();
        assert!(report.errors.is_empty());
        stage.draw();
        assert_eq!(nested.get(), count);
        assert_eq!(stage.element(node, 0).positions[0], [x, 0.0]);
    }
}

#[test]
fn a_node_that_an_earlier_callback_removed_does_not_run() {
    for remove in [Scene::destroy, Scene::detach] {
        let mut stage = Stage::new();
        let log = Log::default();
        let (first, second) = (stage.container(), stage.container());
        let run = callback(move |scene, _| _ = remove(scene, second));
        stage.scene.set_on_render(first, run).unwrap();
        let entry = log.clone();
        let run = callback(move |_, _| entry.add("second"));
        stage.scene.set_on_render(second, run).unwrap();
        stage.frame();
        assert_eq!(log.take(), [""; 0]);
    }
}

#[test]
fn a_first_callback_added_during_the_phase_waits_for_the_next_frame() {
    let mut stage = Stage::new();
    let log = Log::default();
    let (first, second) = (stage.container(), stage.container());
    let entry = log.clone();
    let run = callback(move |scene, _| {
        let entry = entry.clone();
        let run = callback(move |_, _| entry.add("second"));
        scene.set_on_render(second, run).unwrap();
    });
    stage.scene.set_on_render(first, run).unwrap();
    stage.frame();
    assert_eq!(log.take(), [""; 0]);
    stage.frame();
    assert_eq!(log.take(), ["second"]);
}
