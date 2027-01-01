// Ported from PixiJS v8.24.0 examples/container_mask_filters_blur.ts.

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Effects, EventMode, HitArea, Mask, Texture};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;
use rpixi_render::filter::BlurFilter;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("container_mask_filters_blur", start);

const RADIUS: f32 = 100.0;
const BLUR: f32 = 32.0;

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let grass = cx.app.assets.load("https://pixijs.com/assets/bg_grass.jpg");
    let app = demo.clone();
    demo.wait_for(cx, grass, move |cx, grass| light(cx, &app, grass));
    Ok(())
}

fn light(cx: &mut Context<'_>, demo: &DemoApp, grass: Texture) -> DemoResult {
    let (stage, screen) = (demo.stage(), demo.screen());
    let background = cx.scene.create(Sprite::new(grass));
    cx.scene.add_child(stage, background)?;
    cx.scene.set_width(background, screen.width)?;
    cx.scene.set_height(background, screen.height)?;

    let half = RADIUS + BLUR;
    let circle = Graphics::new();
    circle.circle(half, half, RADIUS).fill(0xff0000);
    let circle = cx.scene.create(circle);
    let effects = Effects {
        filters: Some([BlurFilter::new(BLUR).filter()].into()),
        ..Effects::default()
    };
    cx.scene.set_effects(circle, effects)?;
    let options = GenerateTextureOptions {
        resolution: Some(1.0),
        ..GenerateTextureOptions::new(Rectangle::new(0.0, 0.0, half * 2.0, half * 2.0))
    };
    let texture = cx.generate_texture(circle, &options)?;
    let focus = cx.scene.create(Sprite::new(texture));
    cx.scene.add_child(stage, focus)?;
    cx.scene.set_mask(background, Some(Mask::new(focus)))?;

    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    demo.on_event(cx, stage, EventType::PointerMove, move |cx, event| {
        let size = cx.scene.size(focus)?;
        let place = [event.global.x - size.x / 2.0, event.global.y - size.y / 2.0];
        cx.scene.set_position(focus, place)?;
        Ok(())
    })?;
    Ok(())
}
