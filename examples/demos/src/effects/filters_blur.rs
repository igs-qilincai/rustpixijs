// Ported from PixiJS v8.24.0 examples/filters_blur.ts.

use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi_core::interface::{Effects, Texture};
use rpixi_core::scene::Sprite;
use rpixi_render::filter::BlurFilter;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("filters_blur", start);

const BACKGROUND: &str = "https://pixijs.com/assets/pixi-filters/bg_depth_blur.jpg";
const DUDES: &str = "https://pixijs.com/assets/pixi-filters/depth_blur_dudes.jpg";
const MOBY: &str = "https://pixijs.com/assets/pixi-filters/depth_blur_moby.jpg";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let assets = &cx.app.assets;
    let images = assets.load_all([BACKGROUND, DUDES, MOBY], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| blur(cx, &app, &images));
    Ok(())
}

fn blur(cx: &mut Context<'_>, demo: &DemoApp, images: &LoadedAssets) -> DemoResult {
    let (stage, screen) = (demo.stage(), demo.screen());
    let scene = &mut *cx.scene;
    let background = scene.create(Sprite::new(images.get::<Texture>(BACKGROUND)?));
    scene.set_width(background, screen.width)?;
    scene.set_height(background, screen.height)?;
    scene.add_child(stage, background)?;

    let middle = screen.width / 2.0;
    let mut filters = Vec::new();
    for (url, position) in [
        (DUDES, [middle - 315.0, 200.0]),
        (MOBY, [middle - 200.0, 100.0]),
    ] {
        let sprite = scene.create(Sprite::new(images.get::<Texture>(url)?));
        scene.set_position(sprite, position)?;
        scene.add_child(stage, sprite)?;
        let filter = BlurFilter::default();
        let effects = Effects {
            filters: Some([filter.filter()].into()),
            ..Effects::default()
        };
        scene.set_effects(sprite, effects)?;
        filters.push(filter);
    }

    let mut count = 0.0_f64;
    demo.on_tick(cx, move |_, _| {
        count += 0.005;
        filters[0].set_strength((20.0 * count.cos()) as f32);
        filters[1].set_strength((20.0 * count.sin()) as f32);
        Ok(())
    });
    Ok(())
}
