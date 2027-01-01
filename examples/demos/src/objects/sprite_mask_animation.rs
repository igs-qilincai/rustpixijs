// Ported from PixiJS v8.24.0 examples/sprite_mask_animation.ts.

use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi_core::interface::{EventMode, Mask, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("sprite_mask_animation", start);

const PLANE: &str = "https://pixijs.com/assets/bg_plane.jpg";
const CELLS: &str = "https://pixijs.com/assets/cells.png";
const FLOWER: &str = "https://pixijs.com/assets/flowerTop.png";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let images = cx
        .app
        .assets
        .load_all([PLANE, CELLS, FLOWER], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| wander(cx, &app, &images));
    Ok(())
}

fn wander(cx: &mut Context<'_>, demo: &DemoApp, images: &LoadedAssets) -> DemoResult {
    let stage = demo.stage();
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    let plane = cx.scene.create(Sprite::new(images.get::<Texture>(PLANE)?));
    let cells = cx.scene.create(Sprite::new(images.get::<Texture>(CELLS)?));
    cx.scene.set_scale(cells, Point::splat(1.5))?;
    let mut flower = Sprite::new(images.get::<Texture>(FLOWER)?);
    flower.set_anchor(Point::splat(0.5));
    let flower = cx.scene.create(flower);
    let (mut x, mut y) = (310.0, 190.0);
    cx.scene.set_position(flower, [x as f32, y as f32])?;
    cx.scene.set_mask(cells, Some(Mask::new(flower)))?;
    for node in [plane, flower, cells] {
        cx.scene.add_child(stage, node)?;
    }

    let app = demo.clone();
    let next = move || {
        let x = (app.random() * 550.0).floor();
        (x, (app.random() * 300.0).floor())
    };
    let mut target = next();
    demo.on_tick(cx, move |cx, _| {
        x += (target.0 - x) * 0.1;
        y += (target.1 - y) * 0.1;
        cx.scene.set_position(flower, [x as f32, y as f32])?;
        if f64::abs(x - target.0) < 1.0 {
            target = next();
        }
        Ok(())
    });
    Ok(())
}
