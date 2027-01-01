//! Play through the real scene, event listeners and ticker with a controlled clock.

use std::rc::Rc;

use rpixi::app::App;
use rpixi::app::testing::TestRenderer;
use rpixi::events::{EventType, FederatedEvent};
use rpixi_core::math::Point;
use rpixi_render::registry::ManualClock;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::install;
use crate::play::{GOAL, Game, LIVES, Phase, WIDTH};

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

fn step(app: &mut App, clock: &ManualClock) {
    clock.advance(50.0);
    let frame = app.frame().unwrap();
    assert!(frame.report.errors.is_empty(), "{:?}", frame.report.errors);
    assert!(frame.is_presented);
}

fn send(app: &mut App, kind: EventType, x: f32) {
    let mut event = FederatedEvent::new(kind);
    event.global = Point::new(x, 220.0);
    event.pointer.id = 1;
    event.pointer.is_primary = true;
    app.with(|cx| cx.send_event(&event));
}

fn tap(app: &mut App, x: f32) {
    send(app, EventType::PointerDown, x);
    send(app, EventType::PointerUp, x);
}

#[test]
fn steer_to_win_miss_three_and_replay() {
    let clock = ManualClock::default();
    let mut app = App::with_renderer(TestRenderer::new(), Rc::new(clock.clone()));
    let game = app.with(|cx| {
        let game = install(cx);
        cx.resize(1000., 500., 1.);
        cx.app.ticker.start();
        game
    });
    step(&mut app, &clock);
    tap(&mut app, 80.0); // Outside the playfield after centering.
    send(&mut app, EventType::PointerMove, 500.);
    assert_eq!(game.borrow().phase, Phase::Title);
    let (root, children, textures) = app.with(|cx| {
        let root = cx.scene.children(cx.app.stage())[0];
        (
            root,
            cx.scene.children(root).to_vec(),
            cx.scene.textures.len(),
        )
    });
    let flame = app.with(|cx| {
        children
            .iter()
            .flat_map(|&node| cx.scene.children(node))
            .find(|&&node| cx.app.animations.get(node).is_some())
            .copied()
            .unwrap()
    });
    step(&mut app, &clock);
    step(&mut app, &clock);
    assert_eq!(
        app.with(|cx| cx.app.animations.get(flame).unwrap().current_frame()),
        1
    );

    for win in [true, false, true] {
        tap(&mut app, 500.);
        assert_eq!(game.borrow().phase, Phase::Sailing);
        assert_eq!(game.borrow().caught, 0);
        assert_eq!(game.borrow().lives, LIVES);
        for _ in 0..500 {
            let x = game.borrow().lantern[0];
            let goal = if win { x } else { WIDTH - x };
            send(&mut app, EventType::PointerMove, 100.0 + goal);
            step(&mut app, &clock);
            if game.borrow().phase != Phase::Sailing {
                break;
            }
        }
        let game = game.borrow();
        if win {
            assert_eq!(game.phase, Phase::Won);
            assert_eq!((game.caught, game.lives), (GOAL, LIVES));
        } else {
            assert_eq!(game.phase, Phase::Lost);
            assert_eq!((game.caught, game.lives), (0, 0));
        }
        app.with(|cx| {
            assert_eq!(cx.scene.children(root), children);
            assert_eq!(cx.scene.textures.len(), textures);
        });
    }
}

#[test]
fn letterbox_and_double_resolution_preserve_the_controls() {
    let clock = ManualClock::default();
    let mut app = App::with_renderer(TestRenderer::new(), Rc::new(clock.clone()));
    let game = app.with(|cx| {
        let game = install(cx);
        cx.resize(400., 600., 2.);
        cx.app.ticker.start();
        game
    });
    step(&mut app, &clock);
    tap(&mut app, 150.);
    for _ in 0..4 {
        step(&mut app, &clock);
    }
    assert_eq!(game.borrow().boat, 300.);
}

#[test]
fn a_tick_crossing_the_deck_preserves_the_rest_of_the_flight() {
    let mut once = Game::new();
    let mut split = Game::new();
    for game in [&mut once, &mut split] {
        game.steer(400., true);
        game.steer(game.lantern[0], false);
    }
    once.advance(1.7);
    for _ in 0..34 {
        split.advance(0.05);
    }
    assert_eq!(once.caught, 1);
    assert_eq!(split.caught, 1);
    assert!((once.flash.unwrap().2 - split.flash.unwrap().2).abs() < 0.0001);
    assert!((once.lantern[0] - split.lantern[0]).abs() < 0.001);
    assert!((once.lantern[1] - split.lantern[1]).abs() < 0.001);
}
