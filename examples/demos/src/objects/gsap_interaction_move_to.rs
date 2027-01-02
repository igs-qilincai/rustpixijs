// Ported from PixiJS v8.24.0 examples/gsap_interaction_moveTo.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi::events::EventType;
use rpixi_core::interface::{EventMode, SamplerStyle, ScaleMode, Texture, WrapMode};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::common::{Ease, QuickTo};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_interaction_moveTo", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx.app.assets.load("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, texture: Texture| {
        let style = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);
        cx.scene.textures.set_style(texture.source(), style)?;
        let mut bunny = Sprite::new(texture);
        bunny.set_anchor(Point::splat(0.5));
        let bunny = cx.scene.create(bunny);
        let screen = app.screen();
        let center = [screen.width / 2.0, screen.height / 2.0];
        cx.scene.set_position(bunny, center)?;
        cx.scene.set_width(bunny, 100.0)?;
        let scale = cx.scene.scale(bunny).x;
        cx.scene.set_scale(bunny, Point::splat(scale))?;
        cx.scene.set_event_mode(bunny, EventMode::Static)?;
        cx.scene.add_child(app.stage(), bunny)?;

        let motion = Rc::new(RefCell::new(
            center.map(|v| QuickTo::new(f64::from(v), 0.6, Ease::Power3Out)),
        ));
        let target = Rc::clone(&motion);
        app.on_event(cx, bunny, EventType::GlobalPointerMove, move |_, event| {
            let [x, y] = &mut *target.borrow_mut();
            x.target(f64::from(event.global.x));
            y.target(f64::from(event.global.y));
            Ok(())
        })?;
        app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            let point = motion
                .borrow_mut()
                .each_mut()
                .map(|axis| axis.advance(tick.delta_ms / 1000.0) as f32);
            cx.scene.set_position(bunny, point)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
