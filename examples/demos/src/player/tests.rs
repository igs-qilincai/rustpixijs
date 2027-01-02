use rpixi::app::testing::TestRenderer;
use rpixi::events::EventType;
use rpixi_core::interface::{EventMode, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use super::*;
use crate::demo::DemoResult;
use input::InputKind;

#[test]
fn the_canvas_can_fill_the_page_use_a_fixed_size_or_share_it_with_a_preview() {
    let demo = Demo::new("test", |_, _| Ok(()));
    let page = [1280., 720.];
    let larger = [2560., 1440.];
    assert!(!demo.uses_offscreen_canvas());
    assert_eq!(demo.canvas_size(page), page);
    let offscreen = demo.with_offscreen_canvas();
    assert!(offscreen.uses_offscreen_canvas());
    assert_eq!(offscreen.canvas_size(larger), larger);
    let split = demo.with_split_view();
    assert_eq!(split.canvas_size(page), [639., 720.]);
    assert_eq!(split.canvas_size(larger), [1279., 1440.]);
    for size in [[630., 410.], [800., 600.]] {
        let fixed = demo.with_setup(crate::demo::Setup {
            size: Some(size),
            ..crate::demo::Setup::DEFAULT
        });
        assert_eq!(fixed.canvas_size(larger), size);
    }
}

#[test]
fn references_use_the_local_mount() {
    let path = "pixijs/examples/assets/bunny.png";
    assert_eq!(
        DemoApp::reference(path),
        "https://reference.invalid/pixijs/examples/assets/bunny.png"
    );
}

#[test]
fn desktop_overlay_is_only_hidden_for_the_canvas_capture() {
    fn draw(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let texture = cx
            .scene
            .textures
            .create(TextureDescriptor::new(1, 1), vec![255; 4])?;
        let canvas = cx.scene.create(Sprite::new(texture));
        let overlay = cx.scene.create(Sprite::new(texture));
        cx.scene.add_child(demo.stage(), canvas)?;
        cx.scene.add_child(demo.stage(), overlay)?;
        demo.set_page_overlay(overlay);
        demo.on_tick(cx, |_, _| {
            note("tick");
            Ok(())
        });
        Ok(())
    }
    fn drawn(player: &mut Player) -> Vec<NodeId> {
        let renderer: &dyn std::any::Any = player.app.context().app.renderer();
        let recorder = renderer.downcast_ref::<TestRenderer>().unwrap();
        recorder
            .inner
            .recording()
            .order()
            .into_iter()
            .map(|(node, _)| node)
            .collect()
    }
    let demo = Demo::new("test", draw);
    for has_texts in [true, false] {
        let clock = Rc::new(StepClock::default());
        let mut app = App::with_renderer(TestRenderer::new(), Rc::<StepClock>::clone(&clock));
        app.context().app.ticker.start();
        let mut player = Player::new(app, clock, vec![]);
        player.watch_drawing(has_texts, Some(Output::Picture { antialias: false }));
        pollster::block_on(player.start(draw, 1)).unwrap();
        let nodes = player.app.context().scene.children(player.root).to_vec();
        for number in 1..=2 {
            step(&mut player, number);
            assert_eq!(drawn(&mut player), nodes);
            let (_, page) = pollster::block_on(player.desktop_pictures(&demo, has_texts)).unwrap();
            assert!(page.is_some());
            assert_eq!(drawn(&mut player), nodes[..1]);
            assert!(player.app.context().scene.renderable(nodes[1]));
            assert_eq!(take_notes(), ["tick"]);
        }
    }
}

type Log = Rc<RefCell<Vec<String>>>;

thread_local! {
    /// What the demo of a test has done.
    static LOG: Log = Log::default();
}

fn note(what: impl Into<String>) {
    LOG.with(|log| log.borrow_mut().push(what.into()));
}

fn take_notes() -> Vec<String> {
    LOG.with(|log| log.take())
}

pub(crate) fn open(start: Start, copies: u32, input: Vec<InputEvent>) -> Player {
    let clock = Rc::new(StepClock::default());
    let mut app = App::with_renderer(TestRenderer::new(), Rc::<StepClock>::clone(&clock));
    app.context().app.ticker.start();
    let mut player = Player::new(app, clock, input);
    player.watch_drawing(true, None);
    pollster::block_on(player.start(start, copies)).unwrap();
    player
}

pub(crate) fn step(player: &mut Player, number: u32) {
    pollster::block_on(player.prepare(number)).unwrap();
    player.frame().unwrap();
    pollster::block_on(player.settled());
}

pub(crate) fn event(step: u32, kind: InputKind, place: Option<[f64; 2]>) -> InputEvent {
    InputEvent {
        step,
        until: None,
        kind,
        x: place.map(|[x, _]| x),
        y: place.map(|[_, y]| y),
        to: None,
        target: None,
        value: None,
    }
}

fn note_everything(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let name = |what: &str, cx: &Context<'_>| format!("{what} {:.1}", cx.app.now_ms());
    demo.set_timeout(0.0, move |cx| {
        note(name("loaded", cx));
        Ok(())
    });
    demo.set_timeout(20.0, move |cx| {
        note(name("timeout", cx));
        Ok(())
    });
    demo.set_interval(10.0, move |cx| {
        note(name("interval", cx));
        Ok(())
    });
    demo.on_tick(cx, move |cx, tick| {
        note(name(&format!("tick {:.1}", tick.delta_time), cx));
        Ok(())
    });
    let app = demo.clone();
    demo.on_mouse_move(move |cx, place| {
        note(name(&format!("mouse {} {}", place.x, place.y), cx));
        let file = std::future::ready(Ok::<_, std::io::Error>(()));
        app.wait_for(cx, file, move |cx, ()| {
            note(name("file", cx));
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

/// As in `tests/demos/page/takeover.js` and `runner.js`.
#[test]
fn a_step_has_the_order_of_the_original() {
    let input = vec![
        event(2, InputKind::Move, Some([10.0, 20.0])),
        event(2, InputKind::Move, Some([11.6, 20.4])),
    ];
    let mut player = open(note_everything, 1, input);
    assert_eq!(take_notes(), ["loaded 0.0"]);
    step(&mut player, 1);
    assert_eq!(take_notes(), ["interval 10.0", "tick 1.0 16.7"]);
    assert!(player.has_drawn());
    step(&mut player, 2);
    let expected = [
        "mouse 10 20 33.3",
        "file 33.3",
        "mouse 11 20 33.3",
        "file 33.3",
        "timeout 20.0",
        "interval 20.0",
        "interval 30.0",
        "tick 1.0 33.3",
    ];
    assert_eq!(take_notes(), expected);
}

#[test]
fn steps_cannot_be_left_out() {
    let mut player = open(|_, _| Ok(()), 1, Vec::new());
    step(&mut player, 1);
    let result = pollster::block_on(player.prepare(3));
    let expected = PlayerError::Step { step: 3, last: 1 };
    assert_eq!(result.unwrap_err().to_string(), expected.to_string());
}

#[test]
fn a_stopped_ticker_draws_nothing() {
    let mut player = open(|_, _| Ok(()), 1, Vec::new());
    step(&mut player, 1);
    assert!(player.has_drawn());
    player.app().context().app.ticker.stop();
    step(&mut player, 2);
    assert!(!player.has_drawn());
}

#[test]
fn timers_can_remove_each_other() {
    fn start(_: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let app = demo.clone();
        let own = Rc::new(Cell::new(None));
        let id = Rc::clone(&own);
        let other = demo.set_timeout(30.0, |_| {
            note("other");
            Ok(())
        });
        own.set(Some(demo.set_interval(5.0, move |_| {
            note("interval");
            app.clear_timer(other);
            if let Some(id) = id.get() {
                app.clear_timer(id);
            }
            Ok(())
        })));
        Ok(())
    }
    let mut player = open(start, 1, Vec::new());
    for number in 1..4 {
        step(&mut player, number);
    }
    assert_eq!(take_notes(), ["interval"]);
}

#[test]
fn copies_fill_a_grid_and_have_the_same_numbers() {
    fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let place = cx.scene.to_global(demo.stage(), Point::new(80.0, 60.0))?;
        note(format!("{} {} {:.3}", place.x, place.y, demo.random()));
        assert_eq!(demo.screen().width, 800.0);
        demo.on_mouse_move(|_, place| {
            note(format!("{} {}", place.x, place.y));
            Ok(())
        });
        Ok(())
    }
    let input = vec![event(1, InputKind::Move, Some([500.0, 301.0]))];
    let mut player = open(start, 4, input);
    let expected = [
        "40 30 0.710",
        "440 30 0.710",
        "40 330 0.710",
        "440 330 0.710",
    ];
    assert_eq!(take_notes(), expected);
    // The canvas belongs to all of them.
    step(&mut player, 1);
    assert_eq!(take_notes(), ["250 150"; 4]);
}

/// A demo cannot tell that there are others, as long as it adds its callbacks to its `DemoApp`.
#[test]
fn every_callback_has_the_stage_of_its_copy() {
    fn check(cx: &Context<'_>, demo: &DemoApp, name: &str) -> DemoResult {
        assert_eq!(cx.app.stage(), demo.stage(), "{name}");
        note(name);
        Ok(())
    }
    fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let app = demo.clone();
        demo.on_tick(cx, move |cx, _| check(cx, &app, "tick"));
        let app = demo.clone();
        demo.set_timeout(1.0, move |cx| check(cx, &app, "timer"));
        let app = demo.clone();
        demo.on_mouse_move(move |cx, _| check(cx, &app, "mouse"));
        let app = demo.clone();
        demo.on_control("a", move |cx, _| check(cx, &app, "control"));
        let app = demo.clone();
        let file = std::future::ready(Ok::<_, std::io::Error>(()));
        demo.wait_for(cx, file, move |cx, ()| check(cx, &app, "file"));
        check(cx, demo, "start")
    }
    for copies in [1, 4] {
        let click = InputEvent {
            target: Some("a".to_owned()),
            ..event(1, InputKind::Click, None)
        };
        let input = vec![event(1, InputKind::Move, Some([1.0, 1.0])), click];
        let mut player = open(start, copies, input);
        step(&mut player, 1);
        assert!(!player.has_strays());
        let notes = take_notes();
        for (name, count) in [
            ("start", copies),
            ("file", copies),
            ("mouse", copies),
            ("control", 1),
            ("timer", copies),
            ("tick", copies),
        ] {
            let found = notes.iter().filter(|note| *note == name).count();
            assert_eq!(found, count as usize, "{name}");
        }
    }
}

/// The application draws all copies, whatever stage their callbacks have seen.
#[test]
fn every_copy_is_drawn() {
    fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let node = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(demo.stage(), node)?;
        let callback = Box::new(|_: &mut _, _: &_| note("drawn"));
        cx.scene.set_on_render(node, Some(callback))?;
        demo.on_tick(cx, |_, _| Ok(()));
        Ok(())
    }
    for copies in [1, 4] {
        let mut player = open(start, copies, Vec::new());
        for number in 1..3 {
            step(&mut player, number);
            assert_eq!(take_notes(), vec!["drawn"; copies as usize]);
        }
    }
}

/// Listeners of a `DemoApp` have their own stage anyway, but those of nodes will rely on this one.
#[test]
fn input_comes_with_the_stage_of_the_first_copy() {
    let start = |_: &mut Context<'_>, demo: &DemoApp| {
        note(format!("{:?}", demo.stage()));
        Ok(())
    };
    for copies in [1, 4] {
        let input = vec![event(1, InputKind::Move, Some([1.0, 1.0]))];
        let mut player = open(start, copies, input);
        let stages = take_notes();
        assert_eq!(stages.len(), copies as usize);
        let listener = |cx: &mut Context<'_>, _| {
            note(format!("{:?}", cx.app.stage()));
            Ok(())
        };
        player.shared.mouse.borrow_mut().push(Box::new(listener));
        step(&mut player, 1);
        assert_eq!(take_notes(), stages[..1]);
    }
}

/// The mouse enters the canvas with its first movement, and events keep the fractions of their places.
#[test]
fn nodes_get_the_input() {
    let start = |cx: &mut Context<'_>, demo: &DemoApp| {
        let descriptor = TextureDescriptor::new(1, 1);
        let texture = cx.scene.textures.create(descriptor, vec![255; 4])?;
        let node = cx.scene.create(Sprite::new(texture));
        cx.scene.set_scale(node, [100.0; 2])?;
        cx.scene.set_event_mode(node, EventMode::Static)?;
        cx.scene.add_child(demo.stage(), node)?;
        for kind in [
            EventType::PointerOver,
            EventType::PointerMove,
            EventType::PointerDown,
            EventType::PointerUp,
            EventType::Click,
            EventType::PointerOut,
        ] {
            let stage = demo.stage();
            demo.on_event(cx, node, kind, move |cx, event| {
                assert_eq!(cx.app.stage(), stage);
                let (place, buttons) = (event.global, event.buttons);
                note(format!("{} {} {buttons}", kind.name(), place.x));
                Ok(())
            })?;
        }
        Ok(())
    };
    let input = vec![
        event(2, InputKind::Tap, Some([20.5, 20.0])),
        event(3, InputKind::Down, None),
        event(4, InputKind::Move, Some([30.0, 20.0])),
        event(5, InputKind::Up, None),
        event(6, InputKind::Move, Some([600.0, 20.0])),
    ];
    for (copies, scale) in [(1, 1.0), (4, 0.5)] {
        let mut player = open(start, copies, input.clone());
        let notes = [1, 2, 3, 4, 5, 6].map(|number| {
            step(&mut player, number);
            take_notes()
        });
        let [first, second, last] = [20.5, 30.0, 600.0].map(|x| x * scale);
        assert_eq!(notes[0], [""; 0]);
        let tap = ["pointerover", "pointermove", "pointerdown", "pointerup"];
        let mut tap: Vec<_> = tap.iter().map(|name| format!("{name} {first} 0")).collect();
        tap[2] = format!("pointerdown {first} 1");
        tap.push(format!("click {first} 0"));
        assert_eq!(notes[1], tap);
        assert_eq!(notes[2], [format!("pointerdown {first} 1")]);
        assert_eq!(notes[3], [format!("pointermove {second} 1")]);
        let released = ["pointerup", "click"].map(|name| format!("{name} {second} 0"));
        assert_eq!(notes[4], released);
        assert_eq!(notes[5], [format!("pointerout {last} 0")]);
    }
}

/// Even with a single copy, so that nobody has to try several to notice.
#[test]
fn the_wrong_stage_is_noticed() {
    let start = |cx: &mut Context<'_>, _: &DemoApp| {
        cx.app.ticker.add(|cx, _| {
            let node = cx.scene.create(NodeKind::Container);
            cx.scene.add_child(cx.app.stage(), node).unwrap();
        });
        Ok(())
    };
    let mut player = open(start, 1, Vec::new());
    assert!(!player.has_strays());
    step(&mut player, 1);
    assert!(player.has_strays());
}

#[test]
fn a_movement_goes_along_a_line() {
    let movement = InputEvent {
        until: Some(4),
        to: Some([40.0, 0.0]),
        ..event(2, InputKind::Move, Some([0.0, 20.0]))
    };
    let start = |_: &mut Context<'_>, demo: &DemoApp| {
        demo.on_mouse_move(|_, place| {
            note(format!("{} {}", place.x, place.y));
            Ok(())
        });
        Ok(())
    };
    let mut player = open(start, 1, vec![movement]);
    for number in 1..6 {
        step(&mut player, number);
    }
    assert_eq!(take_notes(), ["0 20", "20 10", "40 0"]);
}

#[test]
fn controls_get_the_values_of_the_script() {
    let mut player = open(
        |_, demo| {
            demo.on_control("#size", |_, value| {
                note(value);
                Ok(())
            });
            Ok(())
        },
        1,
        Vec::new(),
    );
    let set = |target: &str| InputEvent {
        target: Some(target.to_owned()),
        value: Some("12".to_owned()),
        ..event(1, InputKind::Set, None)
    };
    let shared = Rc::clone(&player.shared);
    let mut cx = player.app.context();
    assert!(input::apply(&set("#size"), 1, 1.0, &mut cx, &shared).is_ok());
    assert_eq!(take_notes(), ["12"]);
    let result = input::apply(&set("#other"), 1, 1.0, &mut cx, &shared);
    assert_eq!(
        result.unwrap_err().to_string(),
        "the demo has no control #other"
    );
}

#[test]
fn manual_and_scripted_controls_each_run_once_and_settle_before_the_next() {
    fn start(_: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let copy = demo.clone();
        demo.on_control("#size", move |cx, value| {
            assert_eq!(cx.app.stage(), copy.stage());
            note(value);
            let ready = std::future::ready(Ok::<_, std::io::Error>(()));
            copy.wait_for(cx, ready, |_, ()| {
                note("settled");
                Ok(())
            });
            Ok(())
        });
        demo.on_control("#reset", |_, value| {
            assert!(value.is_empty());
            note("reset");
            Ok(())
        });
        Ok(())
    }
    let set = InputEvent {
        target: Some("#size".into()),
        value: Some("30".into()),
        ..event(1, InputKind::Set, None)
    };
    let reset = InputEvent {
        target: Some("#reset".into()),
        ..event(1, InputKind::Click, None)
    };
    let mut player = open(start, 1, vec![set, reset]);
    let manual = [("#size".into(), "10".into()), ("#size".into(), "20".into())];
    pollster::block_on(player.prepare_with_controls(1, &manual)).unwrap();
    assert_eq!(
        take_notes(),
        ["10", "settled", "20", "settled", "30", "settled", "reset"]
    );
    player.frame().unwrap();
    step(&mut player, 2);
    assert!(take_notes().is_empty());
}

#[test]
fn videos_seek_after_the_input_and_update_textures_in_the_frame() {
    fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        demo.on_control("#play", |cx, _| {
            note("input");
            cx.spawn(std::future::ready(()), |_, ()| note("settled"));
            Ok(())
        });
        for name in ["first", "second"] {
            demo.on_video_seek(move |time| async move {
                note(format!("{name} {time:.6}"));
                Ok(())
            });
        }
        demo.on_tick(cx, |_, _| {
            note("upload");
            Ok(())
        });
        Ok(())
    }
    let play = InputEvent {
        target: Some("#play".into()),
        ..event(1, InputKind::Click, None)
    };
    let mut player = open(start, 1, vec![play]);
    pollster::block_on(player.prepare(1)).unwrap();
    assert_eq!(
        take_notes(),
        ["input", "settled", "first 0.016667", "second 0.016667"]
    );
    player.frame().unwrap();
    assert_eq!(take_notes(), ["upload"]);
    step(&mut player, 2);
    assert_eq!(
        take_notes(),
        ["first 0.033333", "second 0.033333", "upload"]
    );
}

#[test]
fn a_missing_video_frame_fails_preparation() {
    let mut player = open(
        |_, demo| {
            demo.on_video_seek(|_| async { Err(AssetError::Missing("frame".into())) });
            Ok(())
        },
        1,
        Vec::new(),
    );
    let result = pollster::block_on(player.prepare(1));
    assert!(matches!(
        result,
        Err(PlayerError::Video(AssetError::Missing(_)))
    ));
    assert!(!player.has_drawn());
}
