use super::views::{Part, Puppet};
use super::{Log, Stage};
use crate::interface::{NodeKind, TextureDescriptor};
use crate::scene::Sprite;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn views_are_told_when_they_leave_the_scene() {
    let mut stage = Stage::new();
    let log = Log::default();
    let group = stage.container();
    let parent = stage.add_to(group, Puppet::new("parent", &log, &[Part::new(0, 0.0)]));
    let child = stage.add_to(parent, Puppet::new("child", &log, &[Part::new(0, 0.0)]));
    // Never prepared, so there is nothing to release.
    stage.scene.set_visible(child, false).unwrap();
    stage.frame();
    log.take();
    stage.scene.detach(group).unwrap();
    assert_eq!(log.take(), ["removed parent"]);

    // Everything starts over when it returns.
    stage.scene.set_visible(child, true).unwrap();
    stage.scene.add_child(stage.root, group).unwrap();
    assert!(stage.frame());
    assert_eq!(
        log.take(),
        [
            "prepare parent",
            "prepare child",
            "validate parent",
            "validate child",
            "emit parent",
            "emit child"
        ]
    );

    stage.scene.destroy(group).unwrap();
    assert_eq!(log.take(), ["removed parent", "removed child"]);
    assert!(!stage.scene.contains(child));
    assert!(stage.frame());
    assert_eq!(stage.renderer.recording().elements().count(), 0);
}

#[test]
fn hiding_and_changing_the_parent_is_no_removal() {
    let mut stage = Stage::new();
    let log = Log::default();
    let other = stage.container();
    let node = stage.add(Puppet::new("a", &log, &[Part::new(0, 0.0)]));
    stage.frame();
    log.take();
    stage.scene.set_visible(node, false).unwrap();
    stage.frame();
    stage.scene.set_visible(node, true).unwrap();
    stage.scene.add_child(other, node).unwrap();
    stage.frame();
    assert_eq!(log.take(), ["emit a"]);
}

#[test]
fn a_detached_node_is_removed_only_once() {
    let mut stage = Stage::new();
    let log = Log::default();
    let node = stage.add(Puppet::new("a", &log, &[Part::new(0, 0.0)]));
    stage.frame();
    log.take();
    stage.scene.detach(node).unwrap();
    stage.scene.destroy(node).unwrap();
    assert_eq!(log.take(), ["removed a"]);
}

#[test]
fn removing_a_node_drops_its_render_group() {
    let mut stage = Stage::new();
    let group = stage.scene.create(NodeKind::Container);
    stage.scene.set_render_group(group, true).unwrap();
    stage.scene.add_child(stage.root, group).unwrap();
    stage.frame();
    assert_eq!(stage.scene.render_groups().len(), 2);
    stage.scene.destroy(group).unwrap();
    assert_eq!(stage.scene.render_groups().len(), 1);
    assert!(stage.frame());
}

#[test]
fn a_view_inside_of_a_group_starts_over_as_well() {
    let mut stage = Stage::new();
    let descriptor = TextureDescriptor::new(1, 1);
    let texture = stage.scene.textures.create(descriptor, vec![0; 4]).unwrap();
    let outer = stage.container();
    let group = stage.container();
    stage.scene.add_child(outer, group).unwrap();
    stage.scene.set_render_group(group, true).unwrap();
    let sprite = stage.scene.create(Sprite::new(texture));
    stage.scene.add_child(group, sprite).unwrap();
    stage.frame();

    stage.scene.detach(outer).unwrap();
    stage.scene.add_child(stage.root, outer).unwrap();
    stage.frame();
    stage.scene.textures.set_resolution(texture, 0.5).unwrap();
    stage.frame();
    assert_eq!(stage.element(sprite, 0).positions[2], [2.0, 2.0]);
}
