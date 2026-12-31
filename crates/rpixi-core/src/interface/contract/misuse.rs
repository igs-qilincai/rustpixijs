use super::views::{Part, Puppet};
use super::{Log, Stage};
use crate::interface::{
    ContractError, ElementKey, FrameErrorKind, FrameReport, Mask, NodeId, NodeKind, SceneError,
};

fn contract_errors(report: &FrameReport) -> Vec<&ContractError> {
    let errors = report.errors.iter().map(|error| match &error.kind {
        FrameErrorKind::Contract(error) => error,
        other => panic!("{other}"),
    });
    errors.collect()
}

#[test]
fn an_update_that_does_not_fit_rebuilds_in_the_same_frame() {
    let mut stage = Stage::new();
    let node = stage.add(Puppet::new("a", &Log::default(), &[Part::new(0, 0.0)]));
    stage.frame();

    // The view adds an element, but claims that nothing changed.
    let view = stage.scene.view_mut::<Puppet>(node).unwrap();
    view.silent = true;
    view.parts.push(Part::new(1, 20.0));
    let report = stage.update();
    assert_eq!(
        contract_errors(&report),
        [&ContractError::UnknownKey(ElementKey(1))]
    );
    assert_eq!(report.errors[0].node, Some(node));
    assert_eq!(report.rebuilt_groups.len(), 1);
    assert_eq!(stage.draw().order(), [(node, 0), (node, 1)]);
    assert!(!stage.frame());
}

#[test]
fn a_key_that_is_used_twice_keeps_its_first_element() {
    let mut stage = Stage::new();
    let parts = [Part::new(3, 0.0), Part::new(3, 50.0)];
    let node = stage.add(Puppet::new("a", &Log::default(), &parts));
    let report = stage.update();
    assert_eq!(
        contract_errors(&report),
        [&ContractError::DuplicateKey(ElementKey(3))]
    );
    stage.draw();
    assert_eq!(stage.renderer.recording().order(), [(node, 3)]);
    assert_eq!(stage.element(node, 3).positions[0], [0.0, 0.0]);
}

#[test]
fn only_children_can_be_inserted_and_only_once() {
    let mut stage = Stage::new();
    let log = Log::default();
    let stranger = stage.add(Puppet::new("stranger", &log, &[Part::new(0, 0.0)]));
    let parent = stage.add(Puppet::new("parent", &log, &[Part::new(0, 0.0)]));
    stage.scene.view_mut::<Puppet>(parent).unwrap().child = Some(stranger);
    let report = stage.update();
    // Once from `prepare`, once from `emit`.
    assert_eq!(report.errors.len(), 2);
    assert_eq!(stage.draw().order(), [(stranger, 0), (parent, 0)]);

    // An id that is not valid any more.
    stage.scene.destroy(stranger).unwrap();
    assert_eq!(stage.update().errors.len(), 1);
    assert_eq!(stage.draw().order(), [(parent, 0)]);
}

#[test]
fn impossible_changes_of_the_scene_leave_it_as_it_was() {
    let mut stage = Stage::new();
    let outer = stage.container();
    let inner = stage.scene.create(NodeKind::Container);
    stage.scene.add_child(outer, inner).unwrap();
    let scene = &mut stage.scene;
    assert_eq!(scene.add_child(inner, outer), Err(SceneError::Cycle(outer)));
    assert_eq!(scene.add_child(outer, outer), Err(SceneError::Cycle(outer)));
    assert_eq!(
        scene.set_mask(inner, Some(Mask::new(outer))),
        Err(SceneError::Cycle(outer))
    );
    let unknown = NodeId::default();
    assert_eq!(
        scene.add_child(outer, unknown),
        Err(SceneError::UnknownNode(unknown))
    );
    assert_eq!(scene.children(outer), [inner]);
    assert_eq!(scene.children(unknown), []);
    assert_eq!(scene.view::<Puppet>(outer).map(|_| ()), None);

    let sprite = scene.create(crate::scene::Sprite::default());
    assert_eq!(
        scene.add_child(sprite, inner),
        Err(SceneError::NoChildrenAllowed(sprite))
    );
    stage.frame();
}
