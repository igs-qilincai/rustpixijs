//! What only the events of a window have.

use rpixi::app::WindowInput;
use rpixi::events::{EventType, FederatedEvent, PointerKind, SceneEvents, WheelMode};
use rpixi_core::math::Point;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent,
};

use super::desk::Desk;
use crate::support::Log;

fn log_events(kinds: &[EventType]) -> (Desk, Log<FederatedEvent>) {
    let (mut desk, _, square) = Desk::with_square();
    let log = Log::default();
    desk.with(|cx| {
        for kind in kinds {
            let events = log.clone();
            cx.scene
                .on(square, *kind, move |_, event| events.add(event.clone()))
                .unwrap();
        }
    });
    (desk, log)
}

fn moved(x: f64, y: f64) -> WindowEvent {
    WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(x, y),
    }
}

fn wheel(delta: MouseScrollDelta) -> WindowEvent {
    WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta,
        phase: TouchPhase::Moved,
    }
}

fn clicked(state: ElementState) -> WindowEvent {
    WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state,
        button: MouseButton::Left,
    }
}

/// Movements that follow each other become one, which can wait. Nothing changes its place because of that.
#[test]
fn movements_wait_for_each_other() {
    let kinds = [EventType::PointerMove, EventType::PointerDown];
    let (mut desk, log) = log_events(&kinds);
    desk.move_to(1.0, 1.0);
    log.take();
    let input = &mut desk.input;
    for x in [2.0, 3.0, 5.0] {
        input.handle(&moved(x, 2.0));
    }
    assert!(!input.is_urgent() && !input.is_empty());
    input.handle(&clicked(ElementState::Pressed));
    assert!(input.is_urgent());
    input.handle(&moved(6.0, 2.0));
    input.handle(&moved(6.0, 7.0));
    let mut input = std::mem::take(&mut desk.input);
    desk.with(|cx| input.send(cx));
    assert!(input.is_empty());
    let seen: Vec<_> = log
        .take()
        .iter()
        .map(|event| (event.kind, event.global, event.movement))
        .collect();
    let expected = [
        (EventType::PointerMove, [5.0, 2.0], [4.0, 1.0]),
        (EventType::PointerDown, [5.0, 2.0], [0.0, 0.0]),
        (EventType::PointerMove, [6.0, 7.0], [1.0, 5.0]),
    ];
    let point = |[x, y]: [f32; 2]| Point::new(x, y);
    assert_eq!(
        seen,
        expected.map(|(kind, at, by)| (kind, point(at), point(by)))
    );
}

/// Movements of several fingers arrive in turns.
#[test]
fn movements_of_fingers_stay_apart() {
    let (mut desk, log) = log_events(&[EventType::PointerMove]);
    for id in [7, 8] {
        desk.touch(id, TouchPhase::Started, 10.0, 10.0);
    }
    for x in [12.0, 15.0] {
        for (id, y) in [(7, 20.0), (8, 30.0)] {
            desk.input.handle(&WindowEvent::Touch(Touch {
                device_id: DeviceId::dummy(),
                phase: TouchPhase::Moved,
                location: PhysicalPosition::new(x, y),
                force: None,
                id,
            }));
        }
    }
    let mut input = std::mem::take(&mut desk.input);
    desk.with(|cx| input.send(cx));
    let moves = log.take();
    let moves = moves
        .iter()
        .map(|event| (event.pointer.id, event.global, event.movement));
    let expected = [
        (2, Point::new(15.0, 20.0), Point::new(5.0, 10.0)),
        (3, Point::new(15.0, 30.0), Point::new(5.0, 20.0)),
    ];
    assert_eq!(moves.collect::<Vec<_>>(), expected);
}

#[test]
fn places_follow_the_size_of_the_window() {
    let (mut desk, log) = log_events(&[EventType::PointerDown]);
    desk.input = WindowInput::new(PhysicalSize::new(1600, 1200), 2.0);
    desk.press(60.0, 40.0);
    let event = &log.take()[0];
    assert_eq!(
        (event.client, event.global),
        (Point::new(30.0, 20.0), event.client)
    );
    desk.release(60.0, 40.0);
    // The window moves to another display, and the application draws as before.
    desk.input = WindowInput::new(PhysicalSize::new(1600, 1200), 1.0);
    desk.press(60.0, 40.0);
    let event = &log.take()[0];
    assert_eq!(event.client, Point::new(60.0, 40.0));
    assert_eq!(event.global, Point::new(30.0, 20.0));
    desk.release(60.0, 40.0);
    desk.send(&WindowEvent::Resized(PhysicalSize::new(800, 600)));
    desk.press(30.0, 20.0);
    assert_eq!(log.take()[0].global, Point::new(30.0, 20.0));
}

#[test]
fn the_wheel_turns_by_steps_or_pixels() {
    let (mut desk, log) = log_events(&[EventType::Wheel]);
    desk.input = WindowInput::new(PhysicalSize::new(1600, 1200), 2.0);
    // Nobody knows where it is.
    desk.send(&wheel(MouseScrollDelta::LineDelta(0.0, 1.0)));
    assert_eq!(log.take(), []);
    desk.move_to(20.0, 20.0);
    desk.send(&wheel(MouseScrollDelta::LineDelta(0.0, -1.0)));
    desk.send(&wheel(MouseScrollDelta::PixelDelta((6.0, -10.0).into())));
    let wheels: Vec<_> = log
        .take()
        .iter()
        .map(|event| event.wheel.unwrap())
        .collect();
    let line = if cfg!(target_os = "macos") {
        40.0
    } else {
        100.0
    };
    assert_eq!((wheels[0].delta_x, wheels[0].delta_y), (0.0, line));
    assert_eq!((wheels[1].delta_x, wheels[1].delta_y), (-3.0, 5.0));
    assert!(wheels.iter().all(|wheel| wheel.mode == WheelMode::Pixel));
}

#[test]
fn keys_and_pointers_are_described() {
    let (mut desk, log) = log_events(&[EventType::PointerDown]);
    let state = winit::keyboard::ModifiersState::SHIFT | winit::keyboard::ModifiersState::SUPER;
    desk.send(&WindowEvent::ModifiersChanged(state.into()));
    desk.press(20.0, 20.0);
    desk.touch(7, TouchPhase::Started, 20.0, 20.0);
    desk.touch(8, TouchPhase::Started, 21.0, 20.0);
    desk.touch(7, TouchPhase::Ended, 20.0, 20.0);
    desk.touch(7, TouchPhase::Started, 20.0, 20.0);
    let events = log.take();
    for event in &events {
        let modifiers = event.modifiers;
        assert!(modifiers.shift && modifiers.meta && !modifiers.alt && !modifiers.ctrl);
        assert_eq!(event.pointer.pressure, 0.5);
    }
    let pointers = events.iter().map(|event| {
        let pointer = event.pointer;
        (pointer.id, pointer.kind, pointer.is_primary)
    });
    let expected = [
        (1, PointerKind::Mouse, true),
        (2, PointerKind::Touch, true),
        (3, PointerKind::Touch, false),
        // The other one is still there.
        (4, PointerKind::Touch, false),
    ];
    assert_eq!(pointers.collect::<Vec<_>>(), expected);
}

/// Events that make no sense by themselves are left out.
#[test]
fn surprising_events_do_no_harm() {
    let kinds = [
        EventType::PointerDown,
        EventType::PointerUp,
        EventType::PointerMove,
        EventType::PointerOut,
        EventType::PointerUpOutside,
    ];
    let (mut desk, log) = log_events(&kinds);
    desk.button(MouseButton::Left, ElementState::Pressed);
    desk.button(MouseButton::Left, ElementState::Released);
    desk.leave();
    desk.touch(1, TouchPhase::Moved, 20.0, 20.0);
    desk.touch(1, TouchPhase::Ended, 20.0, 20.0);
    desk.button(MouseButton::Other(77), ElementState::Pressed);
    assert_eq!(log.take(), []);
    for size in [PhysicalSize::new(0, 0), PhysicalSize::new(u32::MAX, 1)] {
        for scale in [0.0, f64::NAN, 1e-300, 1e300] {
            desk.input = WindowInput::new(size, scale);
            desk.move_to(f32::NAN, f32::INFINITY);
            desk.click(1.0, 0.0);
            desk.touch(1, TouchPhase::Started, f32::MAX, f32::MIN);
            desk.touch(1, TouchPhase::Cancelled, 0.0, 0.0);
        }
    }
}
