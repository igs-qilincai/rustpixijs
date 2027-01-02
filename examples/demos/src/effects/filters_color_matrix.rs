// Ported from PixiJS v8.24.0 examples/filters_color-matrix.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi::events::EventType;
use rpixi_core::interface::{Effects, EventMode, FillStyle, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::filter::ColorMatrixFilter;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("filters_color-matrix", start);

const ASSETS: [&str; 5] = [
    "https://pixijs.com/assets/bg_rotate.jpg",
    "https://pixijs.com/assets/bg_scene_rotate.jpg",
    "https://pixijs.com/assets/light_rotate_2.png",
    "https://pixijs.com/assets/light_rotate_1.png",
    "https://pixijs.com/assets/panda.png",
];

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let photos = cx.app.assets.load_all(ASSETS, Default::default());
    let app = demo.clone();
    demo.wait_for(cx, photos, move |cx, photos| compose(cx, &app, &photos));
    Ok(())
}

fn compose(cx: &mut Context<'_>, app: &DemoApp, photos: &LoadedAssets) -> DemoResult {
    let stage = app.stage();
    let screen = app.screen();
    let center = [screen.width / 2., screen.height / 2.];
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    let mut nodes = [group; 5];
    for (node, url) in nodes.iter_mut().zip(ASSETS) {
        let mut sprite = Sprite::new(photos.get::<Texture>(url)?);
        sprite.set_anchor(Point::splat(0.5));
        *node = cx.scene.create(sprite);
    }
    // The example keeps rotating the back image but never adds it to the stage.
    let [back, front, light2, light1, panda] = nodes;
    cx.scene.set_position(back, center)?;
    cx.scene.set_position(group, center)?;
    for node in [front, light2, light1, panda] {
        cx.scene.add_child(group, node)?;
    }
    cx.scene.add_child(stage, group)?;

    let filter = ColorMatrixFilter::new();
    let effects = Effects {
        filters: Some([filter.filter()].into()),
        ..Effects::default()
    };
    cx.scene.set_effects(group, effects.clone())?;
    let mut enabled = true;
    app.on_event(cx, stage, EventType::PointerTap, move |cx, _| {
        enabled = !enabled;
        cx.scene.set_effects(
            group,
            if enabled {
                effects.clone()
            } else {
                Effects::default()
            },
        )?;
        Ok(())
    })?;
    let style = TextStyle {
        font_size: 12.,
        font_weight: 700,
        fill: FillStyle::new(0xffffff, 1.),
        ..TextStyle::default()
    };
    let help = cx
        .scene
        .create_view(Text::new("Click or tap to turn filters on / off.", style));
    cx.scene.set_position(help, [10., screen.height - 25.])?;
    cx.scene.add_child(stage, help)?;

    let mut matrix = filter.matrix();
    let (mut count, mut angle) = (0.0_f64, 0.0_f64);
    app.on_tick(cx, move |cx, _| {
        angle += 0.01;
        for (node, turn) in [
            (back, angle),
            (front, -angle),
            (light1, angle * 2.),
            (light2, angle),
        ] {
            cx.scene.set_rotation(node, turn as f32)?;
        }
        let scale = [count.sin(), count.cos()].map(|value| (1. + value * 0.04) as f32);
        cx.scene.set_scale(panda, scale)?;
        count += 0.1;
        matrix[1] = (count.sin() * 3.) as f32;
        matrix[2] = count.cos() as f32;
        matrix[3] = (count.cos() * 1.5) as f32;
        matrix[4] = ((count / 3.).sin() * 2.) as f32;
        matrix[5] = (count / 2.).sin() as f32;
        matrix[6] = (count / 4.).sin() as f32;
        filter.set_matrix(&matrix);
        Ok(())
    });
    Ok(())
}
