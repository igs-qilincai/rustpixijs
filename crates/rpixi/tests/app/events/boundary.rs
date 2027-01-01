// Ported from PixiJS v8.24.0 src/events/__tests__/EventBoundary.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::events::{
    EventBoundary, EventPhase, EventType, FederatedEvent, PointerData, PointerKind, SceneEvents,
};
use rpixi_core::interface::{EventMode, HitArea, Mask, NodeId, NodeKind};
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use super::{CAPTURE, Count, ONCE, container, input, rect, set_modes};
use crate::support::{Log, Stand};

const SQUARE: [f32; 4] = [0.0, 0.0, 100.0, 100.0];

/// Runs a test with a stage of its own and its boundary.
fn with_stage(test: impl FnOnce(&mut Context<'_>, &EventBoundary, NodeId)) {
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        let stage = cx.scene.create(NodeKind::Container);
        test(cx, &EventBoundary::new(Some(stage)), stage);
    });
}

fn hit(cx: &mut Context<'_>, boundary: &EventBoundary, x: f32) -> Option<NodeId> {
    boundary.hit_test(cx.scene, Point::new(x, 50.0))
}

/// Sends an event to a node wherever it is.
fn dispatch(cx: &mut Context<'_>, boundary: &EventBoundary, kind: EventType, target: NodeId) {
    let mut event = input(kind, 50.0, 50.0);
    event.target = Some(target);
    boundary.dispatch_event(cx, &mut event);
}

#[test]
fn the_device_of_a_pointer_is_0_by_default() {
    assert_eq!(PointerData::default().persistent_device_id, 0);
}

#[test]
fn events_are_captured_and_bubble() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        rect(cx, group, SQUARE);
        rect(cx, group, [80.0, 0.0, 100.0, 100.0]);
        let target = rect(cx, group, [150.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [target, group]);
        let log = Log::default();
        for (node, name, options) in [
            (target, "target capture", CAPTURE),
            (target, "target", Default::default()),
            (group, "group capture", CAPTURE),
            (stage, "stage", Default::default()),
        ] {
            let log = log.clone();
            let listener = move |_: &mut Context<'_>, event: &mut FederatedEvent| {
                log.add((name, event.phase));
            };
            cx.scene
                .on_with(node, EventType::Click, options, listener)
                .unwrap();
        }
        dispatch(cx, boundary, EventType::Click, target);
        let expected = [
            ("group capture", EventPhase::Capturing),
            ("target capture", EventPhase::AtTarget),
            ("target", EventPhase::AtTarget),
        ];
        assert_eq!(log.take(), expected);
    });
}

#[test]
fn the_closest_interactive_node_is_the_target() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        rect(cx, group, SQUARE);
        set_modes(cx, EventMode::Static, [group]);
        assert_eq!(hit(cx, boundary, 50.0), Some(group));
    });
}

#[test]
fn nothing_below_a_node_without_events_is_hit() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let target = rect(cx, group, SQUARE);
        set_modes(cx, EventMode::None, [group]);
        set_modes(cx, EventMode::Static, [target]);
        assert_eq!(hit(cx, boundary, 50.0), None);
    });
}

#[test]
fn a_passive_node_can_leave_out_its_children() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let target = rect(cx, group, SQUARE);
        set_modes(cx, EventMode::Passive, [group]);
        cx.scene.set_interactive_children(group, false).unwrap();
        set_modes(cx, EventMode::Static, [target]);
        assert_eq!(hit(cx, boundary, 50.0), None);
    });
}

#[test]
fn a_mask_is_not_in_the_way() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let target = rect(cx, group, SQUARE);
        let mask = rect(cx, group, SQUARE);
        let child = rect(cx, mask, SQUARE);
        set_modes(cx, EventMode::Static, [group, child, target]);
        cx.scene.set_mask(group, Some(Mask::new(mask))).unwrap();
        set_modes(cx, EventMode::Passive, [mask]);
        cx.scene.set_interactive_children(mask, false).unwrap();
        assert_eq!(hit(cx, boundary, 50.0), Some(target));
        set_modes(cx, EventMode::Passive, [group]);
        assert_eq!(hit(cx, boundary, 50.0), Some(target));
    });
}

#[test]
fn static_and_dynamic_nodes_are_hit() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let modes = [EventMode::Auto, EventMode::Static, EventMode::Dynamic];
        let nodes = modes.map(|mode| {
            let x = 100.0 * mode as u8 as f32;
            let node = rect(cx, group, [x, 0.0, 100.0, 100.0]);
            set_modes(cx, mode, [node]);
            (node, x + 50.0)
        });
        let [(_, auto), (fixed, x), (moving, moving_x)] = nodes;
        assert_eq!(hit(cx, boundary, auto), None);
        assert_eq!(hit(cx, boundary, x), Some(fixed));
        assert_eq!(hit(cx, boundary, moving_x), Some(moving));
        set_modes(cx, EventMode::Static, [group]);
        assert_eq!(hit(cx, boundary, auto), Some(group));
        assert_eq!(hit(cx, boundary, x), Some(fixed));
        assert_eq!(hit(cx, boundary, moving_x), Some(moving));
    });
}

#[test]
fn a_node_without_events_is_not_in_the_way() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let target = rect(cx, group, SQUARE);
        let blocker = rect(cx, group, [50.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [group, target]);
        set_modes(cx, EventMode::None, [blocker]);
        for x in [25.0, 75.0] {
            assert_eq!(hit(cx, boundary, x), Some(target));
        }
        // The same, but around interactive nodes.
        set_modes(cx, EventMode::None, [group]);
        set_modes(cx, EventMode::Static, [blocker]);
        for x in [25.0, 75.0] {
            assert_eq!(hit(cx, boundary, x), None);
        }
    });
}

#[test]
fn all_modes_work_together() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let target = rect(cx, group, SQUARE);
        let auto = rect(cx, group, [0.0, 0.0, 25.0, 100.0]);
        let active = rect(cx, group, [75.0, 0.0, 25.0, 100.0]);
        let none = rect(cx, group, [25.0, 0.0, 50.0, 100.0]);
        set_modes(cx, EventMode::Passive, [group]);
        set_modes(cx, EventMode::Static, [target, active]);
        set_modes(cx, EventMode::Auto, [auto]);
        set_modes(cx, EventMode::None, [none]);
        assert_eq!(hit(cx, boundary, 12.0), Some(target));
        assert_eq!(hit(cx, boundary, 50.0), Some(target));
        assert_eq!(hit(cx, boundary, 87.0), Some(active));
    });
}

/// With another button and no kind of pointer given, which PixiJS does not take for a mouse.
fn press_and_release(cx: &mut Context<'_>, boundary: &EventBoundary, gone: Option<NodeId>) {
    for (kind, x) in [
        (EventType::PointerDown, 50.0),
        (EventType::PointerUp, 150.0),
    ] {
        let mut event = input(kind, x, 50.0);
        event.button = 1;
        boundary.map_event(cx, &event);
        if let Some(gone) = gone.filter(|node| cx.scene.contains(*node)) {
            cx.scene.destroy(gone).unwrap();
        }
    }
}

#[test]
fn a_release_outside_ends_the_press() {
    with_stage(|cx, boundary, stage| {
        let pressed = rect(cx, stage, SQUARE);
        let beside = rect(cx, stage, [100.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [pressed, beside]);
        let outside = Count::default();
        outside.on(cx, pressed, EventType::PointerUpOutside);
        for _ in 0..2 {
            press_and_release(cx, boundary, None);
        }
        assert_eq!(outside.get(), 2);
        boundary.map_event(cx, &input(EventType::PointerUp, 150.0, 50.0));
        let mut event = input(EventType::PointerUp, 150.0, 50.0);
        event.button = 1;
        boundary.map_event(cx, &event);
        assert_eq!(outside.get(), 2);
    });
}

#[test]
fn a_pen_only_taps() {
    with_stage(|cx, boundary, stage| {
        let node = rect(cx, stage, SQUARE);
        set_modes(cx, EventMode::Static, [node]);
        for (pointer, expected) in [
            (
                PointerKind::Mouse,
                vec![EventType::Click, EventType::PointerTap],
            ),
            (
                PointerKind::Touch,
                vec![EventType::Tap, EventType::PointerTap],
            ),
            (PointerKind::Pen, vec![EventType::PointerTap]),
        ] {
            let log = Log::default();
            let kinds = [EventType::Click, EventType::Tap, EventType::PointerTap];
            let listeners = kinds.map(|kind| {
                let log = log.clone();
                let listener = move |_: &mut Context<'_>, _: &mut FederatedEvent| log.add(kind);
                cx.scene.on(node, kind, listener).unwrap()
            });
            for kind in [EventType::PointerDown, EventType::PointerUp] {
                let mut event = input(kind, 50.0, 50.0);
                event.pointer.kind = pointer;
                boundary.map_event(cx, &event);
            }
            assert_eq!(log.take(), expected, "{pointer:?}");
            for id in listeners {
                cx.scene.off(node, id);
            }
        }
    });
}

/// It is strange, but PixiJS does so.
#[test]
fn leaving_is_told_to_what_is_there_if_the_pointer_was_over_nothing() {
    with_stage(|cx, boundary, stage| {
        let node = rect(cx, stage, SQUARE);
        set_modes(cx, EventMode::Static, [node]);
        let out = Count::default();
        out.on(cx, node, EventType::PointerOut);
        boundary.map_event(cx, &input(EventType::PointerOver, 250.0, 50.0));
        boundary.map_event(cx, &input(EventType::PointerOut, 50.0, 50.0));
        assert_eq!(out.get(), 1);
    });
}

/// Old pointers are forgotten, but not those that are still there.
#[test]
fn many_pointers_can_be_there() {
    with_stage(|cx, boundary, stage| {
        let node = rect(cx, stage, SQUARE);
        set_modes(cx, EventMode::Static, [node]);
        let out = Count::default();
        out.on(cx, node, EventType::PointerOut);
        for kind in [EventType::PointerOver, EventType::PointerOut] {
            for id in 1..=40 {
                let mut event = input(kind, 50.0, 50.0);
                event.pointer.id = id;
                boundary.map_event(cx, &event);
            }
        }
        assert_eq!(out.get(), 40);
    });
}

/// A handler moves the node away that the pointer leaves. It is entered anew at its other place, and left there.
#[test]
fn nodes_that_move_while_they_are_left_are_left_again() {
    with_stage(|cx, boundary, stage| {
        let [first, second] = [(); 2].map(|()| container(cx, stage));
        let node = rect(cx, first, SQUARE);
        let to = rect(cx, first, [100.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [first, second, node, to]);
        let log = Log::default();
        for (place, name) in [(first, "first"), (second, "second")] {
            for kind in [EventType::PointerOver, EventType::PointerOut] {
                let log = log.clone();
                let listener =
                    move |_: &mut Context<'_>, _: &mut FederatedEvent| log.add((name, kind));
                cx.scene.on(place, kind, listener).unwrap();
            }
        }
        boundary.map_event(cx, &input(EventType::PointerOver, 50.0, 50.0));
        assert_eq!(log.take(), [("first", EventType::PointerOver)]);
        let listener = move |cx: &mut Context<'_>, _: &mut FederatedEvent| {
            cx.scene.add_child(second, to).unwrap();
        };
        cx.scene.on(node, EventType::PointerOut, listener).unwrap();
        boundary.map_event(cx, &input(EventType::PointerMove, 150.0, 50.0));
        let expected = [
            ("first", EventType::PointerOut),
            ("second", EventType::PointerOver),
        ];
        assert_eq!(log.take(), expected);
        boundary.map_event(cx, &input(EventType::PointerMove, 450.0, 50.0));
        assert_eq!(log.take(), [("second", EventType::PointerOut)]);
    });
}

#[test]
fn releasing_outside_is_told_to_what_is_still_there() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let pressed = rect(cx, group, SQUARE);
        rect(cx, stage, [100.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [stage, group, pressed]);
        let counts: [Count; 4] = Default::default();
        let [on_pressed, on_group, up, outside] = &counts;
        on_pressed.on(cx, pressed, EventType::PointerUpOutside);
        on_group.on(cx, group, EventType::PointerUpOutside);
        up.on(cx, stage, EventType::PointerUp);
        outside.on(cx, stage, EventType::PointerUpOutside);
        press_and_release(cx, boundary, Some(pressed));
        assert_eq!(counts.map(|count| count.get()), [0, 1, 1, 0]);
    });
}

#[test]
fn leaving_is_told_to_what_is_still_there() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let over = rect(cx, group, SQUARE);
        let to = rect(cx, stage, [100.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [group, over, to]);
        let log = Log::default();
        for (node, name, kind) in [
            (over, "over", EventType::PointerOver),
            (group, "group over", EventType::PointerOver),
            (over, "out", EventType::PointerOut),
            (group, "group out", EventType::PointerOut),
            (to, "to over", EventType::PointerOver),
        ] {
            let log = log.clone();
            let listener = move |_: &mut Context<'_>, event: &mut FederatedEvent| {
                log.add((name, event.target.unwrap()));
            };
            cx.scene.on(node, kind, listener).unwrap();
        }
        boundary.map_event(cx, &input(EventType::PointerOver, 50.0, 50.0));
        assert_eq!(log.take(), [("over", over), ("group over", over)]);
        cx.scene.destroy(over).unwrap();
        boundary.map_event(cx, &input(EventType::PointerMove, 150.0, 50.0));
        assert_eq!(log.take(), [("group out", group), ("to over", to)]);
    });
}

#[test]
fn every_interactive_node_hears_once_of_a_movement() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let target = rect(cx, group, SQUARE);
        let other = rect(cx, stage, [200.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [stage, group, target, other]);
        let log = Log::default();
        for (node, name) in [
            (stage, "stage"),
            (group, "group"),
            (target, "target"),
            (other, "other"),
        ] {
            for kind in [EventType::GlobalPointerMove, EventType::GlobalMouseMove] {
                let log = log.clone();
                let listener = move |_: &mut Context<'_>, _: &mut FederatedEvent| {
                    log.add((name, kind.name()));
                };
                cx.scene.on(node, kind, listener).unwrap();
            }
        }
        let mut event = input(EventType::PointerMove, 50.0, 50.0);
        event.pointer.kind = PointerKind::Mouse;
        boundary.map_event(cx, &event);
        let names = ["stage", "group", "target", "other"];
        let expected = names.map(|name| [(name, "globalpointermove"), (name, "globalmousemove")]);
        assert_eq!(log.take(), expected.concat());
    });
}

/// The point is over every child but outside of the hit area around them.
#[test]
fn nodes_that_cannot_be_hit_still_hear_of_movements() {
    with_stage(|cx, boundary, stage| {
        let nodes = [(); 3].map(|()| rect(cx, stage, SQUARE));
        let area = HitArea::Rectangle(Rectangle::new(0.0, 0.0, 10.0, 10.0));
        cx.scene.set_hit_area(stage, Some(area)).unwrap();
        set_modes(cx, EventMode::Static, nodes);
        set_modes(cx, EventMode::Static, [stage]);
        let [a, b, c] = nodes;
        let log = Log::default();
        for node in [c, b, a, stage] {
            for kind in [EventType::GlobalPointerMove, EventType::PointerMove] {
                let log = log.clone();
                let listener = move |_: &mut Context<'_>, event: &mut FederatedEvent| {
                    log.add((node, kind, event.target));
                };
                cx.scene.on(node, kind, listener).unwrap();
            }
        }
        boundary.map_event(cx, &input(EventType::PointerMove, 50.0, 50.0));
        // The nodes are collected from c to the stage, and told in the opposite order.
        let expected = [stage, a, b, c].map(|node| (node, EventType::GlobalPointerMove, None));
        assert_eq!(log.take(), expected);
    });
}

#[test]
fn listeners_can_wait_for_one_event_only() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let alone = rect(cx, group, SQUARE);
        let several = rect(cx, group, [100.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [alone, several]);
        let counts: [Count; 3] = Default::default();
        let [first, once, always] = &counts;
        first.on_with(cx, alone, EventType::Click, ONCE);
        once.on_with(cx, several, EventType::Click, ONCE);
        always.on(cx, several, EventType::Click);
        for target in [alone, alone, several, several] {
            dispatch(cx, boundary, EventType::Click, target);
        }
        assert_eq!(counts.map(|count| count.get()), [1, 1, 2]);
    });
}

#[test]
fn the_root_only_gets_events_if_it_is_interactive() {
    for (mode, expected) in [(EventMode::Static, 1), (EventMode::Passive, 0)] {
        with_stage(|cx, boundary, stage| {
            let group = container(cx, stage);
            let child = rect(cx, group, SQUARE);
            set_modes(cx, mode, [stage]);
            set_modes(cx, EventMode::Static, [child]);
            let counts: [Count; 2] = Default::default();
            counts[0].on_with(cx, stage, EventType::Click, ONCE);
            counts[1].on(cx, stage, EventType::Click);
            dispatch(cx, boundary, EventType::Click, stage);
            assert_eq!(counts.map(|count| count.get()), [expected; 2]);
        });
    }
}

#[test]
fn events_bubble_from_the_child_to_the_parent() {
    with_stage(|cx, boundary, stage| {
        let parent = container(cx, stage);
        let child = rect(cx, parent, SQUARE);
        set_modes(cx, EventMode::Static, [parent, child]);
        let log = Log::default();
        for (node, name) in [(parent, "parent"), (child, "child")] {
            let log = log.clone();
            let listener = move |_: &mut Context<'_>, _: &mut FederatedEvent| log.add(name);
            cx.scene.on(node, EventType::PointerDown, listener).unwrap();
        }
        dispatch(cx, boundary, EventType::PointerDown, child);
        assert_eq!(log.take(), ["child", "parent"]);
    });
}

#[test]
fn a_child_can_stop_an_event() {
    with_stage(|cx, boundary, stage| {
        let child = rect(cx, stage, SQUARE);
        set_modes(cx, EventMode::Static, [stage, child]);
        let count = Count::default();
        count.on(cx, stage, EventType::PointerDown);
        cx.scene
            .on(child, EventType::PointerDown, |_, event| {
                event.stop_propagation();
            })
            .unwrap();
        dispatch(cx, boundary, EventType::PointerDown, child);
        assert_eq!(count.get(), 0);
    });
}

#[test]
fn every_phase_is_reached() {
    with_stage(|cx, boundary, stage| {
        let child = rect(cx, stage, SQUARE);
        set_modes(cx, EventMode::Static, [stage, child]);
        let log = Log::default();
        for (node, options) in [
            (stage, CAPTURE),
            (stage, Default::default()),
            (child, Default::default()),
        ] {
            let log = log.clone();
            let listener =
                move |_: &mut Context<'_>, event: &mut FederatedEvent| log.add(event.phase);
            cx.scene
                .on_with(node, EventType::PointerDown, options, listener)
                .unwrap();
        }
        dispatch(cx, boundary, EventType::PointerDown, child);
        let expected = [
            EventPhase::Capturing,
            EventPhase::AtTarget,
            EventPhase::Bubbling,
        ];
        assert_eq!(log.take(), expected);
    });
}

#[test]
fn stopping_the_release_does_not_hide_it_from_where_it_was_pressed() {
    with_stage(|cx, boundary, stage| {
        let group = container(cx, stage);
        let pressed = rect(cx, group, SQUARE);
        let released = rect(cx, stage, [100.0, 0.0, 100.0, 100.0]);
        set_modes(cx, EventMode::Static, [stage, group, pressed, released]);
        cx.scene
            .on_with(stage, EventType::PointerUp, CAPTURE, |_, event| {
                event.stop_propagation();
            })
            .unwrap();
        let count = Count::default();
        count.on(cx, group, EventType::PointerUpOutside);
        press_and_release(cx, boundary, None);
        assert_eq!(count.get(), 1);
    });
}

#[test]
fn what_the_platform_says_arrives() {
    with_stage(|cx, boundary, stage| {
        let target = rect(cx, stage, SQUARE);
        set_modes(cx, EventMode::Static, [target]);
        let log = Log::default();
        let seen = log.clone();
        cx.scene
            .on(target, EventType::PointerDown, move |_, event| {
                seen.add((event.modifiers, event.button, event.buttons));
            })
            .unwrap();
        let mut event = input(EventType::PointerDown, 50.0, 50.0);
        event.target = Some(target);
        event.modifiers.ctrl = true;
        event.modifiers.shift = true;
        event.modifiers.meta = true;
        event.buttons = 1;
        boundary.dispatch_event(cx, &mut event);
        // Also if the node has to be found first.
        boundary.map_event(cx, &event);
        assert_eq!(log.take(), [(event.modifiers, 0, 1); 2]);
        assert!(!event.modifiers.alt);
    });
}
