//! `tests/scene/hit_test.rs` has the others, among them a comparison with the algorithm of PixiJS. These are for what only
//! [`HitTester`] can do.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use super::*;
use crate::interface::{HitArea, Mask, NodeKind, TextureDescriptor};
use crate::scene::Sprite;
use crate::shapes::Rectangle;

struct Random(u32);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) as usize % end
    }
}

/// Squares on top of each other, some of them in others.
fn random_scene(random: &mut Random) -> (Scene, NodeId) {
    let mut scene = Scene::new();
    let descriptor = TextureDescriptor::new(1, 1);
    let texture = scene.textures.create(descriptor, vec![255; 4]).unwrap();
    let root = scene.create(NodeKind::Container);
    let mut nodes = vec![root];
    for _ in 0..random.below(20) + 1 {
        let node = scene.create(Sprite::new(texture));
        let parent = nodes[random.below(nodes.len())];
        scene.add_child(parent, node).unwrap();
        let place = [random.below(5) as f32, random.below(5) as f32];
        scene.set_position(node, place).unwrap();
        scene
            .set_scale(node, [random.below(4) as f32 + 1.0; 2])
            .unwrap();
        let modes = [
            EventMode::None,
            EventMode::Passive,
            EventMode::Auto,
            EventMode::Static,
            EventMode::Static,
            EventMode::Dynamic,
        ];
        let mode = modes[random.below(modes.len())];
        scene.set_event_mode(node, mode).unwrap();
        match random.below(12) {
            0 => scene.set_visible(node, false).unwrap(),
            1 => scene.set_interactive_children(node, false).unwrap(),
            2 => {
                let area = HitArea::Rectangle(Rectangle::new(0.0, 0.0, 2.0, 1.0));
                scene.set_hit_area(node, Some(area)).unwrap();
            }
            3 => {
                let mask = nodes[random.below(nodes.len())];
                _ = scene.set_mask(node, Some(Mask::new(mask)));
            }
            _ => {}
        }
        nodes.push(node);
    }
    (scene, root)
}

#[test]
fn the_target_is_the_same_without_the_others() {
    let mut random = Random(1);
    let mut tester = HitTester::default();
    let (mut targets, mut ends) = (0, 0);
    for _ in 0..500 {
        let (mut scene, root) = random_scene(&mut random);
        for _ in 0..6 {
            let point = [(); 2].map(|()| random.below(8) as f32 + 0.5);
            let all = scene.hit_test_all(root, point.into()).unwrap();
            let hit = tester.test_target(&mut scene, root, point.into());
            let hit = hit.unwrap().clone();
            assert_eq!(hit.target, all.target);
            assert!(hit.interactive.is_empty());
            if tester.is_complete() {
                assert_eq!(hit.has_dynamic, all.has_dynamic);
            } else {
                assert!(all.has_dynamic || !hit.has_dynamic);
                ends += 1;
            }
            targets += usize::from(all.target.is_some());

            let hit = tester.test_all(&mut scene, root, point.into()).unwrap();
            assert_eq!(*hit, all);
            assert!(tester.is_complete());
        }
    }
    assert!(targets > 500 && ends > 500, "{targets} {ends}");
}
