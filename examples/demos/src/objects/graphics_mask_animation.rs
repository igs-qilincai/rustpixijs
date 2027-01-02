// Ported from PixiJS v8.24.0 examples/graphics_mask_animation.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi::events::EventType;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{EventMode, FillStyle, Mask, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_mask_animation", start).with_setup(Setup {
    antialias: true,
    ..Setup::DEFAULT
});

const IMAGES: [&str; 5] = [
    "https://pixijs.com/assets/bg_rotate.jpg",
    "https://pixijs.com/assets/bg_scene_rotate.jpg",
    "https://pixijs.com/assets/light_rotate_2.png",
    "https://pixijs.com/assets/light_rotate_1.png",
    "https://pixijs.com/assets/panda.png",
];

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    cx.scene.set_event_mode(demo.stage(), EventMode::Static)?;
    let load = cx.app.assets.load_all(IMAGES, Default::default());
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, pictures| animate(cx, &app, &pictures));
    Ok(())
}

fn animate(cx: &mut Context<'_>, demo: &DemoApp, pictures: &LoadedAssets) -> DemoResult {
    let stage = demo.stage();
    let screen = demo.screen();
    let center = [screen.width / 2.0, screen.height / 2.0];
    let group = cx.scene.create(NodeKind::Container);
    let mut add_sprite = |parent, name: &str| {
        let mut sprite = Sprite::new(pictures.get::<Texture>(name)?);
        sprite.set_anchor(Point::splat(0.5));
        let id = cx.scene.create(sprite);
        cx.scene.add_child(parent, id)?;
        Ok::<_, Box<dyn std::error::Error>>(id)
    };
    let background = add_sprite(stage, IMAGES[0])?;
    let foreground = add_sprite(group, IMAGES[1])?;
    let light2 = add_sprite(group, IMAGES[2])?;
    let light1 = add_sprite(group, IMAGES[3])?;
    let panda = add_sprite(group, IMAGES[4])?;
    cx.scene.add_child(stage, group)?;

    let shape = Graphics::new();
    let drawing = shape.context().clone();
    let mask = cx.scene.create(shape);
    cx.scene.add_child(stage, mask)?;
    for node in [background, group, mask] {
        cx.scene.set_position(node, center)?;
    }
    cx.scene.set_mask(group, Some(Mask::new(mask)))?;
    demo.on_event(cx, stage, EventType::PointerTap, move |cx, _| {
        let enabled = cx.scene.mask(group).is_none();
        cx.scene.set_mask(group, enabled.then(|| Mask::new(mask)))?;
        Ok(())
    })?;

    let style = TextStyle {
        font_size: 12.0,
        font_weight: 700,
        fill: FillStyle::new("white", 1.0),
        ..TextStyle::default()
    };
    let label = cx
        .scene
        .create_view(Text::new("Click or tap to turn masking on / off.", style));
    cx.scene.set_position(label, [10.0, screen.height - 26.0])?;
    cx.scene.add_child(stage, label)?;

    let (mut rotation, mut count) = (0.0_f64, 0.0_f64);
    demo.on_tick(cx, move |cx, _| {
        rotation += 0.01;
        for (node, factor) in [
            (background, 1.0),
            (foreground, -1.0),
            (light1, 2.0),
            (light2, 1.0),
        ] {
            cx.scene.set_rotation(node, (rotation * factor) as f32)?;
        }
        let size = [count.sin(), count.cos()].map(|wave| (1.0 + wave * 0.04) as f32);
        cx.scene.set_scale(panda, size)?;
        count += 0.1;
        let (sin, cos) = (count.sin() * 20.0, count.cos() * 20.0);
        let corners = [
            [-120.0 + sin, -100.0 + cos],
            [120.0 + cos, -100.0 + sin],
            [120.0 + sin, 100.0 + cos],
            [-120.0 + cos, 100.0 + sin],
        ];
        let [[x, y], others @ ..] = corners.map(|pair| pair.map(|v| v as f32));
        drawing.clear().move_to(x, y);
        for [x, y] in others {
            drawing.line_to(x, y);
        }
        drawing.fill(FillStyle::new(0x8bc5ff, 0.4));
        cx.scene.set_rotation(mask, (count * 0.1) as f32)?;
        Ok(())
    });
    Ok(())
}
