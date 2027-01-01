// Ported from PixiJS v8.24.0 src/events/__tests__/EventSystem.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::{
    Cursor, CursorStyle, EventFeatures, EventType, FederatedEvent, PointerKind, SceneEvents,
};
use rpixi_core::graphics::GraphicsContext;
use rpixi_core::interface::{EventMode, HitArea, Mask, NodeId, NodeKind};
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use super::desk::Desk;
use super::{CAPTURE, Count, ONCE, container, input, rect, set_modes};
use crate::support::{Log, Stand};

/// Logs the name of the listener with what the event says.
fn listen<T: Clone + 'static>(
    cx: &mut Context<'_>,
    node: NodeId,
    kind: EventType,
    log: &Log<T>,
    entry: impl Fn(&FederatedEvent) -> T + 'static,
) {
    let log = log.clone();
    let listener = move |_: &mut Context<'_>, event: &mut FederatedEvent| log.add(entry(event));
    cx.scene.on(node, kind, listener).unwrap();
}

/// Every listener gets its event, whatever it is called.
fn every_kind_arrives(new: fn() -> Desk) {
    use EventType::*;

    type Action = fn(&mut Desk);
    let cases: &[(&[EventType], Action)] = &[
        (&[PointerDown, MouseDown], |desk| desk.press(25.0, 25.0)),
        (&[PointerMove, MouseMove, PointerOver, MouseOver], |desk| {
            desk.move_to(25.0, 25.0);
        }),
        (&[PointerUpOutside, MouseUpOutside], |desk| {
            desk.press(25.0, 25.0);
            desk.release_outside();
        }),
        (&[PointerOut, MouseOut], |desk| {
            desk.move_to(25.0, 25.0);
            desk.leave();
        }),
        (&[ContextMenu], |desk| _ = desk.open_menu(25.0, 25.0)),
        (&[PointerDown, TouchStart], |desk| {
            desk.press_with(PointerKind::Touch, 25.0, 25.0);
        }),
    ];
    for (kinds, action) in cases {
        let mut desk = new();
        let (_, square) = desk.add_square();
        let log = Log::default();
        desk.with(|cx| {
            for kind in *kinds {
                listen(cx, square, *kind, &log, |event| event.current_target);
            }
        });
        action(&mut desk);
        assert_eq!(log.take(), vec![Some(square); kinds.len()], "{kinds:?}");
    }
}

#[test]
fn every_kind_of_event_arrives() {
    every_kind_arrives(Desk::new);
}

#[cfg(target_arch = "wasm32")]
#[test]
fn every_kind_of_event_arrives_in_a_shadow_tree() {
    every_kind_arrives(|| Desk::in_shadow(web_sys::ShadowRootMode::Closed));
}

#[test]
fn nodes_have_their_own_cursor() {
    let (mut desk, _, square) = Desk::with_square();
    desk.with(|cx| cx.scene.set_cursor(square, "copy").unwrap());
    desk.move_to(40.0, 40.0);
    assert_eq!(desk.cursor(), "copy");
    let count = Count::default();
    desk.with(|cx| count.on(cx, square, EventType::MouseMove));
    desk.move_to(600.0, 500.0);
    assert_eq!(count.get(), 0);
    assert_eq!(desk.cursor(), "inherit");
}

#[test]
fn cursors_can_have_another_style() {
    let (mut desk, _, square) = Desk::with_square();
    let log = Log::default();
    desk.with(|cx| {
        let styles = &mut cx.app.events.cursor_styles;
        styles.insert(Cursor::Default, "crosshair".into());
        styles.insert("hover".into(), "zoom-in".into());
        let calls = log.clone();
        let style = CursorStyle::call(move |_, cursor| calls.add(cursor.clone()));
        styles.insert("drawn".into(), style);
        cx.scene.set_cursor(square, "hover").unwrap();
    });
    desk.move_to(40.0, 40.0);
    assert_eq!(desk.cursor(), "zoom-in");
    desk.with(|cx| cx.scene.set_cursor(square, "drawn").unwrap());
    desk.move_to(41.0, 40.0);
    desk.move_to(42.0, 40.0);
    assert_eq!(log.take(), [Cursor::from("drawn")]);
    assert_eq!(desk.cursor(), "zoom-in");
    // A finger has none.
    desk.with(|cx| cx.scene.set_cursor(square, "help").unwrap());
    desk.press_with(PointerKind::Touch, 25.0, 25.0);
    assert_eq!(desk.cursor(), "zoom-in");
    desk.move_to(100.0, 100.0);
    assert_eq!(desk.cursor(), "crosshair");
}

#[test]
fn positions_are_those_of_the_scene() {
    let (mut desk, _, square) = Desk::with_square();
    let log = Log::default();
    desk.with(|cx| {
        cx.scene.set_position(square, (35.0, 35.0)).unwrap();
        let places = log.clone();
        cx.scene
            .on(square, EventType::PointerMove, move |cx, event| {
                let local = cx.scene.to_local(square, event.global, None);
                places.add((event.global, local.unwrap()));
            })
            .unwrap();
    });
    desk.move_to(40.0, 40.0);
    let expected = (Point::new(40.0, 40.0), Point::new(5.0, 5.0));
    assert_eq!(log.take(), [expected]);
    // The application knows it as well.
    desk.with(|cx| {
        let global = cx.app.events.pointer().global;
        let local = cx.scene.to_local(square, global, None).unwrap();
        assert_eq!((global, local), expected);
    });
}

/// One square after the other, with and without a hit area of the same size.
#[test]
fn movements_also_tell_of_entering_and_leaving() {
    for has_area in [false, true] {
        let (mut desk, stage, first) = Desk::with_square();
        let log = Log::default();
        desk.with(|cx| {
            let second = rect(cx, stage, [100.0, 0.0, 50.0, 50.0]);
            set_modes(cx, EventMode::Static, [second]);
            for (node, name, x) in [(first, 1, 0.0), (second, 2, 100.0)] {
                if has_area {
                    let area = HitArea::Rectangle(Rectangle::new(x, 0.0, 50.0, 50.0));
                    cx.scene.set_hit_area(node, Some(area)).unwrap();
                }
                for kind in [
                    EventType::PointerOver,
                    EventType::PointerMove,
                    EventType::GlobalPointerMove,
                    EventType::PointerOut,
                ] {
                    listen(cx, node, kind, &log, move |_| (name, kind));
                }
            }
        });
        desk.move_to(25.0, 25.0);
        let expected = [
            (1, EventType::PointerOver),
            (1, EventType::PointerMove),
            (1, EventType::GlobalPointerMove),
            (2, EventType::GlobalPointerMove),
        ];
        assert_eq!(log.take(), expected);
        desk.move_to(125.0, 25.0);
        let expected = [
            (1, EventType::PointerOut),
            (2, EventType::PointerOver),
            (2, EventType::PointerMove),
            (1, EventType::GlobalPointerMove),
            (2, EventType::GlobalPointerMove),
        ];
        assert_eq!(log.take(), expected);
    }
}

#[test]
fn only_interactive_nodes_get_events() {
    let (mut desk, _, square) = Desk::with_square();
    let (moved, global) = (Count::default(), Count::default());
    desk.with(|cx| {
        moved.on(cx, square, EventType::PointerMove);
        global.on(cx, square, EventType::GlobalPointerMove);
    });
    let mut x = 20.0;
    let mut expected = 0;
    for (mode, counts) in [
        (EventMode::Passive, false),
        (EventMode::Static, true),
        (EventMode::None, false),
        (EventMode::Auto, false),
        (EventMode::Passive, false),
        (EventMode::Dynamic, true),
        (EventMode::Static, true),
    ] {
        desk.with(|cx| set_modes(cx, mode, [square]));
        x += 1.0;
        desk.move_to(x, 25.0);
        expected += u32::from(counts);
        assert_eq!(
            (moved.get(), global.get()),
            (expected, expected),
            "{mode:?}"
        );
    }

    let (child_moved, child_global) = (Count::default(), Count::default());
    desk.with(|cx| {
        let child = rect(cx, square, [0.0, 0.0, 50.0, 50.0]);
        set_modes(cx, EventMode::Static, [child]);
        set_modes(cx, EventMode::Passive, [square]);
        child_moved.on(cx, child, EventType::PointerMove);
        child_global.on(cx, child, EventType::GlobalPointerMove);
    });
    desk.move_to(30.0, 25.0);
    assert_eq!((child_moved.get(), child_global.get()), (1, 1));
    desk.with(|cx| cx.scene.set_interactive_children(square, false).unwrap());
    desk.move_to(31.0, 25.0);
    assert_eq!((child_moved.get(), child_global.get()), (1, 1));
    assert_eq!((moved.get(), global.get()), (expected, expected));
}

#[test]
fn clicks_are_counted() {
    let (mut desk, _, square) = Desk::with_square();
    let log = Log::default();
    desk.with(|cx| {
        listen(cx, square, EventType::PointerTap, &log, |event| {
            (event.kind, event.detail)
        });
    });
    for _ in 0..3 {
        desk.press(25.0, 25.0);
        desk.release(30.0, 20.0);
    }
    assert_eq!(log.take(), [1, 2, 3].map(|count| (EventType::Click, count)));
    for (pause, count) in [(800.0, 1), (199.0, 2), (200.0, 1)] {
        desk.clock.advance(pause);
        desk.click(25.0, 25.0);
        assert_eq!(log.take(), [(EventType::Click, count)]);
    }
}

/// Positions stay right when the screen gets another size or resolution.
#[test]
fn the_resolution_does_not_move_the_pointer() {
    let (mut desk, _, square) = Desk::with_square();
    let log = Log::default();
    desk.with(|cx| {
        listen(cx, square, EventType::PointerDown, &log, |event| {
            event.global
        });
    });
    for resolution in [0.5, 1.0, 2.0] {
        desk.with(|cx| cx.resize(800.0, 600.0, resolution));
        desk.press(40.0, 20.0);
        desk.release(40.0, 20.0);
        assert_eq!(log.take(), [Point::new(40.0, 20.0)]);
    }
    // The same area shows half as much, twice as large.
    desk.with(|cx| cx.resize(400.0, 300.0, 2.0));
    desk.press(40.0, 20.0);
    assert_eq!(log.take(), [Point::new(20.0, 10.0)]);
}

#[test]
fn nodes_are_passive_by_default() {
    let (mut desk, stage, _) = Desk::with_square();
    desk.with(|cx| {
        let node = rect(cx, stage, [0.0; 4]);
        assert_eq!(cx.scene.event_mode(node), EventMode::Passive);
        assert!(!cx.scene.is_interactive(node));
    });
}

#[test]
fn nodes_can_have_another_mode_by_default() {
    let (mut desk, stage, square) = Desk::with_square();
    let count = Count::default();
    desk.with(|cx| {
        cx.scene.set_default_event_mode(EventMode::Dynamic);
        let node = rect(cx, stage, [0.0, 0.0, 50.0, 50.0]);
        assert_eq!(cx.scene.event_mode(node), EventMode::Dynamic);
        assert!(cx.scene.is_interactive(node));
        // It was given another one.
        assert_eq!(cx.scene.event_mode(square), EventMode::Static);
        count.on(cx, node, EventType::PointerTap);
    });
    desk.click(25.0, 25.0);
    assert_eq!(count.get(), 1);
}

#[test]
fn features_can_be_turned_off() {
    let (mut desk, _, square) = Desk::with_square();
    let count = Count::default();
    desk.with(|cx| {
        cx.app.events.features = EventFeatures {
            moves: false,
            global_moves: false,
            clicks: false,
            wheel: false,
        };
        for kind in [
            EventType::PointerTap,
            EventType::PointerUp,
            EventType::PointerUpOutside,
            EventType::PointerDown,
            EventType::PointerMove,
            EventType::GlobalPointerMove,
            EventType::ContextMenu,
        ] {
            count.on(cx, square, kind);
        }
    });
    desk.click(25.0, 25.0);
    desk.open_menu(25.0, 25.0);
    assert_eq!(count.get(), 0);
    desk.with(|cx| cx.app.events.features.moves = true);
    desk.move_to(26.0, 25.0);
    assert_eq!(count.get(), 1);
    desk.with(|cx| cx.app.events.features.global_moves = true);
    desk.move_to(27.0, 25.0);
    assert_eq!(count.get(), 3);
}

/// Limits the square to a hit area, and to a mask of another size.
fn limit(
    desk: &mut Desk,
    square: NodeId,
    stage: NodeId,
    area: Option<Rectangle>,
    mask: Option<f32>,
) {
    desk.with(|cx| {
        cx.scene
            .set_hit_area(square, area.map(HitArea::Rectangle))
            .unwrap();
        if let Some(size) = mask {
            let shape = GraphicsContext::new();
            shape.rect(0.0, 0.0, size, size).fill(0xffffff);
            let mask = cx.scene.create(NodeKind::Graphics(shape.into()));
            cx.scene.add_child(stage, mask).unwrap();
            cx.scene.set_mask(square, Some(Mask::new(mask))).unwrap();
        }
    });
}

#[test]
fn hit_areas_and_masks_do_not_limit_global_movements() {
    let area = Rectangle::new(0.0, 0.0, 100.0, 100.0);
    for (area, mask) in [(Some(area), None), (None, Some(10.0))] {
        let (mut desk, stage, square) = Desk::with_square();
        limit(&mut desk, square, stage, area, mask);
        let count = Count::default();
        desk.with(|cx| count.on(cx, square, EventType::GlobalPointerMove));
        desk.move_to(250.0, 250.0);
        assert_eq!(count.get(), 1);
    }
}

#[test]
fn hit_areas_and_masks_decide_what_is_entered() {
    let small = Rectangle::new(0.0, 0.0, 50.0, 50.0);
    let moved = Rectangle::new(10.0, 0.0, 50.0, 50.0);
    // Places of the pointer, and how often it has entered or left the square.
    type Case = (Option<Rectangle>, Option<f32>, &'static [(f32, u32)]);
    let cases: [Case; 3] = [
        (Some(small), None, &[(25.0, 1), (75.0, 2), (25.0, 3)]),
        (
            None,
            Some(10.0),
            &[(25.0, 0), (5.0, 1), (75.0, 2), (5.0, 3)],
        ),
        (
            Some(moved),
            Some(25.0),
            &[(26.0, 0), (5.0, 0), (15.0, 1), (75.0, 2), (15.0, 3)],
        ),
    ];
    for (area, mask, places) in cases {
        let (mut desk, stage, square) = Desk::with_square();
        limit(&mut desk, square, stage, area, mask);
        let count = Count::default();
        desk.with(|cx| {
            // Below the square, but outside of its hit area and mask.
            let child = rect(cx, square, [200.0, 0.0, 50.0, 50.0]);
            set_modes(cx, EventMode::Static, [child]);
            count.on(cx, square, EventType::PointerOver);
            count.on(cx, square, EventType::PointerOut);
        });
        desk.move_to(225.0, 5.0);
        assert_eq!(count.get(), 0, "{area:?} {mask:?}");
        for (x, expected) in places {
            desk.move_to(*x, 5.0);
            assert_eq!(count.get(), *expected, "{area:?} {mask:?} {x}");
        }
    }
}

#[test]
fn listeners_can_run_once() {
    let (mut desk, _, square) = Desk::with_square();
    let count = Count::default();
    desk.with(|cx| count.on_with(cx, square, EventType::PointerTap, ONCE));
    desk.click(25.0, 25.0);
    desk.click(25.0, 25.0);
    assert_eq!(count.get(), 1);
}

/// Instead of the signal of an `AbortController`.
#[test]
fn listeners_can_be_removed_from_outside_and_by_themselves() {
    let (mut desk, _, square) = Desk::with_square();
    let count = Count::default();
    let id = desk.with(|cx| count.on(cx, square, EventType::PointerTap));
    desk.click(25.0, 25.0);
    desk.with(|cx| assert!(cx.scene.off(square, id)));
    desk.click(25.0, 25.0);
    assert_eq!(count.get(), 1);

    let count = Count::default();
    let id = Rc::new(Cell::new(None));
    let (this, calls) = (id.clone(), count.clone());
    desk.with(|cx| {
        let listener = cx.scene.on(square, EventType::PointerTap, move |cx, _| {
            calls.add();
            if calls.get() == 2 {
                assert!(cx.scene.off(square, this.get().unwrap()));
            }
        });
        id.set(Some(listener.unwrap()));
    });
    for _ in 0..3 {
        desk.click(25.0, 25.0);
    }
    assert_eq!(count.get(), 2);
}

#[test]
fn a_menu_is_opened_at_the_node_under_the_pointer() {
    let (mut desk, stage, square) = Desk::with_square();
    let log = Log::default();
    desk.with(|cx| {
        set_modes(cx, EventMode::Static, [stage]);
        for name in ["first", "second"] {
            listen(cx, square, EventType::ContextMenu, &log, move |event| {
                (name, event.kind, event.target, event.global)
            });
        }
    });
    // It is up to the listeners what the browser does.
    assert!(!desk.open_menu(20.0, 30.0));
    let expected = ["first", "second"].map(|name| {
        let place = Point::new(20.0, 30.0);
        (name, EventType::ContextMenu, Some(square), place)
    });
    assert_eq!(log.take(), expected);
    // Nothing is there.
    assert!(!desk.open_menu(75.0, 75.0));
    assert_eq!(log.take(), []);
}

#[test]
fn a_menu_is_captured_and_bubbles() {
    let (mut desk, stage, square) = Desk::with_square();
    let log = Log::default();
    desk.with(|cx| {
        set_modes(cx, EventMode::Static, [stage]);
        let order = log.clone();
        cx.scene
            .on_with(stage, EventType::ContextMenu, CAPTURE, move |_, _| {
                order.add("stage capture");
            })
            .unwrap();
        listen(cx, square, EventType::ContextMenu, &log, |_| "square");
        let order = log.clone();
        cx.scene
            .on(stage, EventType::ContextMenu, move |_, event| {
                order.add("stage");
                event.prevent_default();
            })
            .unwrap();
    });
    let is_prevented = desk.open_menu(25.0, 25.0);
    assert_eq!(log.take(), ["stage capture", "square", "stage"]);
    assert_eq!(is_prevented, cfg!(target_arch = "wasm32"));
}

#[test]
fn a_menu_is_no_movement_of_the_pointer() {
    let (mut desk, _, square) = Desk::with_square();
    let count = Count::default();
    desk.with(|cx| count.on(cx, square, EventType::ContextMenu));
    desk.press_with(PointerKind::Touch, 10.0, 10.0);
    let before = desk.with(|cx| cx.app.events.pointer().clone());
    assert_eq!(before.kind, EventType::PointerDown);
    assert_eq!(before.pointer.kind, PointerKind::Touch);
    assert_eq!(before.global, Point::new(10.0, 10.0));
    desk.with(|cx| {
        let mut menu = FederatedEvent::new(EventType::ContextMenu);
        menu.global = Point::new(30.0, 40.0);
        cx.send_event(&menu);
        assert_eq!(*cx.app.events.pointer(), before);
        menu.kind = EventType::Wheel;
        cx.send_event(&menu);
        assert_eq!(*cx.app.events.pointer(), before);
    });
    assert_eq!(count.get(), 1);
}

/// Moves a node below a pointer that rests, and returns how often the node hears of it within `frames`.
fn slide_below(mode: EventMode, kind: PointerKind, frames: u32, is_running: bool) -> u32 {
    let mut stand = Stand::new();
    let over = Count::default();
    let node = stand.app.with(|cx| {
        let stage = cx.app.stage();
        let node = rect(cx, stage, [100.0, 0.0, 50.0, 50.0]);
        set_modes(cx, mode, [node]);
        over.on(cx, node, EventType::PointerOver);
        cx.render_stage().unwrap();
        let mut event = input(EventType::PointerMove, 25.0, 25.0);
        event.pointer.kind = kind;
        cx.send_event(&event);
        node
    });
    // The movement itself is fresh enough for the first time.
    for _ in 0..11 {
        stand.step(1000.0 / 60.0);
    }
    stand.app.with(|cx| {
        cx.scene
            .set_position(node, Point::new(-100.0, 0.0))
            .unwrap();
        if !is_running {
            cx.app.ticker.stop();
        }
    });
    assert_eq!(over.get(), 0);
    for _ in 0..frames {
        stand.step(1000.0 / 60.0);
    }
    over.get()
}

#[test]
fn a_dynamic_node_can_move_below_the_pointer() {
    let slide = |frames| slide_below(EventMode::Dynamic, PointerKind::Mouse, frames, true);
    assert_eq!(slide(1), 0);
    assert_eq!(slide(11), 1);
    // It is entered only once.
    assert_eq!(slide(40), 1);
    assert_eq!(
        slide_below(EventMode::Static, PointerKind::Mouse, 40, true),
        0
    );
    // A finger that does not touch anything is nowhere.
    assert_eq!(
        slide_below(EventMode::Dynamic, PointerKind::Touch, 40, true),
        0
    );
    // Nothing is repeated without the ticker of the application.
    assert_eq!(
        slide_below(EventMode::Dynamic, PointerKind::Mouse, 40, false),
        0
    );
}

/// As in PixiJS, this also holds for repeated ones, so that only every second chance is taken.
#[test]
fn a_fresh_movement_is_not_repeated() {
    let mut stand = Stand::new();
    let moves = Count::default();
    stand.app.with(|cx| {
        let stage = cx.app.stage();
        let node = rect(cx, stage, [0.0, 0.0, 50.0, 50.0]);
        set_modes(cx, EventMode::Dynamic, [node]);
        moves.on(cx, node, EventType::PointerMove);
        cx.render_stage().unwrap();
        cx.send_event(&input(EventType::PointerMove, 25.0, 25.0));
    });
    for expected in [1, 2, 2, 3] {
        for _ in 0..11 {
            stand.step(1000.0 / 60.0);
        }
        assert_eq!(moves.get(), expected);
    }
}

/// A dynamic node does not count where its hit area or its mask leaves it out, unless the last input was a movement.
#[test]
fn only_dynamic_nodes_at_the_pointer_repeat_movements() {
    let (down, movement) = (EventType::PointerDown, EventType::PointerMove);
    for (kind, x, has_child, expected) in [
        (down, 0.0, false, 1),
        (down, 0.0, true, 1),
        (down, 100.0, false, 0),
        (down, 100.0, true, 0),
        (movement, 100.0, false, 2),
        (movement, 100.0, true, 2),
    ] {
        let mut stand = Stand::new();
        let moves = Count::default();
        stand.app.with(|cx| {
            let stage = cx.app.stage();
            let [below, node] = [(); 2].map(|()| rect(cx, stage, [0.0, 0.0, 50.0, 50.0]));
            set_modes(cx, EventMode::Static, [below]);
            set_modes(cx, EventMode::Dynamic, [node]);
            let area = HitArea::Rectangle(Rectangle::new(x, 0.0, 50.0, 50.0));
            cx.scene.set_hit_area(node, Some(area)).unwrap();
            if has_child {
                container(cx, node);
            }
            for node in [below, node] {
                moves.on(cx, node, EventType::PointerMove);
            }
            cx.render_stage().unwrap();
            cx.send_event(&input(kind, 25.0, 25.0));
        });
        for _ in 0..22 {
            stand.step(1000.0 / 60.0);
        }
        assert_eq!(moves.get(), expected, "{kind:?} {x} {has_child}");
    }
}

/// The search for the target of a movement ends before it gets to the node behind it.
#[test]
fn a_dynamic_node_can_be_uncovered() {
    let mut stand = Stand::new();
    let over = Count::default();
    let cover = stand.app.with(|cx| {
        let stage = cx.app.stage();
        let [behind, cover] = [(); 2].map(|()| rect(cx, stage, [0.0, 0.0, 50.0, 50.0]));
        set_modes(cx, EventMode::Dynamic, [behind]);
        set_modes(cx, EventMode::Static, [cover]);
        over.on(cx, behind, EventType::PointerOver);
        cx.render_stage().unwrap();
        cx.send_event(&input(EventType::PointerMove, 25.0, 25.0));
        cover
    });
    stand
        .app
        .with(|cx| cx.scene.set_visible(cover, false).unwrap());
    for _ in 0..22 {
        stand.step(1000.0 / 60.0);
    }
    assert_eq!(over.get(), 1);
}
