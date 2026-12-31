use super::views::{Measured, Ruler};
use super::{Log, Stage};
use crate::bounds::Bounds;
use crate::interface::{
    EmitContext, FrameErrorKind, MaintainContext, NodeId, SharedResource, Structure, Texture,
    TextureDescriptor, TextureFrame, UpdateContext, ValidateContext, View,
};
use crate::scene::Sprite;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn stage_with_ruler() -> (Stage, Log) {
    let mut stage = Stage::new();
    let log = Log::default();
    stage.scene.resources.insert(Ruler::new(&log, 10.0));
    stage.add(Measured::new("a", &log));
    stage.add(Measured::new("b", &log));
    stage.frame();
    log.take();
    (stage, log)
}

#[test]
fn a_new_version_runs_all_views_that_used_the_resource() {
    let (mut stage, log) = stage_with_ruler();
    let puppet = super::views::Puppet::new("c", &log, &[]);
    stage.add(puppet);
    stage.frame();
    log.take();

    stage.scene.resources.get_mut::<Ruler>().unwrap().next_width = Some(20.0);
    assert!(!stage.frame());
    assert_eq!(
        log.take(),
        [
            "maintain",
            "prepare a",
            "prepare b",
            "validate a",
            "validate b",
            "update a",
            "update b"
        ]
    );
    let widths = stage.renderer.recording().elements();
    assert!(widths.map(|element| element.positions[1][0]).eq([20.0; 2]));
}

/// Knows for which nodes it keeps something.
struct Register(Vec<NodeId>);

impl SharedResource for Register {
    fn version(&self) -> u64 {
        0
    }

    fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
        self.0.retain(|node| ctx.node_exists(*node));
    }
}

#[test]
fn maintenance_finds_out_which_nodes_are_gone() {
    let mut stage = Stage::new();
    let [deleted, detached, other] = [(); 3].map(|()| stage.container());
    stage
        .scene
        .resources
        .insert(Register(vec![deleted, detached, other]));
    stage.scene.destroy(deleted).unwrap();
    stage.scene.detach(detached).unwrap();
    stage.frame();
    let register = stage.scene.resources.get::<Register>().unwrap();
    assert_eq!(register.0, [detached, other]);
}

#[test]
fn borrowing_a_resource_mutably_is_no_change() {
    let (mut stage, log) = stage_with_ruler();
    // Without a new version, not even a real change is noticed.
    stage.scene.resources.get_mut::<Ruler>().unwrap().width = 20.0;
    stage.frame();
    assert_eq!(log.take(), ["maintain"]);
}

#[test]
fn adding_and_replacing_a_resource_counts_as_a_change() {
    let mut stage = Stage::new();
    let log = Log::default();
    let node = stage.add(Measured::new("a", &log));
    // The view runs for the query, so the frame passes on what it said.
    stage.scene.local_bounds(node).unwrap();
    let report = stage.update();
    assert_eq!(report.errors.len(), 1);
    assert!(matches!(report.errors[0].kind, FrameErrorKind::View(_)));
    assert_eq!(report.errors[0].node, Some(node));

    stage.scene.resources.insert(Ruler::new(&log, 10.0));
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[2], [10.0, 10.0]);
    stage.scene.resources.insert(Ruler::new(&log, 15.0));
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[2], [15.0, 10.0]);
}

/// Breaks the rule that versions only change before the views run.
struct Meddler;

impl View for Meddler {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        if let Ok(mut ruler) = ctx.resources().get_mut::<Ruler>()
            && ruler.width < 50.0
        {
            ruler.width = 50.0;
            ruler.version += 1;
        }
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

/// Changes the frame of a texture while others may have used it already.
struct Cutter(Texture);

impl View for Cutter {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        self.0.set_frame(TextureFrame {
            frame: Some(Rectangle::new(0.0, 0.0, 1.0, 1.0)),
            ..TextureFrame::default()
        });
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

#[test]
fn observers_that_are_told_too_late_ask_for_another_frame() {
    let mut stage = Stage::new();
    let descriptor = TextureDescriptor::new(2, 2);
    let id = stage.scene.textures.create(descriptor, vec![0; 16]);
    let texture = Texture::from(id.unwrap());
    let sprite = stage.scene.create(Sprite::new(texture.clone()));
    stage.scene.add_child(stage.root, sprite).unwrap();
    let cutter = stage.add(Cutter(texture));
    assert!(stage.update().needs_frame);
    assert!(!stage.update().needs_frame);
    stage.draw();
    assert_eq!(stage.element(sprite, 0).positions[2], [1.0, 1.0]);

    // Nobody observes the texture any more.
    stage.scene.detach(sprite).unwrap();
    stage.scene.mark_changed(cutter).unwrap();
    assert!(!stage.update().needs_frame);
}

#[test]
fn a_version_that_changes_too_late_is_reported_and_caught_up() {
    let (mut stage, _) = stage_with_ruler();
    stage.add(Meddler);
    let report = stage.update();
    assert!(report.needs_frame);
    assert!(matches!(
        report.errors[..],
        [crate::interface::FrameError {
            kind: FrameErrorKind::LateVersion(_),
            ..
        }]
    ));
    assert!(!stage.frame());
    let widths = stage.renderer.recording().elements();
    assert!(widths.map(|element| element.positions[1][0]).eq([50.0; 2]));
}
