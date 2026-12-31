use super::views::{Measured, Ruler};
use super::{Log, Stage};
use crate::bounds::Bounds;
use crate::interface::{
    EmitContext, FrameErrorKind, Structure, UpdateContext, ValidateContext, View,
};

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
    let report = stage.update();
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
