// Ported from PixiJS v8.24.0 examples/filters_displacement_interactive.ts.

use std::f64::consts::{FRAC_PI_2, TAU};

use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi::events::EventType;
use rpixi_core::interface::{Effects, EventMode, NodeId, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::{Scene, Sprite};
use rpixi_render::filter::DisplacementFilter;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("filters_displacement_interactive", start);

const MAGGOT: &str = "https://pixijs.com/assets/maggot.png";
const DISPLACE: &str = "https://pixijs.com/assets/pixi-filters/displace.png";
const RING: &str = "https://pixijs.com/assets/pixi-filters/ring.png";
const GRASS: &str = "https://pixijs.com/assets/bg_grass.jpg";

const PADDING: f64 = 100.0;

struct Maggot {
    node: NodeId,
    direction: f64,
    turn_speed: f64,
    x: f64,
    y: f64,
    scale: f64,
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let urls = [MAGGOT, DISPLACE, RING, GRASS];
    let images = cx.app.assets.load_all(urls, Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| crawl(cx, &app, &images));
    Ok(())
}

fn centered(scene: &mut Scene, texture: Texture) -> NodeId {
    let mut sprite = Sprite::new(texture);
    sprite.set_anchor(Point::splat(0.5));
    scene.create(sprite)
}

fn crawl(cx: &mut Context<'_>, demo: &DemoApp, images: &LoadedAssets) -> DemoResult {
    let (stage, screen) = (demo.stage(), demo.screen());
    let scene = &mut *cx.scene;
    scene.set_event_mode(stage, EventMode::Static)?;
    let container = scene.create(NodeKind::Container);
    scene.add_child(stage, container)?;

    let [width, height] =
        [screen.width, screen.height].map(|length| f64::from(length) + PADDING * 2.0);
    let mut maggots = Vec::new();
    for _ in 0..20 {
        let node = centered(scene, images.get(MAGGOT)?);
        scene.add_child(container, node)?;
        let maggot = Maggot {
            node,
            direction: demo.random() * TAU,
            turn_speed: demo.random() - 0.8,
            x: demo.random() * width,
            y: demo.random() * height,
            scale: 1.0 + demo.random() * 0.3,
        };
        scene.set_position(node, [maggot.x as f32, maggot.y as f32])?;
        scene.set_scale(node, Point::splat(maggot.scale as f32))?;
        maggots.push(maggot);
    }

    let map = centered(scene, images.get(DISPLACE)?);
    scene.add_child(stage, map)?;
    let displacement = DisplacementFilter::new(scene, map).ok_or("the map is no sprite")?;
    displacement.set_scale([150.0, 150.0]);
    let effects = Effects {
        filters: Some([displacement.filter()].into()),
        ..Effects::default()
    };
    scene.set_effects(container, effects)?;

    let ring = centered(scene, images.get(RING)?);
    scene.set_visible(ring, false)?;
    scene.add_child(stage, ring)?;

    let grass = scene.create(Sprite::new(images.get::<Texture>(GRASS)?));
    scene.set_width(grass, screen.width)?;
    scene.set_height(grass, screen.height)?;
    scene.set_alpha(grass, 0.4)?;
    scene.add_child(container, grass)?;

    for kind in [EventType::MouseMove, EventType::TouchMove] {
        demo.on_event(cx, stage, kind, move |cx, event| {
            cx.scene.set_visible(ring, true)?;
            let place = [event.global.x - 25.0, event.global.y];
            cx.scene.set_position(map, place)?;
            cx.scene.set_position(ring, place)?;
            Ok(())
        })?;
    }

    let mut count = 0.0_f64;
    demo.on_tick(cx, move |cx, _| {
        count += 0.05;
        for maggot in &mut maggots {
            maggot.direction += maggot.turn_speed * 0.01;
            maggot.x = wrapped(maggot.x + maggot.direction.sin(), width);
            maggot.y = wrapped(maggot.y + maggot.direction.cos(), height);

            let node = maggot.node;
            let stretched = maggot.scale + count.sin() * 0.2;
            cx.scene
                .set_position(node, [maggot.x as f32, maggot.y as f32])?;
            cx.scene
                .set_rotation(node, (-maggot.direction - FRAC_PI_2) as f32)?;
            cx.scene
                .set_scale(node, [stretched as f32, maggot.scale as f32])?;
        }
        Ok(())
    });
    Ok(())
}

/// Whoever leaves the screen with its border comes back on the other side.
fn wrapped(place: f64, length: f64) -> f64 {
    if place < -PADDING {
        place + length
    } else if place > length - PADDING {
        place - length
    } else {
        place
    }
}
