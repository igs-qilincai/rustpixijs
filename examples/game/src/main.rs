//! Lantern Bay. The window and canvas run the same game and draw the same scene.

mod art;
mod lettering;
mod play;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use rpixi::app::{AppOptions, Context};
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::color::Color;
use rpixi_core::interface::{EventMode, HitArea, NodeId, NodeKind};
use rpixi_core::shapes::Rectangle;
use rpixi_render::RendererOptions;

use play::{Game, HEIGHT, WIDTH};

fn options() -> AppOptions<'static> {
    AppOptions {
        renderer: RendererOptions {
            width: WIDTH,
            height: HEIGHT,
            antialias: true,
            ..RendererOptions::default()
        },
        background: Color::new(0x071333).unwrap(),
        ..AppOptions::default()
    }
}

fn fit(cx: &mut Context<'_>, root: NodeId) {
    let screen = cx.app.screen();
    let scale = (screen.width / WIDTH).min(screen.height / HEIGHT);
    let x = (screen.width - WIDTH * scale) * 0.5;
    let y = (screen.height - HEIGHT * scale) * 0.5;
    cx.scene.set_scale(root, [scale, scale]).unwrap();
    cx.scene.set_position(root, [x, y]).unwrap();
}

fn install(cx: &mut Context<'_>) -> Rc<RefCell<Game>> {
    let root = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(cx.app.stage(), root).unwrap();
    fit(cx, root);
    cx.app.on_resize(move |cx| fit(cx, root));
    let area = HitArea::Rectangle(Rectangle::new(0.0, 0.0, WIDTH, HEIGHT));
    cx.scene.set_event_mode(root, EventMode::Static).unwrap();
    cx.scene.set_interactive_children(root, false).unwrap();
    cx.scene.set_hit_area(root, Some(area)).unwrap();

    let game = Rc::new(RefCell::new(Game::new()));
    for kind in [EventType::PointerMove, EventType::PointerDown] {
        let state = game.clone();
        cx.scene
            .on(root, kind, move |cx, event| {
                if let Ok(p) = cx.scene.to_local(root, event.global, None) {
                    state
                        .borrow_mut()
                        .steer(p.x, kind == EventType::PointerDown);
                }
            })
            .unwrap();
    }
    let mut board = art::Board::new(cx, root);
    board.show(cx.scene, &game.borrow());
    let state = game.clone();
    cx.app.ticker.add(move |cx, tick| {
        let mut game = state.borrow_mut();
        game.advance(tick.delta_ms as f32 / 1000.0);
        board.show(cx.scene, &game);
    });
    game
}

fn start(cx: &mut Context<'_>) {
    install(cx);
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rpixi::app::{WindowOptions, run};

    run(
        WindowOptions {
            title: "Lantern Bay".to_owned(),
            app: options(),
        },
        start,
    )?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;

    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().unwrap().document().unwrap();
        let canvas = document
            .query_selector("canvas")
            .unwrap()
            .unwrap()
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .unwrap();
        let status = document.get_element_by_id("status").unwrap();
        match rpixi::app::WebApp::open(canvas, options(), start).await {
            Ok(_) => status.remove(),
            Err(error) => {
                status.set_text_content(Some(&format!("Could not open Lantern Bay. {error}")))
            }
        }
    });
}
