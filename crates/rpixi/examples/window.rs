//! An application with a turning square, in a window or on the first canvas of a page.
//!
//! `cargo run -p rpixi --example window [frames]` ends after so many frames.

use rpixi::app::{AppOptions, Context};
use rpixi_core::color::Color;
use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::RendererOptions;

const SQUARE: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='100' \
    height='100'%3E%3Crect width='100' height='100' fill='orange'/%3E%3C/svg%3E";

fn options() -> AppOptions<'static> {
    AppOptions {
        renderer: RendererOptions {
            width: 400.0,
            height: 300.0,
            antialias: true,
            ..RendererOptions::default()
        },
        background: Color::new("steelblue").unwrap_or_default(),
        ..AppOptions::default()
    }
}

fn start(cx: &mut Context<'_>) {
    let texture = cx.app.assets.load::<Texture>(SQUARE);
    cx.spawn(texture, |cx, texture| {
        let mut sprite = match texture {
            Ok(texture) => Sprite::new(texture),
            Err(error) => {
                log::error!("{error}");
                return cx.app.exit();
            }
        };
        sprite.set_anchor(Point::new(0.5, 0.5));
        let sprite = cx.scene.create(sprite);
        _ = cx.scene.add_child(cx.app.stage(), sprite);
        cx.app.ticker.add(move |cx, tick| {
            let screen = cx.app.screen();
            let center = (screen.width / 2.0, screen.height / 2.0);
            _ = cx.scene.set_position(sprite, center);
            let rotation = cx.scene.rotation(sprite) + 0.02 * tick.delta_time as f32;
            _ = cx.scene.set_rotation(sprite, rotation);
        });
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rpixi::app::{WindowOptions, run};

    let frames: Option<u32> = std::env::args().nth(1).map(|n| n.parse()).transpose()?;
    let options = WindowOptions {
        title: "rpixi".to_owned(),
        app: options(),
    };
    run(options, move |cx| {
        start(cx);
        let mut count = 0;
        cx.app.ticker.add(move |cx, _| {
            count += 1;
            if Some(count) == frames {
                cx.app.exit();
            }
        });
    })?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().and_then(|window| window.document());
        let canvas = document.and_then(|document| document.query_selector("canvas").ok()?);
        let canvas = canvas.and_then(|canvas| canvas.dyn_into::<web_sys::HtmlCanvasElement>().ok());
        let Some(canvas) = canvas else {
            return;
        };
        // It goes on without the handle.
        _ = rpixi::app::WebApp::open(canvas, options(), start).await;
    });
}
