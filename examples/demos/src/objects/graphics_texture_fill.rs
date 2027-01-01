// Ported from PixiJS v8.24.0 examples/graphics_texture-fill.ts.

use rpixi::app::Context;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::Texture;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_texture-fill", start).with_setup(Setup {
    antialias: true,
    background: "white",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let url = "https://pixijs.com/assets/panda.png";
    let panda = cx.app.assets.load::<Texture>(url);
    let app = demo.clone();
    demo.wait_for(cx, panda, move |cx, panda| {
        let layout = cx.scene.textures.layout(&panda);
        let size = layout.ok_or("the texture has no size")?.orig;
        let (x, y) = (-size.width / 2.0, -size.height / 2.0);
        let pandas = GraphicsContext::new();
        pandas
            .circle(0.0, 0.0, 120.0)
            .fill("green")
            .texture(&panda, 0xffffff, x, y, None, None)
            // A small one next to it.
            .translate(100.0, 100.0)
            .scale(0.4, 0.4)
            .texture(&panda, "yellow", 0.0, 0.0, None, None);

        let screen = app.screen();
        let (x, y) = (screen.width / 2.0, screen.height / 2.0);
        for (position, rotation) in [([x, y], 0.0), ([x - 200.0, y - 200.0], 0.5)] {
            let node = cx.scene.create(Graphics::from_context(pandas.clone()));
            cx.scene.set_position(node, position)?;
            cx.scene.set_rotation(node, rotation)?;
            cx.scene.add_child(app.stage(), node)?;
        }
        Ok(())
    });
    Ok(())
}
