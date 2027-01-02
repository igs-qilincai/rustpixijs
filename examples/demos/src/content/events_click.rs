// Ported from PixiJS v8.24.0 examples/events_click.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::interface::{EventMode, SamplerStyle, ScaleMode, Texture, WrapMode};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("events_click", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let file = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, file, move |cx, texture| {
        let style = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);
        cx.scene.textures.set_style(texture.source(), style)?;
        let mut sprite = Sprite::new(texture);
        sprite.set_anchor(Point::splat(0.5));
        let bunny = cx.scene.create(sprite);
        let screen = app.screen();
        cx.scene
            .set_position(bunny, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.set_event_mode(bunny, EventMode::Static)?;
        cx.scene.set_cursor(bunny, "pointer")?;
        app.on_event(cx, bunny, EventType::PointerDown, move |cx, _| {
            let scale = cx.scene.scale(bunny);
            cx.scene
                .set_scale(bunny, [scale.x * 1.25, scale.y * 1.25])?;
            Ok(())
        })?;
        cx.scene.add_child(app.stage(), bunny)?;
        Ok(())
    });
    Ok(())
}
