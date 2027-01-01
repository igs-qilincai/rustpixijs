// Ported from PixiJS v8.24.0 examples/tiling-sprite_transform_animation.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::Texture;
use rpixi_core::math::Point;
use rpixi_core::objects::TilingSprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("tiling-sprite_transform_animation", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/p2.jpeg");
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, texture| {
        let screen = app.screen();
        let node = cx
            .scene
            .create_view(TilingSprite::new(texture, screen.width, screen.height));
        cx.scene.add_child(app.stage(), node)?;
        let mut count = 0.0_f64;
        app.on_tick(cx, move |cx, _| {
            count += 0.005;
            let sprite = cx
                .scene
                .view_mut::<TilingSprite>(node)
                .ok_or("expected a tiling sprite")?;
            sprite.tile_scale = Point::new((2.0 + count.sin()) as f32, (2.0 + count.cos()) as f32);
            sprite.tile_position.x += 1.0;
            sprite.tile_position.y += 1.0;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
