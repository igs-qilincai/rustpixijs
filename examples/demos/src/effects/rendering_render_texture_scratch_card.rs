// Ported from PixiJS v8.24.0 examples/rendering_render-texture_scratch-card.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    EventMode, HitArea, Mask, RenderOptions, RenderTarget, StrokeStyle, Texture, TextureDescriptor,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("rendering_render-texture_scratch-card", start);

const GRASS: &str = "https://pixijs.com/assets/bg_grass.jpg";
const REVEAL: &str = "https://pixijs.com/assets/bg_rotate.jpg";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let photos = cx.app.assets.load_all([GRASS, REVEAL], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, photos, move |cx, photos| {
        let screen = app.screen();
        let stage = app.stage();
        let grass = cx.scene.create(Sprite::new(photos.get::<Texture>(GRASS)?));
        let photo = cx.scene.create(Sprite::new(photos.get::<Texture>(REVEAL)?));
        for node in [grass, photo] {
            cx.scene.set_size(node, [screen.width, screen.height])?;
            cx.scene.add_child(stage, node)?;
        }
        let texture = cx.scene.textures.create_target(TextureDescriptor::new(
            screen.width as u32,
            screen.height as u32,
        ))?;
        let mask = cx.scene.create(Sprite::new(texture));
        cx.scene.add_child(stage, mask)?;
        cx.scene.set_mask(photo, Some(Mask::new(mask)))?;
        cx.scene.set_event_mode(stage, EventMode::Static)?;
        cx.scene
            .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;

        let brush = Graphics::new();
        brush.circle(0., 0., 50.).fill(0xffffff);
        let brush = cx.scene.create(brush);
        let stroke = Graphics::new();
        let path = stroke.context().clone();
        let line = cx.scene.create(stroke);
        let last = Rc::new(Cell::new(None::<Point>));
        for kind in [
            EventType::PointerDown,
            EventType::PointerMove,
            EventType::PointerUp,
            EventType::PointerUpOutside,
        ] {
            let last = Rc::clone(&last);
            let path = path.clone();
            let options = RenderOptions {
                target: RenderTarget::texture(texture),
                clear: None,
                transform: None,
            };
            app.on_event(cx, stage, kind, move |cx, event| {
                match kind {
                    EventType::PointerDown => last.set(None),
                    EventType::PointerMove if last.get().is_some() => {}
                    _ => {
                        last.set(None);
                        return Ok(());
                    }
                }
                let point = event.global;
                cx.scene.set_position(brush, point)?;
                cx.render(brush, &options)?;
                if let Some(prev) = last.replace(Some(point)) {
                    path.clear()
                        .move_to(prev.x, prev.y)
                        .line_to(point.x, point.y)
                        .stroke(StrokeStyle::new(100., 0xffffff));
                    cx.render(line, &options)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    });
    Ok(())
}
