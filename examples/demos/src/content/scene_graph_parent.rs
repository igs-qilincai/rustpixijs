// Ported from PixiJS v8.24.0 src/__docs__/examples/scene-graph-parent.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("scene-graph-parent", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let root = cx.scene.create(NodeKind::Container);
    let screen = demo.screen();
    cx.scene
        .set_position(root, [screen.width * 0.5, screen.height * 0.5])?;
    cx.scene.add_child(demo.stage(), root)?;
    let image = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture| {
        let mut parent = root;
        let mut wrappers = Vec::with_capacity(3);
        for _ in 0..3 {
            let wrapper = cx.scene.create(NodeKind::Container);
            let mut sprite = Sprite::new(texture.clone());
            sprite.set_anchor(Point::splat(0.5));
            let child = cx.scene.create(sprite);
            cx.scene.add_child(wrapper, child)?;
            cx.scene.add_child(parent, wrapper)?;
            wrappers.push(wrapper);
            parent = wrapper;
        }
        let mut elapsed = 0.;
        app.on_tick(cx, move |cx, tick| {
            elapsed += tick.delta_time / 60.;
            let amount = elapsed.sin();
            for &node in &wrappers {
                cx.scene
                    .set_scale(node, Point::splat((1. + 0.25 * amount) as f32))?;
                cx.scene.set_alpha(node, (0.75 + 0.25 * amount) as f32)?;
                cx.scene.set_angle(node, (40. * amount) as f32)?;
                cx.scene.set_position(node, [(75. * amount) as f32, 0.])?;
            }
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
