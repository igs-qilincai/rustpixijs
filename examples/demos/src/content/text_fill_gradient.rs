// Ported from PixiJS v8.24.0 examples/text_fill_gradient.ts.

use std::f32::consts::FRAC_PI_6;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi_core::color::Color;
use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, LineJoin, StrokeStyle,
};
use rpixi_core::math::Point;
use rpixi_text::style::{DropShadow, FontStyle, TextStyle};
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_fill_gradient", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let basic = Text::new("Basic text in pixi", TextStyle::default());

    let stop = |offset, color| {
        Color::new(color).map(|color| ColorStop {
            offset,
            color: color.to_array(),
        })
    };
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(0.0, 10.0),
    };
    let stops = vec![stop(0.0, 0xffffff)?, stop(0.5, 0x00ff99)?];
    let gradient = Rc::new(Gradient::new(kind, stops, GradientOptions::default()));
    let round = |color, width| {
        Some(StrokeStyle {
            join: LineJoin::Round,
            ..StrokeStyle::new(width, color)
        })
    };
    let rich = TextStyle {
        font_size: 36.0,
        font_style: FontStyle::Italic,
        font_weight: 700,
        fill: FillStyle::new(&gradient, 1.0),
        stroke: round("#4a1850", 5.0),
        drop_shadow: Some(DropShadow {
            blur: 4.0,
            angle: FRAC_PI_6,
            distance: 6.0,
            ..DropShadow::default()
        }),
        word_wrap: true,
        word_wrap_width: 440.0,
        ..TextStyle::default()
    };
    let rich = Text::new(
        "Rich text with a lot of options and across multiple lines",
        rich,
    );

    let skewed = TextStyle {
        drop_shadow: Some(DropShadow {
            alpha: 0.8,
            angle: 2.1,
            blur: 4.0,
            color: [0x11 as f32 / 255.0; 3],
            distance: 10.0,
        }),
        fill: FillStyle::new("#ffffff", 1.0),
        stroke: round("#004620", 12.0),
        font_size: 60.0,
        // `lighter` on a canvas.
        font_weight: 100,
        ..TextStyle::default()
    };
    let skewed = Text::new("SKEW IS COOL", skewed).with_anchor(Point::splat(0.5));

    let mut add = |text, position: [f32; 2]| {
        let text = cx.scene.create_view(text);
        cx.scene.set_position(text, position)?;
        cx.scene.add_child(demo.stage(), text).map(|()| text)
    };
    add(basic, [50.0, 100.0])?;
    add(rich, [50.0, 220.0])?;
    let skewed = add(skewed, [300.0, 480.0])?;
    cx.scene.set_skew(skewed, [0.65, -0.3])?;
    Ok(())
}
