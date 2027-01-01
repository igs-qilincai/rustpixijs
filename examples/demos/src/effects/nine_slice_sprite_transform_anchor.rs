// Ported from PixiJS v8.24.0 examples/nine-slice-sprite_transform_anchor.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;

use super::nine_slice_sprite_basic::{IMAGE, panel};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("nine-slice-sprite_transform_anchor", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let image = cx.app.assets.load(IMAGE);
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture| {
        let screen = app.screen();
        let (x, y) = (screen.width * 0.5, screen.height * 0.5);
        let node = cx.scene.create_view(panel(texture, x, y));
        cx.scene.set_position(node, [x, y])?;
        cx.scene.add_child(app.stage(), node)?;
        let mut rotation = 0.0f64;
        app.on_tick(cx, move |cx, _| {
            rotation += 0.01;
            cx.scene.set_rotation(node, rotation as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
