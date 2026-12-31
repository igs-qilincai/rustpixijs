use super::views::{Part, Puppet, Sketch};
use super::{Log, Stage};
use crate::interface::{
    BlendMode, ContractError, Effects, ElementKey, FrameErrorKind, FrameReport, Mask, NodeId,
    NodeKind, Payload, PipeId, SceneError,
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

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
fn polygon_masks_and_elements_share_their_keys() {
    let mut stage = Stage::new();
    stage.add(Sketch {
        data: (),
        emit: |(), ctx| {
            for _ in 0..2 {
                ctx.begin_polygon_mask(ElementKey(1), &[]);
                ctx.end_section();
            }
            ctx.custom(
                ElementKey(1),
                PipeId("pipe"),
                BlendMode::Inherit,
                Payload::new(()),
            );
        },
        update: |(), _| {},
    });
    let report = stage.update();
    let duplicate = &ContractError::DuplicateKey(ElementKey(1));
    // The second one could not begin, so there is nothing to end either.
    assert_eq!(
        contract_errors(&report),
        [duplicate, &ContractError::NoOpenSection, duplicate]
    );
    stage.draw();
}

#[test]
fn views_cannot_end_the_sections_around_them() {
    let mut stage = Stage::new();
    let node = stage.add(Sketch {
        data: (),
        emit: |(), ctx| ctx.end_section(),
        update: |(), _| {},
    });
    let effects = Effects {
        color_mask: Some([true; 4]),
        ..Effects::default()
    };
    stage.scene.set_effects(node, effects).unwrap();
    let report = stage.update();
    assert_eq!(contract_errors(&report), [&ContractError::NoOpenSection]);
    stage.draw();
}

#[test]
fn nothing_becomes_a_part_of_itself_through_masks() {
    let mut stage = Stage::new();
    let [user, mask, inner, other] = [(); 4].map(|()| stage.container());
    let scene = &mut stage.scene;
    // A mask can lie inside of what it masks.
    scene.add_child(user, mask).unwrap();
    scene.set_mask(user, Some(Mask::new(mask))).unwrap();
    scene.add_child(mask, inner).unwrap();
    scene.set_mask(inner, Some(Mask::new(other))).unwrap();
    for part in [user, mask, inner, other] {
        let result = scene.set_mask(other, Some(Mask::new(part)));
        assert_eq!(result, Err(SceneError::Cycle(part)));
    }
    assert_eq!(scene.add_child(other, user), Err(SceneError::Cycle(user)));
    assert_eq!(scene.add_child(other, inner), Err(SceneError::Cycle(inner)));
    assert_eq!(scene.parent(inner), Some(mask));

    // Nothing remains of a mask that was replaced or whose user was deleted.
    scene.set_mask(inner, None).unwrap();
    scene.add_child(other, user).unwrap();
    scene.destroy(user).unwrap();
    assert_eq!(scene.children(other), []);
    stage.frame();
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

    let twice = stage.add(Sketch {
        data: NodeId::default(),
        emit: |child, ctx| (0..2).for_each(|_| ctx.child(*child)),
        update: |_, _| {},
    });
    let child = stage.add_to(twice, Puppet::new("", &log, &[Part::new(0, 0.0)]));
    stage.scene.view_mut::<Sketch<NodeId>>(twice).unwrap().data = child;
    stage.scene.destroy(parent).unwrap();
    let report = stage.update();
    assert_eq!(
        contract_errors(&report),
        [&ContractError::ChildTwice(child)]
    );
    assert_eq!(stage.draw().order(), [(child, 0)]);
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
