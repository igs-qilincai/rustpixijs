// Ported from PixiJS v8.24.0 examples/offscreen-canvas.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("offscreen-canvas", start)
    .with_setup(Setup {
        background: "#1099bb",
        ..Setup::DEFAULT
    })
    .with_offscreen_canvas();

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let grid = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(demo.stage(), grid)?;
    let image = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture| {
        for i in 0..25 {
            let mut sprite = Sprite::new(texture.clone());
            sprite.set_anchor(Point::splat(0.5));
            let node = cx.scene.create(sprite);
            cx.scene
                .set_position(node, [(i % 5 * 40) as f32, (i / 5 * 40) as f32])?;
            cx.scene.add_child(grid, node)?;
        }
        let screen = app.screen();
        cx.scene
            .set_position(grid, [screen.width * 0.5, screen.height * 0.5])?;
        let pivot = [cx.scene.width(grid)? * 0.5, cx.scene.height(grid)? * 0.5];
        cx.scene.set_pivot(grid, pivot)?;
        let mut angle = 0.;
        app.on_tick(cx, move |cx, tick| {
            angle -= 0.01 * tick.delta_time;
            cx.scene.set_rotation(grid, angle as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
