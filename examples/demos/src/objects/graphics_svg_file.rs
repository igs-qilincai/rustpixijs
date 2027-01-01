// Ported from PixiJS v8.24.0 examples/graphics_svg_file.ts.

use rpixi::app::Context;
use rpixi::assets::{AssetData, UnresolvedAsset};
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::math::Point;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_svg_file", start).with_setup(Setup {
    antialias: true,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let data = AssetData::new().with("parseAsGraphicsContext", true);
    let tiger = UnresolvedAsset::new("https://pixijs.com/assets/tiger.svg").with_data(data);
    let tiger = cx.app.assets.load::<GraphicsContext>(tiger);
    let app = demo.clone();
    demo.wait_for(cx, tiger, move |cx, tiger| {
        let graphics = cx.scene.create(Graphics::from_context(tiger));
        // The document is not centered.
        let bounds = cx.scene.local_bounds(graphics)?.rectangle();
        let center = [
            (bounds.x + bounds.width) / 2.0,
            (bounds.y + bounds.height) / 2.0,
        ];
        cx.scene.set_pivot(graphics, center)?;
        let screen = app.screen();
        cx.scene
            .set_position(graphics, [screen.width / 2.0, screen.height / 2.0])?;
        cx.scene.add_child(app.stage(), graphics)?;
        let mut rotation = 0.0_f64;
        app.on_tick(cx, move |cx, _| {
            rotation += 0.01;
            cx.scene.set_rotation(graphics, rotation as f32)?;
            let scale = 2.0 + rotation.sin();
            cx.scene.set_scale(graphics, Point::splat(scale as f32))?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
