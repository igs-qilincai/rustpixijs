// Ported from PixiJS v8.24.0 examples/filters_displacement.ts.

use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi_core::interface::{
    Effects, Filter, NodeKind, SamplerStyle, ScaleMode, Texture, WrapMode,
};
use rpixi_core::scene::Sprite;
use rpixi_render::filter::DisplacementFilter;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("filters_displacement", start);

const FLAG: &str = "https://pixijs.com/assets/pixi-filters/flag.png";
const MAP: &str = "https://pixijs.com/assets/pixi-filters/displacement_map_repeat.jpg";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let images = cx.app.assets.load_all([FLAG, MAP], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| wave(cx, &app, &images));
    Ok(())
}

fn wave(cx: &mut Context<'_>, demo: &DemoApp, images: &LoadedAssets) -> DemoResult {
    let scene = &mut *cx.scene;
    let container = scene.create(NodeKind::Container);
    scene.add_child(demo.stage(), container)?;
    let flag = scene.create(Sprite::new(images.get::<Texture>(FLAG)?));
    scene.add_child(container, flag)?;
    scene.set_position(flag, [100.0, 100.0])?;

    let map: Texture = images.get(MAP)?;
    let repeat = SamplerStyle::new(WrapMode::Repeat, ScaleMode::Linear);
    scene.textures.set_style(map.source(), repeat)?;
    let map = scene.create(Sprite::new(map));
    scene.set_position(map, [100.0, 100.0])?;
    scene.add_child(demo.stage(), map)?;

    let displacement = DisplacementFilter::new(scene, map).ok_or("the map is no sprite")?;
    displacement.set_scale([60.0, 120.0]);
    let filter = Filter {
        padding: 10.0,
        ..displacement.filter()
    };
    let effects = Effects {
        filters: Some([filter].into()),
        ..Effects::default()
    };
    scene.set_effects(flag, effects)?;

    demo.on_tick(cx, move |cx, _| {
        // The texture repeats, so any place will do.
        let mut position = cx.scene.position(map);
        position.x += 1.0;
        if position.x > cx.scene.width(map)? {
            position.x = 0.0;
        }
        cx.scene.set_position(map, position)?;
        Ok(())
    });
    Ok(())
}
