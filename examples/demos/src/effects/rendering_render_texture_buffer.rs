// Ported from PixiJS v8.24.0 examples/rendering_render-texture_buffer.ts.

use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi_core::interface::{NodeKind, RenderOptions, RenderTarget, Texture, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("rendering_render-texture_buffer", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let urls: Vec<_> = (1..=8)
        .map(|n| format!("https://pixijs.com/assets/rt_object_0{n}.png"))
        .collect();
    let fruits = cx.app.assets.load_all(&urls, Default::default());
    let app = demo.clone();
    demo.wait_for(cx, fruits, move |cx, fruits| spin(cx, &app, &urls, &fruits));
    Ok(())
}

fn spin(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    urls: &[String],
    fruits: &LoadedAssets,
) -> DemoResult {
    let screen = demo.screen();
    let descriptor = TextureDescriptor::new(screen.width as u32, screen.height as u32);
    // The stage shows one of them and is drawn into the other one.
    let mut shown = cx.scene.textures.create_target(descriptor.clone())?;
    let mut drawn = cx.scene.textures.create_target(descriptor)?;

    let mut output = Sprite::new(shown);
    output.set_anchor(Point::splat(0.5));
    let output = cx.scene.create(output);
    cx.scene.set_position(output, [400.0, 300.0])?;
    cx.scene.add_child(demo.stage(), output)?;

    let stuff = cx.scene.create(NodeKind::Container);
    cx.scene.set_position(stuff, [400.0, 300.0])?;
    cx.scene.add_child(demo.stage(), stuff)?;
    let mut items = Vec::new();
    for url in urls.iter().cycle().take(20) {
        let mut item = Sprite::new(fruits.get::<Texture>(url)?);
        item.set_anchor(Point::splat(0.5));
        let item = cx.scene.create(item);
        let x = demo.random() * 400.0 - 200.0;
        let y = demo.random() * 400.0 - 200.0;
        cx.scene.set_position(item, [x as f32, y as f32])?;
        cx.scene.add_child(stuff, item)?;
        items.push(item);
    }

    let stage = demo.stage();
    let (mut item_turn, mut stuff_turn, mut count) = (0.0, 0.0, 0.0);
    demo.on_tick(cx, move |cx, _| {
        item_turn += 0.1;
        stuff_turn -= 0.01;
        count += 0.01;
        for &item in &items {
            cx.scene.set_rotation(item, item_turn as f32)?;
        }
        std::mem::swap(&mut shown, &mut drawn);
        if let Some(output) = cx.scene.view_mut::<Sprite>(output) {
            output.set_texture(shown);
        }
        cx.scene.set_rotation(stuff, stuff_turn as f32)?;
        let scale = 1.0 + f64::sin(count) * 0.2;
        cx.scene.set_scale(output, Point::splat(scale as f32))?;
        // Draws on top of what is there.
        let options = RenderOptions {
            target: RenderTarget::texture(drawn),
            clear: None,
            transform: None,
        };
        cx.render(stage, &options)?;
        Ok(())
    });
    Ok(())
}
