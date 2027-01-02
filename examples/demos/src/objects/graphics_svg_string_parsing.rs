// Ported from PixiJS v8.24.0 examples/graphics_svg_string-parsing.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("graphics_svg_string-parsing", start).with_setup(Setup {
    background: "white",
    antialias: true,
    ..Setup::DEFAULT
});

const DIAGRAM: &str = r#"<svg width="450" height="400" xmlns="http://www.w3.org/2000/svg">
    <path stroke-width="4" stroke="red" d="M100 350 l150 -300"/>
    <path stroke-width="4" stroke="red" d="M250 50 l150 300"/>
    <path stroke-width="4" stroke="green" d="M175 200 l150 0"/>
    <path stroke-width="4" stroke="blue" fill="none" d="M100 350 q150 -300 300 0"/>
    <g fill="black" stroke="black" stroke-width="3">
        <circle r="4" cx="100" cy="350"/>
        <circle r="4" cx="250" cy="50"/>
        <circle r="4" cx="400" cy="350"/>
    </g>
</svg>"#;

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let drawing = Graphics::new();
    drawing.svg(DIAGRAM)?;
    let drawing = cx.scene.create(drawing);
    cx.scene.add_child(demo.stage(), drawing)?;
    Ok(())
}
