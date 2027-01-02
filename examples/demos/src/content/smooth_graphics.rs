// Ported from PixiJS v8.24.0 src/scene/__docs__/examples/smoothGraphics.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::FRAC_PI_3;
use std::f64::consts::TAU;

use rpixi::app::Context;
use rpixi_core::graphics::{Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::{FillStyle, NodeId, StrokeStyle};
use rpixi_core::math::Point;
use rpixi_core::scene::Scene;
use rpixi_core::shapes::Rectangle;
use rpixi_text::style::{DropShadow, TextStyle};
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup, report};

pub const DEMO: Demo = Demo::new("smoothGraphics", start).with_setup(Setup {
    background_alpha: 0.,
    ..Setup::DEFAULT
});

fn dial() -> GraphicsContext {
    let g = GraphicsContext::new();
    for i in 0..60 {
        let angle = f64::from(i) / 60. * TAU;
        let point = |radius: f64| [(radius * angle.cos()) as f32, (radius * angle.sin()) as f32];
        let [x, y] = point(if i % 5 == 0 { 150. } else { 162. });
        let [u, v] = point(172.);
        g.move_to(x, y).line_to(u, v);
    }
    g.stroke(StrokeStyle::new(1., FillStyle::new(0xb1e8ff, 0.8)));
    g.circle(0., 0., 182.)
        .stroke(StrokeStyle::new(2., 0xb1e8ff));
    g.save();
    for _ in 0..3 {
        g.rotate(FRAC_PI_3)
            .ellipse(0., 0., 138., 46.)
            .stroke(StrokeStyle::new(1., FillStyle::new(0xffd166, 0.9)));
    }
    g.restore();
    g.star(0., 0., 5, 96., 44., 0.)
        .fill(0xff5ea8)
        .stroke(StrokeStyle::new(3., 0xffffff));
    g.circle(0., 0., 18.).fill(0xffd166);
    g
}

fn card() -> SmoothGraphics {
    let g = SmoothGraphics::new();
    g.round_rect(60., 60., 1160., 600., 24.)
        .fill(FillStyle::new(0x09111a, 0.82))
        .stroke(StrokeStyle::new(2., FillStyle::new(0x4fe6ff, 0.2)))
        .move_to(640., 150.)
        .line_to(640., 560.)
        .stroke(StrokeStyle::new(2., FillStyle::new(0x334455, 0.6)))
        .round_rect(552., 590., 176., 32., 16.)
        .fill(0x141d2b)
        .stroke(StrokeStyle::new(1.5, FillStyle::new(0xffd166, 0.45)));
    g
}

fn labels(scene: &mut Scene, stage: NodeId) -> DemoResult {
    for (text, x, color, title) in [
        ("new Graphics()", 350., 0xffb9c8, true),
        ("new SmoothGraphics()", 930., 0xb1e8ff, true),
        ("stair-stepped edges without MSAA", 350., 0xffcbd4, false),
        ("edges anti-aliased in the shader", 930., 0xc2f0ff, false),
        ("antialias: false", 640., 0xffd166, false),
    ] {
        let style = TextStyle {
            font_family: vec!["Sono".into(), "monospace".into()],
            font_size: if title { 22. } else { 15. },
            font_weight: if title { 700 } else { 400 },
            fill: FillStyle::new(color, 1.),
            drop_shadow: Some(DropShadow {
                alpha: 0.45,
                blur: 4.,
                distance: 2.,
                ..DropShadow::default()
            }),
            ..TextStyle::default()
        };
        let label = scene.create_view(Text::new(text, style).with_anchor(Point::splat(0.5)));
        scene.set_position(label, [x, if title { 112. } else { 606. }])?;
        scene.add_child(stage, label)?;
    }
    Ok(())
}

fn layout(scene: &mut Scene, stage: NodeId, screen: Rectangle) -> DemoResult {
    let (width, height) = (screen.width, screen.height);
    let scale = (width / 1280.).min(height / 720.);
    scene.set_scale(stage, Point::splat(scale))?;
    scene.set_position(
        stage,
        [(width - 1280. * scale) * 0.5, (height - 720. * scale) * 0.5],
    )?;
    Ok(())
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    #[cfg(target_arch = "wasm32")]
    demo.document()?
        .body()
        .ok_or("missing page body")?
        .style()
        .set_property(
            "background",
            "radial-gradient(ellipse at center, #2a3a50, #131a26 55%, #060a10)",
        )
        .map_err(|e| format!("setting the page background: {e:?}"))?;
    let stage = demo.stage();
    let background = cx.scene.create_view(card());
    cx.scene.add_child(stage, background)?;
    let dials = [
        cx.scene.create(Graphics::from_context(dial())),
        cx.scene.create_view(SmoothGraphics::from_context(dial())),
    ];
    for (node, x) in dials.into_iter().zip([350., 930.]) {
        cx.scene.set_position(node, [x, 360.])?;
        cx.scene.add_child(stage, node)?;
    }
    labels(cx.scene, stage)?;
    layout(cx.scene, stage, demo.screen())?;
    cx.app
        .on_resize(move |cx| report(layout(cx.scene, stage, cx.app.screen())));
    let mut elapsed = 0.;
    demo.on_tick(cx, move |cx, tick| {
        elapsed += tick.delta_ms / 1000.;
        let scale = 1. + (elapsed * 0.8).sin() * 0.12;
        for dial in dials {
            cx.scene.set_rotation(dial, (elapsed * 0.15) as f32)?;
            cx.scene.set_scale(dial, Point::splat(scale as f32))?;
        }
        Ok(())
    });
    Ok(())
}
