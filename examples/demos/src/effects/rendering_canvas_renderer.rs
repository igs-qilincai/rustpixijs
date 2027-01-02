// Ported from PixiJS v8.24.0 examples/rendering_canvas-renderer.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Backend, FillStyle, NodeKind};
use rpixi_core::math::Point;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("rendering_canvas-renderer", start).with_setup(Setup {
    background: "#2c3e50",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let scene = cx.scene.create(NodeKind::Container);
    let screen = demo.screen();
    cx.scene
        .set_position(scene, [screen.width / 2., screen.height / 2.])?;
    cx.scene.add_child(demo.stage(), scene)?;
    let mut shapes = Vec::new();
    for color in [0xe74c3c, 0x3498db, 0x2ecc71, 0xf39c12, 0x9b59b6] {
        let shape = Graphics::new();
        shape.round_rect(-40., -40., 80., 80., 12.).fill(color);
        let node = cx.scene.create(shape);
        let x = (shapes.len() as f32 - 2.) * 100.;
        cx.scene.set_position(node, [x, 0.])?;
        cx.scene.add_child(scene, node)?;
        shapes.push((node, x));
    }
    // The harness overrides PixiJS's canvas preference. The native picture
    // is compared with the WebGPU page, including this label.
    let name = match cx.app.renderer().info().backend {
        Backend::WebGl2 => "Renderer: webgl",
        _ => "Renderer: webgpu",
    };
    for (string, y, size, weight, color) in [
        ("Canvas Renderer", -100., 32., 700, 0xffffff),
        (name, 100., 18., 400, 0xbdc3c7),
    ] {
        let style = TextStyle {
            font_size: size,
            font_weight: weight,
            fill: FillStyle::new(color, 1.),
            ..TextStyle::default()
        };
        let label = cx
            .scene
            .create_view(Text::new(string, style).with_anchor(Point::splat(0.5)));
        cx.scene.set_position(label, [0., y])?;
        cx.scene.add_child(scene, label)?;
    }
    let mut time = 0.;
    demo.on_tick(cx, move |cx, tick| {
        time += tick.delta_time * 0.02;
        for (i, &(node, x)) in shapes.iter().enumerate() {
            let y = (time + i as f64 * 0.8).sin() * 40.;
            cx.scene.set_position(node, [x, y as f32])?;
            cx.scene.set_rotation(node, (time * 0.5) as f32)?;
        }
        Ok(())
    });
    Ok(())
}
