// Ported from PixiJS v8.24.0 examples/rendering_render-group.ts.

use std::collections::HashMap;

use rpixi::app::Context;
use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("rendering_render-group", start).with_setup(Setup {
    background: "brown",
    ..Setup::DEFAULT
});

const WORLD_SIZE: f64 = 5000.0;

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let tree = cx.app.assets.load("https://pixijs.com/assets/tree.png");
    let app = demo.clone();
    demo.wait_for(cx, tree, move |cx, tree| plant(cx, &app, &tree));
    Ok(())
}

fn plant(cx: &mut Context<'_>, demo: &DemoApp, texture: &Texture) -> DemoResult {
    let scene = &mut *cx.scene;
    let world = scene.create(NodeKind::Container);
    // Moving it only changes a uniform.
    scene.set_render_group(world, true)?;
    let mut heights = HashMap::new();
    for _ in 0..100_000 {
        let y = demo.random() * WORLD_SIZE;
        let x = demo.random() * WORLD_SIZE;
        let mut tree = Sprite::new(texture.clone());
        tree.set_anchor(Point::splat(0.5));
        let tree = scene.create(tree);
        scene.set_position(tree, [x as f32, y as f32])?;
        scene.set_scale(tree, [0.25; 2])?;
        scene.add_child(world, tree)?;
        heights.insert(tree, y);
    }
    // Not the positions in the scene: a hundred trees only differ in `f64` from the next one.
    scene.sort_children_by_key(world, |_, tree| heights[&tree])?;
    scene.add_child(demo.stage(), world)?;

    let mouse = std::rc::Rc::new(std::cell::Cell::new(Point::ZERO));
    let position = std::rc::Rc::clone(&mouse);
    demo.on_mouse_move(move |_, place| {
        mouse.set(place);
        Ok(())
    });
    let screen = demo.screen();
    let (width, height) = (f64::from(screen.width), f64::from(screen.height));
    let (mut x, mut y) = (0.0, 0.0);
    demo.on_tick(cx, move |cx, _| {
        let mouse = position.get();
        let target_x = f64::from(mouse.x) / width * (WORLD_SIZE - width);
        let target_y = f64::from(mouse.y) / height * (WORLD_SIZE - height);
        x += (-target_x - x) * 0.1;
        y += (-target_y - y) * 0.1;
        cx.scene.set_position(world, [x as f32, y as f32])?;
        Ok(())
    });
    Ok(())
}
