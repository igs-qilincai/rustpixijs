// Ported from PixiJS v8.24.0 examples/container_transform_pivot_basic.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("container_transform_pivot_basic", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let grid = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(demo.stage(), grid)?;
    let image = cx.app.assets.load("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture: Texture| {
        for row in 0..5 {
            for column in 0..5 {
                let bunny = cx.scene.create(Sprite::new(texture.clone()));
                cx.scene
                    .set_position(bunny, [(column * 40) as f32, (row * 40) as f32])?;
                cx.scene.add_child(grid, bunny)?;
            }
        }
        let screen = app.screen();
        cx.scene
            .set_position(grid, [screen.width / 2.0, screen.height / 2.0])?;
        let pivot = [cx.scene.width(grid)? / 2.0, cx.scene.height(grid)? / 2.0];
        cx.scene.set_pivot(grid, pivot)?;
        let mut rotation = 0.0;
        app.on_tick(cx, move |cx, tick| {
            rotation -= 0.01 * tick.delta_time;
            cx.scene.set_rotation(grid, rotation as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
