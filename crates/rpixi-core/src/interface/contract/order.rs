use super::views::{Measured, Part, Puppet, Ruler};
use super::{Log, Stage};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn a_frame_runs_in_the_documented_order() {
    let mut stage = Stage::new();
    let log = Log::default();
    stage.scene.resources.insert(Ruler::new(&log, 10.0));
    let parent = stage.add(Puppet::new("parent", &log, &[Part::new(0, 0.0)]));
    let child = stage.add_to(parent, Puppet::new("child", &log, &[Part::new(0, 0.0)]));
    let sibling = stage.add(Puppet::new("sibling", &log, &[Part::new(0, 0.0)]));
    let callback_log = log.clone();
    let callback = move |_: &mut _, _: &_| callback_log.add("onRender");
    stage
        .scene
        .set_on_render(sibling, Some(Box::new(callback)))
        .unwrap();

    assert!(stage.frame());
    assert_eq!(
        log.take(),
        [
            "onRender",
            "maintain",
            "prepare parent",
            "prepare child",
            "prepare sibling",
            "validate parent",
            "validate child",
            "validate sibling",
            "emit parent",
            "emit child",
            "emit sibling",
        ]
    );

    assert!(!stage.frame());
    assert_eq!(log.take(), ["onRender", "maintain"]);

    stage.scene.view_mut::<Puppet>(child).unwrap().parts[0].x = 5.0;
    assert!(!stage.frame());
    assert_eq!(
        log.take(),
        [
            "onRender",
            "maintain",
            "prepare child",
            "validate child",
            "update child"
        ]
    );
    assert_eq!(stage.renderer.recording().changed_elements, 1);
}

#[test]
fn one_new_structure_emits_the_whole_group_but_no_other() {
    let mut stage = Stage::new();
    let log = Log::default();
    let group = stage.container();
    stage.scene.set_render_group(group, true).unwrap();
    let inside = stage.add_to(group, Puppet::new("inside", &log, &[Part::new(0, 0.0)]));
    let outside = stage.add(Puppet::new("outside", &log, &[Part::new(0, 0.0)]));
    let neighbor = stage.add(Puppet::new("neighbor", &log, &[Part::new(0, 0.0)]));
    stage.frame();
    log.take();

    let view = stage.scene.view_mut::<Puppet>(outside).unwrap();
    view.parts.push(Part::new(1, 20.0));
    stage.scene.view_mut::<Puppet>(inside).unwrap().parts[0].x = 5.0;
    let report = stage.update();
    let root = stage.scene.render_group(stage.root).unwrap();
    assert_eq!(report.rebuilt_groups, [root]);
    assert_eq!(report.updated_views, [inside]);
    let log = log.take();
    assert!(log.contains(&"emit outside".into()) && log.contains(&"emit neighbor".into()));
    assert!(!log.contains(&"emit inside".into()) && !log.contains(&"prepare neighbor".into()));

    let order = stage.draw().order();
    assert_eq!(
        order,
        [(inside, 0), (outside, 0), (outside, 1), (neighbor, 0)]
    );
    assert_eq!(stage.renderer.recording().full_reads, [root]);

    stage.scene.set_visible(inside, false).unwrap();
    let group = stage.scene.render_group(group).unwrap();
    assert_eq!(stage.update().rebuilt_groups, [group]);
}

#[test]
fn a_view_can_be_told_to_run_again() {
    let mut stage = Stage::new();
    let log = Log::default();
    let node = stage.add(Puppet::new("a", &log, &[Part::new(0, 0.0)]));
    stage.frame();
    log.take();
    stage.scene.mark_changed(node).unwrap();
    assert!(!stage.frame());
    assert_eq!(log.take(), ["prepare a", "validate a", "update a"]);
}

#[test]
fn bounds_are_up_to_date_when_they_are_read() {
    let mut stage = Stage::new();
    let log = Log::default();
    stage.scene.resources.insert(Ruler::new(&log, 10.0));
    let node = stage.add(Measured::new("a", &log));
    let width = |stage: &mut Stage| stage.scene.local_bounds(node).unwrap().width();
    // Before the first frame.
    assert_eq!(width(&mut stage), 10.0);

    stage.frame();
    log.take();
    {
        let mut ruler = stage.scene.resources.get_mut::<Ruler>().unwrap();
        ruler.width = 30.0;
        ruler.version += 1;
    }
    assert_eq!(width(&mut stage), 30.0);
    assert_eq!(width(&mut stage), 30.0);
    assert_eq!(log.take(), ["prepare a"]);

    // The next frame still draws the new width.
    assert!(!stage.frame());
    assert_eq!(log.take(), ["maintain", "validate a", "update a"]);
    assert_eq!(stage.element(node, 0).positions[2], [30.0, 10.0]);
}
