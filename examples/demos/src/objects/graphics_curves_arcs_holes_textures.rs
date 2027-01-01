// Ported from PixiJS v8.24.0 examples/graphics_curves_arcs_holes_textures.ts.

use std::f32::consts::PI;

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{StrokeStyle, Texture};

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_curves_arcs_holes_textures", start).with_setup(Setup {
    antialias: true,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let url = "https://pixijs.com/assets/bg_rotate.jpg";
    let texture = cx.app.assets.load::<Texture>(url);
    let app = demo.clone();
    demo.wait_for(cx, texture, move |cx, texture| draw(cx, &app, &texture));
    Ok(())
}

fn draw(cx: &mut Context<'_>, demo: &DemoApp, texture: &Texture) -> DemoResult {
    let mut add = |position: [f32; 2], draw: &dyn Fn(&Graphics)| -> DemoResult {
        let graphics = Graphics::new();
        draw(&graphics);
        let node = cx.scene.create(graphics);
        cx.scene.set_position(node, position)?;
        cx.scene.add_child(demo.stage(), node)?;
        Ok(())
    };
    let white = StrokeStyle::new(2.0, 0xffffff);

    // Curves, and the points that they follow.
    add([50.0, 50.0], &|g| {
        g.move_to(0.0, 0.0)
            .line_to(100.0, 200.0)
            .line_to(200.0, 200.0)
            .line_to(240.0, 100.0)
            .stroke(&white);
    })?;
    add([50.0, 50.0], &|g| {
        g.bezier_curve_to(100.0, 200.0, 200.0, 200.0, 240.0, 100.0, None)
            .stroke(StrokeStyle::new(5.0, 0xaa0000));
    })?;
    add([320.0, 150.0], &|g| {
        g.move_to(0.0, 0.0)
            .line_to(0.0, -100.0)
            .line_to(150.0, 150.0)
            .line_to(240.0, 100.0)
            .stroke(&white);
    })?;
    add([320.0, 150.0], &|g| {
        g.bezier_curve_to(0.0, -100.0, 150.0, 150.0, 240.0, 100.0, None)
            .stroke(StrokeStyle::new(10.0, texture));
    })?;

    add([0.0, 0.0], &|g| {
        g.arc(600.0, 100.0, 50.0, PI, 2.0 * PI, false)
            .stroke(StrokeStyle::new(5.0, 0xaa00bb));
    })?;
    add([0.0, 0.0], &|g| {
        g.arc(650.0, 270.0, 60.0, 2.0 * PI, 3.0 * PI / 2.0, false)
            .stroke(StrokeStyle::new(6.0, 0x3333dd));
    })?;
    add([0.0, 0.0], &|g| {
        g.arc(650.0, 420.0, 60.0, 2.0 * PI, 2.5 * PI / 2.0, false)
            .stroke(StrokeStyle::new(20.0, texture));
    })?;

    add([0.0, 0.0], &|g| {
        g.rect(350.0, 350.0, 150.0, 150.0).fill(0x00ff00);
        for center in [375.0, 425.0, 475.0] {
            g.circle(center, center, 25.0);
        }
        g.cut();
    })?;
    add([0.0, 0.0], &|g| {
        g.rect(80.0, 350.0, 150.0, 150.0)
            .fill(0xff0000)
            .stroke(StrokeStyle::new(20.0, texture));
    })
}
