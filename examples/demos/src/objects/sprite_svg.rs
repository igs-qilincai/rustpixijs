// Ported from PixiJS v8.24.0 examples/sprite_svg.ts.

use rpixi::app::Context;
use rpixi::assets::{AssetData, UnresolvedAsset};
use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, Setup};

pub const DEMO: Demo = Demo::new("sprite_svg", |cx, demo| {
    show_tiger(cx, demo, AssetData::new());
    Ok(())
})
.with_setup(SETUP);

pub(super) const SETUP: Setup = Setup {
    antialias: true,
    ..Setup::DEFAULT
};

/// The demo `sprite_svg_custom-data` is the same with other `data`.
pub(super) fn show_tiger(cx: &mut Context<'_>, demo: &DemoApp, data: AssetData) {
    let tiger = UnresolvedAsset {
        data: Some(data),
        ..UnresolvedAsset::new("https://pixijs.com/assets/tiger.svg")
    };
    let texture = cx.app.assets.load::<Texture>(tiger);
    let app = demo.clone();
    demo.wait_for(cx, texture, move |cx, texture| {
        let sprite = cx.scene.create(Sprite::new(texture));
        let bounds = cx.scene.local_bounds(sprite)?.rectangle();
        let center = [
            (bounds.x + bounds.width) / 2.0,
            (bounds.y + bounds.height) / 2.0,
        ];
        cx.scene.set_pivot(sprite, center)?;
        let screen = app.screen();
        cx.scene
            .set_position(sprite, [screen.width / 2.0, screen.height / 2.0])?;
        cx.scene.add_child(app.stage(), sprite)?;
        let mut rotation = 0.0;
        app.on_tick(cx, move |cx, _| {
            rotation += 0.01;
            cx.scene.set_rotation(sprite, rotation as f32)?;
            let scale = 2.0 + f64::sin(rotation);
            cx.scene.set_scale(sprite, Point::splat(scale as f32))?;
            Ok(())
        });
        Ok(())
    });
}
