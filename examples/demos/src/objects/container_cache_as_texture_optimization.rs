// Ported from PixiJS v8.24.0 examples/container_cache-as-texture_optimization.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::Context;
use rpixi::assets::Spritesheet;
use rpixi::events::EventType;
use rpixi_core::interface::{CacheOptions, EventMode, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo =
    Demo::new("container_cache-as-texture_optimization", start).with_setup(Setup {
        background: "#1099bb",
        ..Setup::DEFAULT
    });

const FRAMES: [&str; 4] = ["eggHead.png", "flowerTop.png", "helmlok.png", "skully.png"];

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let sheet = cx
        .app
        .assets
        .load::<Rc<Spritesheet>>("https://pixijs.com/assets/spritesheet/monsters.json");
    let app = demo.clone();
    demo.wait_for(cx, sheet, move |cx, _| populate(cx, &app));
    Ok(())
}

fn populate(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let stage = demo.stage();
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    let group = cx.scene.create(NodeKind::Container);
    cx.scene
        .set_position(group, [screen.width / 2.0, screen.height / 2.0])?;
    cx.scene.add_child(stage, group)?;

    let mut aliens = Vec::with_capacity(100);
    for name in FRAMES.into_iter().cycle().take(100) {
        let texture = cx
            .app
            .assets
            .get::<Texture>(name)
            .ok_or_else(|| format!("missing frame {name}"))?;
        let mut alien = Sprite::new(texture);
        alien.set_anchor(Point::splat(0.5));
        let alien = cx.scene.create(alien);
        let [_, r, g, b] = ((demo.random() * f64::from(0xff_ffff)) as u32).to_be_bytes();
        cx.scene.set_tint(alien, [r, g, b])?;
        let place = [screen.width, screen.height]
            .map(|length| ((demo.random() - 0.5) * f64::from(length)) as f32);
        cx.scene.set_position(alien, place)?;
        cx.scene.add_child(group, alien)?;
        aliens.push(alien);
    }

    demo.on_event(cx, stage, EventType::PointerTap, move |cx, _| {
        let enable = cx.scene.cache(group).is_none();
        cx.scene
            .set_cache(group, enable.then(CacheOptions::default))?;
        Ok(())
    })?;
    let (mut turn, mut count) = (0.0_f64, 0.0_f64);
    demo.on_tick(cx, move |cx, _| {
        // While cached, the children keep turning behind the frozen picture.
        turn += 0.1;
        for &alien in &aliens {
            cx.scene.set_rotation(alien, turn as f32)?;
        }
        count += 0.01;
        cx.scene
            .set_scale(group, Point::splat(count.sin() as f32))?;
        cx.scene.set_rotation(group, count as f32)?;
        Ok(())
    });
    Ok(())
}
