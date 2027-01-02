// Ported from PixiJS v8.24.0 examples/rendering_render-texture_basic.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::f64::consts::TAU;

use rpixi::app::Context;
use rpixi_core::interface::{NodeKind, RenderOptions, RenderTarget, Texture, TextureDescriptor};
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("rendering_render-texture_basic", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(demo.stage(), group)?;
    let image = cx.app.assets.load("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture: Texture| {
        for i in 0..25 {
            let bunny = cx.scene.create(Sprite::new(texture.clone()));
            cx.scene
                .set_position(bunny, [(i % 5 * 30) as f32, (i / 5 * 30) as f32])?;
            cx.scene.set_rotation(bunny, (app.random() * TAU) as f32)?;
            cx.scene.add_child(group, bunny)?;
        }
        let copy = cx
            .scene
            .textures
            .create_target(TextureDescriptor::new(300, 300))?;
        let sprite = cx.scene.create(Sprite::new(copy));
        cx.scene.set_position(sprite, [450., 60.])?;
        cx.scene.add_child(app.stage(), sprite)?;
        cx.scene.set_position(group, [100., 60.])?;
        let options = RenderOptions {
            target: RenderTarget::texture(copy),
            ..RenderOptions::default()
        };
        app.on_tick(cx, move |cx, _| {
            cx.render(group, &options)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
