use super::views::{Part, Puppet, Row};
use super::{Log, Stage};
use crate::interface::{BlendMode, CacheOptions, NodeId, NodeState};
use crate::math::Matrix;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn square(stage: &mut Stage, parent: NodeId) -> NodeId {
    stage.add_to(
        parent,
        Puppet::new("", &Log::default(), &[Part::new(0, 0.0)]),
    )
}

/// A row with two squares.
fn row(stage: &mut Stage, log: &Log) -> (NodeId, [NodeId; 2]) {
    let row = stage.add(Row::new(log));
    let squares = [(); 2].map(|()| square(stage, row));
    stage.frame();
    log.take();
    (row, squares)
}

/// The left edges of the squares that are drawn.
fn lefts(stage: &Stage) -> Vec<f32> {
    let elements = stage.renderer.recording().elements();
    elements.map(|element| element.positions[0][0]).collect()
}

fn state(stage: &Stage, node: NodeId) -> NodeState {
    let mut groups = stage.scene.render_groups().iter();
    let states = groups.find_map(|(_, group)| {
        let mut states = group.instructions.nodes().iter();
        states.find(|state| state.node == node)
    });
    *states.unwrap()
}

#[test]
fn a_view_runs_again_when_it_gets_or_loses_a_child() {
    let mut stage = Stage::new();
    let log = Log::default();
    let (row, [first, second]) = row(&mut stage, &log);
    assert_eq!(lefts(&stage), [0.0, 10.0]);

    let third = square(&mut stage, row);
    stage.frame();
    assert_eq!(lefts(&stage), [0.0, 10.0, 20.0]);
    assert_eq!(log.take(), ["prepare row"]);

    stage.scene.destroy(first).unwrap();
    stage.frame();
    assert_eq!(lefts(&stage), [0.0, 10.0]);
    stage.scene.detach(second).unwrap();
    stage.frame();
    assert_eq!(lefts(&stage), [0.0]);
    let other = stage.container();
    stage.scene.add_child(other, third).unwrap();
    log.take();
    stage.frame();
    assert_eq!(log.take(), ["prepare row"]);
    // It loses the place together with the parent.
    assert_eq!(lefts(&stage), [0.0]);
}

#[test]
fn a_child_is_placed_with_its_own_transform() {
    let mut stage = Stage::new();
    let (_, [_, node]) = row(&mut stage, &Log::default());
    let twice = Matrix::new(2.0, 0.0, 0.0, 2.0, 1.0, 0.0);
    stage.scene.set_transform(node, twice).unwrap();
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [11.0, 0.0]);
    assert_eq!(stage.element(node, 0).positions[2], [31.0, 20.0]);
}

#[test]
fn a_child_that_leaves_forgets_its_place() {
    let mut stage = Stage::new();
    let (row, [_, node]) = row(&mut stage, &Log::default());
    stage.scene.view_mut::<Row>(row).unwrap().alpha = 0.5;
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [10.0, 0.0]);
    assert_eq!(stage.element(node, 0).colors[0][3], 0.5);

    stage.scene.detach(node).unwrap();
    stage.scene.add_child(stage.root, node).unwrap();
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [0.0, 0.0]);
    assert_eq!(stage.element(node, 0).colors[0][3], 1.0);
}

#[test]
fn a_placement_multiplies_tint_until_the_child_leaves() {
    for groups in [false, true] {
        let mut stage = Stage::new();
        let (row, [node, _]) = row(&mut stage, &Log::default());
        let child = square(&mut stage, node);
        for id in [row, node] {
            stage.scene.set_render_group(id, groups).unwrap();
            stage.scene.set_alpha(id, 0.5).unwrap();
        }
        stage.scene.set_tint(row, [128, 255, 255]).unwrap();
        stage.scene.set_tint(node, [255, 128, 255]).unwrap();
        stage.scene.set_tint(child, [255, 255, 128]).unwrap();
        stage.frame();
        assert_eq!(stage.scene.drawn_tint(child), Some([128; 3]));
        for (placed, expected) in [([128, 200, 0], [64, 100, 0]), ([255; 3], [128; 3])] {
            stage.scene.view_mut::<Row>(row).unwrap().tint = placed;
            assert!(!stage.frame());
            assert_eq!(stage.scene.tint(node), [255, 128, 255]);
            assert_eq!(stage.scene.global_tint(child).unwrap(), expected);
            assert_eq!(stage.scene.drawn_tint(child), Some(expected));
            let [r, g, b, a] = stage.element(child, 0).colors[0];
            assert_eq!([r, g, b], expected.map(|c| f32::from(c) / 255.0));
            assert_eq!(a, 0.25);
        }
        stage.scene.view_mut::<Row>(row).unwrap().tint = [0; 3];
        stage.frame();
        assert_eq!(stage.scene.drawn_tint(child), Some([0; 3]));
        stage.scene.add_child(stage.root, node).unwrap();
        stage.frame();
        assert_eq!(stage.scene.drawn_tint(child), Some([255, 128, 128]));
    }
}

#[test]
fn the_view_around_the_root_has_no_say() {
    let mut stage = Stage::new();
    let (row, [_, node]) = row(&mut stage, &Log::default());
    stage.scene.view_mut::<Row>(row).unwrap().alpha = 0.5;
    stage.scene.set_alpha(node, 0.25).unwrap();
    stage.move_to(node, 3.0, 0.0);
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [13.0, 0.0]);
    assert_eq!(stage.element(node, 0).colors[0][3], 0.125);

    // Only what was set for the node itself counts, even if the view hides it.
    stage.scene.view_mut::<Row>(row).unwrap().visible = false;
    stage.frame();
    assert!(lefts(&stage).is_empty());
    let root = std::mem::replace(&mut stage.root, node);
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [3.0, 0.0]);
    assert_eq!(stage.element(node, 0).colors[0][3], 0.25);
    stage.scene.set_visible(node, false).unwrap();
    stage.update();
    assert!(stage.scene.render_frame().is_none());

    stage.root = root;
    stage.scene.set_visible(node, true).unwrap();
    stage.scene.view_mut::<Row>(row).unwrap().visible = true;
    stage.frame();
    assert_eq!(stage.element(node, 0).positions[0], [13.0, 0.0]);
}

#[test]
fn tint_and_alpha_multiply_through_nested_groups() {
    let mut stage = Stage::new();
    let outer = stage.container();
    let inner = stage.container();
    stage.scene.add_child(outer, inner).unwrap();
    let node = square(&mut stage, inner);
    let tints = [
        (outer, [254, 200, 100]),
        (inner, [255, 128, 254]),
        (node, [255, 255, 128]),
    ];
    for (id, tint) in tints {
        stage.scene.set_alpha(id, 0.5).unwrap();
        stage.scene.set_tint(id, tint).unwrap();
    }
    // Fractions are dropped, as in PixiJS.
    stage.frame();
    let drawn = state(&stage, node);
    assert_eq!((drawn.tint, drawn.alpha), ([254, 100, 49], 0.125));

    for group in [outer, inner] {
        stage.scene.set_render_group(group, true).unwrap();
    }
    stage.frame();
    let group = stage.scene.render_group(inner).unwrap();
    let group = stage.scene.render_groups().get(group).unwrap();
    assert_eq!((group.tint, group.alpha), ([254, 100, 99], 0.25));
    let drawn = state(&stage, node);
    assert_eq!((drawn.tint, drawn.alpha), ([255, 255, 128], 0.5));
    assert_eq!(stage.element(node, 0).colors[0][3], 0.125);
}

#[test]
fn rounding_reaches_the_renderer_without_a_rebuild() {
    let mut stage = Stage::new();
    let parent = stage.root;
    let node = square(&mut stage, parent);
    stage.frame();
    for round in [true, false] {
        stage.scene.set_round_pixels(node, round).unwrap();
        assert!(!stage.frame());
        assert_eq!(state(&stage, node).round_pixels, round);
        assert_eq!(stage.renderer.recording().changed_nodes, 1);
    }
    stage.scene.set_round_pixels(node, true).unwrap();
    stage.scene.detach(node).unwrap();
    stage.scene.add_child(stage.root, node).unwrap();
    assert!(stage.frame());
    assert!(state(&stage, node).round_pixels);
}

#[test]
fn the_content_of_render_groups_does_not_inherit_a_blend_mode() {
    let mut stage = Stage::new();
    let glowing = stage.container();
    stage.scene.set_blend(glowing, BlendMode::Add).unwrap();
    let middle = stage.container();
    let group = stage.container();
    stage.scene.add_child(middle, group).unwrap();
    stage.scene.set_render_group(group, true).unwrap();
    let node = square(&mut stage, group);
    let beside = square(&mut stage, middle);
    let blends = |stage: &Stage| {
        let group = stage.scene.render_group(group).unwrap();
        let group = stage.scene.render_groups().get(group).unwrap().blend;
        (
            stage.element(node, 0).blend,
            stage.element(beside, 0).blend,
            group,
        )
    };
    stage.frame();
    let normal = BlendMode::Normal;
    assert_eq!(blends(&stage), (normal, normal, normal));

    stage.scene.add_child(glowing, middle).unwrap();
    for blend in [BlendMode::Add, BlendMode::Screen] {
        stage.scene.set_blend(glowing, blend).unwrap();
        stage.frame();
        assert_eq!(blends(&stage), (normal, blend, blend));
    }
    // Setting the same again is no change.
    stage.scene.set_blend(glowing, BlendMode::Screen).unwrap();
    assert!(!stage.frame());

    // The texture of a cached group is drawn with it, but not what is inside.
    let options = Some(CacheOptions::default());
    stage.scene.set_cache(middle, options).unwrap();
    stage.frame();
    assert_eq!(blends(&stage), (normal, normal, normal));
    let cached = stage.scene.render_group(middle).unwrap();
    let cached = stage.scene.render_groups().get(cached).unwrap();
    assert_eq!(cached.blend, BlendMode::Screen);
}

#[test]
fn hidden_children_do_not_count_for_the_bounds() {
    let mut stage = Stage::new();
    let (row, [_, second]) = row(&mut stage, &Log::default());
    let width = |stage: &mut Stage| stage.scene.local_bounds(row).unwrap().width();
    assert_eq!(width(&mut stage), 20.0);
    stage.scene.set_visible(second, false).unwrap();
    assert_eq!(width(&mut stage), 10.0);
    stage.scene.set_visible(second, true).unwrap();
    assert_eq!(width(&mut stage), 20.0);
}
