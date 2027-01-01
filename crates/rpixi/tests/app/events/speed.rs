//! How long a movement of the pointer takes with 10,000 interactive nodes. `measure-events.mjs` runs this and compares it
//! with PixiJS.

use rpixi::events::EventType;
#[cfg(not(target_arch = "wasm32"))]
use rpixi_core::interface::FrameInput;
use rpixi_core::interface::{EventMode, Texture, TextureDescriptor};
use rpixi_core::scene::Sprite;

use super::desk::Desk;
use super::{Count, container};

const COLUMNS: u32 = 125;
const ROWS: u32 = 80;
/// One round goes over the whole scene, line by line.
const MOVES: u32 = 1000;
const WARMUP: u32 = 2;
const ROUNDS: u32 = 11;

/// The same as in `measure-events.mjs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setup {
    /// Nobody listens but the stage.
    Flat,
    /// The same with a container for each row.
    Grouped,
    /// All nodes listen to `pointerover` and `pointerout`.
    Hover,
    /// All nodes listen to `globalpointermove`.
    Global,
}

fn build(setup: Setup) -> (Desk, Count) {
    let mut desk = Desk::new();
    let count = Count::default();
    desk.with(|cx| {
        let stage = cx.app.stage();
        cx.scene.set_event_mode(stage, EventMode::Static).unwrap();
        count.on(cx, stage, EventType::PointerMove);
        let descriptor = TextureDescriptor::new(1, 1);
        let pixels = vec![255; 4];
        let texture = cx.scene.textures.create(descriptor, pixels).unwrap();
        let texture = Texture::from(texture);
        for row in 0..ROWS {
            let parent = match setup {
                Setup::Flat => stage,
                _ => container(cx, stage),
            };
            for column in 0..COLUMNS {
                let node = cx.scene.create(Sprite::new(texture.clone()));
                let place = [column as f32 * 6.0, row as f32 * 7.0];
                cx.scene.set_position(node, place).unwrap();
                cx.scene.set_scale(node, [5.0, 6.0]).unwrap();
                cx.scene.set_event_mode(node, EventMode::Static).unwrap();
                cx.scene.add_child(parent, node).unwrap();
                let kinds: &[EventType] = match setup {
                    Setup::Flat | Setup::Grouped => &[],
                    Setup::Hover => &[EventType::PointerOver, EventType::PointerOut],
                    Setup::Global => &[EventType::GlobalPointerMove],
                };
                for kind in kinds {
                    count.on(cx, node, *kind);
                }
            }
        }
        cx.render_stage().unwrap();
    });
    (desk, count)
}

fn report(setup: Setup, time: f64, count: &Count) {
    let calls = count.get() / (WARMUP + ROUNDS);
    let line = format!("speed: {setup:?} {time:.2} {calls}");
    #[cfg(not(target_arch = "wasm32"))]
    println!("{line}");
    #[cfg(target_arch = "wasm32")]
    {
        // Where the runner looks for the results of the tests.
        let document = web_sys::window().unwrap().document().unwrap();
        let output = document.get_element_by_id("output").unwrap();
        output.append_with_str_1(&format!("{line}\n")).unwrap();
    }
}

const SETUPS: [Setup; 4] = [Setup::Flat, Setup::Grouped, Setup::Hover, Setup::Global];

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "measures time"]
fn speed_of_movements() {
    use std::time::Instant;

    for setup in SETUPS {
        let (mut desk, count) = build(setup);
        let mut times: Vec<f64> = Vec::new();
        for round in 0..WARMUP + ROUNDS {
            let start = Instant::now();
            for i in 0..MOVES {
                let way = i * 7;
                let place = [way % 800, way / 800 * 67 % 600];
                let [x, y] = place.map(|length| length as f32 + 0.5);
                desk.move_to(x, y);
            }
            if round >= WARMUP {
                times.push(start.elapsed().as_secs_f64() * 1e6 / f64::from(MOVES));
            }
        }
        times.sort_by(f64::total_cmp);
        report(setup, times[times.len() / 2], &count);
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
#[ignore = "measures time"]
async fn speed_of_movements() {
    use wasm_bindgen::{JsCast, JsValue};

    let source = include_str!("../../speed/moves.js");
    let run: js_sys::Function = js_sys::eval(source).unwrap().unchecked_into();
    for setup in SETUPS {
        let (desk, count) = build(setup);
        let [moves, warmup, rounds] = [MOVES, WARMUP, ROUNDS].map(JsValue::from);
        let time = run.call4(&JsValue::NULL, &desk.canvas, &moves, &warmup, &rounds);
        report(setup, time.unwrap().as_f64().unwrap(), &count);
        // Whoever runs this wants to know from time to time that the page is still there.
        crate::canvas::next_frame().await;
    }
}

/// A frame without changes should cost nothing, whether nodes have listeners or not. This prints microseconds:
/// `cargo test --release -p rpixi --test app -- --ignored --nocapture speed_of_frames`.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "measures time"]
fn speed_of_frames() {
    use std::time::Instant;

    for setup in SETUPS {
        let (mut desk, _) = build(setup);
        let start = Instant::now();
        for _ in 0..10_000 {
            desk.with(|cx| {
                cx.scene.update(&FrameInput {
                    root: cx.app.stage(),
                    resolution: 1.0,
                    delta_ms: 0.0,
                });
            });
        }
        let time = start.elapsed().as_secs_f64() * 1e6 / 10_000.0;
        println!("frame: {setup:?} {time:.2}");
    }
}
