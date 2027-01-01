//! Ported from PixiJS v8.24.0 src/culling/__tests__/Culler.test.ts
//! (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::{App, AppOptions, CullerOptions};
use rpixi_core::interface::{CaptureOptions, NodeKind, RenderError};
use rpixi_core::shapes::Rectangle;
use rpixi_render::wgpu::Backends;

use crate::drawing::{TIMEOUT, on_all_backends, options, rows};
use crate::support::square;

mod logic {
    use std::rc::Rc;

    use rpixi_core::graphics::Graphics;
    use rpixi_core::interface::{Effects, EventMode, FrameInput, Mask, NodeId};
    use rpixi_core::math::Point;
    use rpixi_core::scene::Scene;
    use rpixi_render::filter::AlphaFilter;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::*;
    use crate::support::Stand;

    const SCREEN: Rectangle = Rectangle::new(0.0, 0.0, 100.0, 100.0);
    const AREA: Rectangle = Rectangle::new(0.0, 0.0, 10.0, 10.0);

    fn tree() -> (Scene, NodeId, NodeId, NodeId) {
        let mut scene = Scene::new();
        let root = scene.create(NodeKind::Container);
        let parent = scene.create(NodeKind::Container);
        let graphics = Graphics::new();
        graphics.rect(0.0, 0.0, 10.0, 10.0).fill(0xffffff);
        let child = scene.create(graphics);
        scene.add_child(root, parent).unwrap();
        scene.add_child(parent, child).unwrap();
        (scene, root, parent, child)
    }

    fn update(scene: &mut Scene, root: NodeId) {
        let report = scene.update(&FrameInput {
            root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        assert!(report.errors.is_empty(), "{:?}", report.errors);
    }

    #[test]
    fn mixed_sprites_can_return_and_stop_being_cullable() {
        let mut scene = Scene::new();
        let root = scene.create(NodeKind::Container);
        let [a, b, c] = [(); 3].map(|_| square(&mut scene, root, 10, [255; 4]));
        assert!(!scene.cullable(root));
        assert!(scene.cullable_children(root));
        assert_eq!(scene.cull_area(a), None);
        for (node, offset, enabled) in [(a, 100.0, true), (b, 50.0, true), (c, 200.0, false)] {
            scene.set_position(node, (offset, offset)).unwrap();
            scene.set_cullable(node, enabled).unwrap();
        }
        scene.cull(root, SCREEN, false).unwrap();
        assert!(!scene.culled(root));
        assert!(scene.culled(a));
        assert!(!scene.culled(b) && !scene.culled(c));
        scene.set_position(a, Point::ZERO).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(!scene.culled(a));
        scene.set_position(a, [200.0, 200.0]).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(scene.culled(a));
        scene.set_cullable(a, false).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(!scene.culled(a));
    }

    #[test]
    fn bounds_touching_an_edge_and_padding_do_not_keep_a_node_visible() {
        let (mut scene, root, parent, child) = tree();
        scene.set_position(child, [-1000.0, -1000.0]).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(!scene.culled(parent) && !scene.culled(child));
        scene.set_cullable(parent, true).unwrap();
        for (x, y, outside) in [
            (0.0, -10.0, true),
            (10.0, 10.0, false),
            (0.0, -9.0, false),
            (100.0, 20.0, true),
            (99.0, 20.0, false),
            (20.0, 100.0, true),
            (-10.0, 20.0, true),
            (-30.0, -30.0, true),
        ] {
            scene.set_position(child, (x, y)).unwrap();
            scene.cull(root, SCREEN, false).unwrap();
            assert_eq!(scene.culled(parent), outside);
            assert!(!scene.culled(child));
        }
        scene.set_position(child, [0.0, -15.0]).unwrap();
        for (node, padding) in [(child, 30.0), (parent, 5.0)] {
            let mut filter = AlphaFilter::default().filter();
            filter.padding = padding;
            scene
                .set_effects(
                    node,
                    Effects {
                        filters: Some(Rc::new([filter])),
                        ..Default::default()
                    },
                )
                .unwrap();
            scene.cull(root, SCREEN, false).unwrap();
            assert!(scene.culled(parent) && !scene.culled(child));
            scene.set_effects(node, Effects::default()).unwrap();
        }
    }

    #[test]
    fn rotated_areas_and_translations_use_the_whole_transform() {
        let (mut scene, root, parent, child) = tree();
        scene.set_cullable(parent, true).unwrap();
        scene
            .set_rotation(parent, std::f32::consts::FRAC_PI_4)
            .unwrap();
        for (offset, size, outside) in [(107.07, 11.0, false), (107.08, 10.0, true)] {
            scene
                .set_cull_area(parent, Some(Rectangle::new(-10.0, -10.0, size, size)))
                .unwrap();
            scene.set_position(parent, [offset; 2]).unwrap();
            scene.cull(root, SCREEN, false).unwrap();
            assert_eq!(scene.culled(parent), outside);
            assert!(!scene.culled(child));
        }
        scene.set_rotation(parent, 0.0).unwrap();
        scene.set_cull_area(parent, Some(AREA)).unwrap();
        for moved in [root, parent] {
            scene.set_position(parent, Point::ZERO).unwrap();
            scene.set_position(root, Point::ZERO).unwrap();
            for (x, expected) in [(500.0, true), (50.0, false)] {
                scene.set_position(moved, [x, 0.0]).unwrap();
                scene.cull(root, SCREEN, false).unwrap();
                assert_eq!(scene.culled(parent), expected);
            }
        }
    }

    #[test]
    fn disabled_descent_and_culled_ancestors_leave_flags_below_them_alone() {
        let (mut scene, root, parent, child) = tree();
        scene.set_position(child, [200.0; 2]).unwrap();
        scene.set_cullable(child, true).unwrap();
        scene.set_cullable_children(parent, false).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(!scene.culled(child) && !scene.culled(parent));
        scene.set_cullable_children(parent, true).unwrap();
        scene.set_renderable(parent, false).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(!scene.culled(child) && !scene.culled(parent));
        scene.set_renderable(parent, true).unwrap();
        scene.set_cullable(parent, true).unwrap();
        scene.set_cullable(root, true).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(scene.culled(root));
        assert!(!scene.culled(child) && !scene.culled(parent));
        scene.set_cullable(root, false).unwrap();
        scene.set_culled(child, true).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(scene.culled(parent) && scene.culled(child));
        scene.set_position(child, [50.0; 2]).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        assert!(!scene.culled(parent) && !scene.culled(child));
    }

    #[test]
    fn masks_are_excluded_from_measurement_and_ordinary_building() {
        for sprite in [true, false] {
            let (mut scene, root, parent, child) = tree();
            let mask = if sprite {
                square(&mut scene, root, 10, [255; 4])
            } else {
                child
            };
            let user = scene.create(NodeKind::Container);
            scene.add_child(parent, user).unwrap();
            scene.set_mask(user, Some(Mask::new(mask))).unwrap();
            scene.set_cullable(mask, true).unwrap();
            scene.set_culled(mask, true).unwrap();
            scene.set_position(mask, [200.0; 2]).unwrap();
            scene.cull(root, SCREEN, false).unwrap();
            assert!(!scene.culled(mask));
            scene.set_mask(user, None).unwrap();
            scene.cull(root, SCREEN, false).unwrap();
            assert!(scene.culled(mask));
        }
    }

    #[test]
    fn previous_transforms_stop_at_the_mask() {
        for descendant in [false, true] {
            let (mut scene, root, parent, child) = tree();
            let target = scene.create(NodeKind::Container);
            scene.add_child(root, target).unwrap();
            scene
                .set_bounds_area(target, Some(Rectangle::new(0.0, 0.0, 120.0, 10.0)))
                .unwrap();
            scene.set_cullable(target, true).unwrap();
            scene.set_mask(target, Some(Mask::new(parent))).unwrap();
            update(&mut scene, root);
            let moving = if descendant { child } else { parent };
            for (x, outside) in [(101.0, true), (99.0, false), (100.0, true)] {
                scene.set_position(moving, (x, 0.0)).unwrap();
                scene.cull(root, SCREEN, true).unwrap();
                assert_eq!(scene.culled(target), outside);
            }
        }
    }

    #[test]
    fn culling_keeps_global_bounds_and_hit_testing() {
        let (mut scene, root, parent, child) = tree();
        scene.set_event_mode(child, EventMode::Static).unwrap();
        scene.set_cullable(parent, true).unwrap();
        scene.set_position(parent, [200.0; 2]).unwrap();
        let before = scene.global_bounds(root).unwrap();
        scene.cull(root, SCREEN, false).unwrap();
        update(&mut scene, root);
        assert!(scene.culled(parent));
        assert_eq!(
            scene.global_bounds(root).unwrap().rectangle(),
            before.rectangle()
        );
        assert_eq!(before.rectangle(), Rectangle::new(200.0, 200.0, 10.0, 10.0));
        assert_eq!(
            scene.hit_test(root, Point::splat(201.0)).unwrap().target,
            Some(child)
        );
    }

    #[test]
    fn drawing_another_tree_preserves_the_visible_stages_last_frame() {
        for area in [None, Some(AREA)] {
            let (mut scene, root, parent, child) = tree();
            scene.set_cullable(child, true).unwrap();
            scene.set_cull_area(child, area).unwrap();
            for (x, outside) in [(110.0, false), (110.0, true), (5.0, true), (5.0, false)] {
                scene.set_position(parent, (x, 0.0)).unwrap();
                scene.cull(root, SCREEN, true).unwrap();
                assert_eq!(scene.culled(child), outside);
                update(&mut scene, root);
                let unrelated = scene.create(NodeKind::Container);
                update(&mut scene, unrelated);
                scene.destroy(unrelated).unwrap();
            }
        }
    }

    #[test]
    fn movement_while_hidden_counts_on_the_first_frame_back() {
        for hide in [Scene::set_renderable, Scene::set_visible] {
            let (mut scene, root, parent, child) = tree();
            hide(&mut scene, parent, false).unwrap();
            scene.set_cullable(child, true).unwrap();
            scene.set_position(parent, (105.0, 0.0)).unwrap();
            scene.cull(root, SCREEN, true).unwrap();
            update(&mut scene, root);
            let unrelated = scene.create(NodeKind::Container);
            update(&mut scene, unrelated);
            hide(&mut scene, parent, true).unwrap();
            scene.set_position(parent, (0.0, 0.0)).unwrap();
            scene.cull(root, SCREEN, true).unwrap();
            assert!(scene.culled(child));
            update(&mut scene, root);
            scene.cull(root, SCREEN, true).unwrap();
            assert!(!scene.culled(child));
        }
    }

    #[test]
    fn previous_transforms_follow_descendants_even_when_a_group_was_culled() {
        let (mut scene, root, parent, child) = tree();
        scene.set_render_group(parent, true).unwrap();
        scene.set_cullable(parent, true).unwrap();
        for (x, y, outside) in [
            (110.0, 0.0, false),
            (110.0, 0.0, true),
            (110.0, 15.0, true),
            (0.0, 15.0, true),
            (0.0, 15.0, false),
            (0.0, 100.0, false),
            (0.0, 100.0, true),
            (0.0, 0.0, true),
            (0.0, 0.0, false),
        ] {
            scene.set_position(parent, (x, 0.0)).unwrap();
            scene.set_position(child, (y, 0.0)).unwrap();
            scene.cull(root, SCREEN, true).unwrap();
            assert_eq!(scene.culled(parent), outside, "{x}, {y}");
            update(&mut scene, root);
        }
        scene.destroy(parent).unwrap();
        assert!(scene.cull(parent, SCREEN, true).is_err());
    }

    #[test]
    fn the_application_culls_before_drawing_the_stage() {
        assert_eq!(AppOptions::default().culler, None);
        for culler in [
            None,
            Some(CullerOptions::default()),
            Some(CullerOptions {
                update_transform: false,
            }),
            Some(CullerOptions {
                update_transform: true,
            }),
        ] {
            let mut stand = Stand::new();
            let (parent, child) = stand.app.with(|cx| {
                cx.resize(100.0, 100.0, 2.0);
                cx.app.culler = culler;
                let parent = cx.scene.create(NodeKind::Container);
                cx.scene.add_child(cx.app.stage(), parent).unwrap();
                let child = square(cx.scene, parent, 10, [255; 4]);
                cx.scene.set_cullable(child, true).unwrap();
                cx.scene.set_cull_area(child, Some(AREA)).unwrap();
                (parent, child)
            });
            for (x, previous) in [(110.0, false), (110.0, true), (10.0, true), (10.0, false)] {
                stand
                    .app
                    .context()
                    .scene
                    .set_position(parent, [x, 0.0])
                    .unwrap();
                stand.step(16.0);
                let expected = culler.is_some_and(|c| {
                    if c.update_transform {
                        x >= 100.0
                    } else {
                        previous
                    }
                });
                assert_eq!(stand.app.context().scene.culled(child), expected);
            }
        }
    }
}

async fn culling_changes_element_counts_without_changing_pixels(backends: Backends) {
    let mut config = options(backends);
    config.culler = Some(CullerOptions {
        update_transform: true,
    });
    let mut app = App::open(config).await.unwrap();
    let mut cx = app.context();
    let stage = cx.app.stage();
    let sprite = square(cx.scene, stage, 2, [255, 0, 0, 255]);
    cx.scene.set_position(sprite, (4.0, 0.0)).unwrap();
    let options = CaptureOptions {
        width: 4,
        height: 2,
        clear: [0.0; 4],
        transform: None,
        antialias: false,
        timeout: TIMEOUT,
    };
    let before = cx.capture(stage, 1.0, &options).await.unwrap();
    assert_eq!(cx.app.wgpu().unwrap().stats().elements, 1);
    cx.scene.set_cullable(sprite, true).unwrap();
    assert!(matches!(
        cx.render_stage(),
        Ok(()) | Err(RenderError::NoScreen)
    ));
    assert!(cx.scene.culled(sprite));
    let after = cx.capture(stage, 1.0, &options).await.unwrap();
    assert_eq!(after, before);
    assert_eq!(cx.app.wgpu().unwrap().stats().elements, 0);
    cx.scene.set_position(sprite, (3.0, 0.0)).unwrap();
    assert!(matches!(
        cx.render_stage(),
        Ok(()) | Err(RenderError::NoScreen)
    ));
    assert!(!cx.scene.culled(sprite));
    let edge = cx.capture(stage, 1.0, &options).await.unwrap();
    assert_eq!(rows(&edge), ["...R", "...R"]);
    assert_eq!(cx.app.wgpu().unwrap().stats().elements, 1);
}

on_all_backends!(culling_changes_element_counts_without_changing_pixels);
