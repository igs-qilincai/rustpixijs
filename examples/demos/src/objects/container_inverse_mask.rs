// Ported from PixiJS v8.24.0 examples/container_inverse-mask.ts.

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::Mask;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("container_inverse-mask", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let (stage, screen) = (demo.stage(), demo.screen());
    let square = Graphics::new();
    square.rect(0.0, 0.0, 400.0, 400.0).fill("red");
    let star = Graphics::new();
    star.star(160.0, 160.0, 5, 100.0, 0.0, 0.0).fill("yellow");
    let (square, star) = (cx.scene.create(square), cx.scene.create(star));
    cx.scene.set_width(star, 240.0)?;
    cx.scene.set_height(star, 240.0)?;
    let mask = Mask {
        inverse: true,
        ..Mask::new(star)
    };
    cx.scene.set_mask(square, Some(mask))?;
    cx.scene.add_child(stage, square)?;
    cx.scene.add_child(stage, star)?;
    let corner = [screen.width, screen.height].map(|length| length / 2.0 - 200.0);
    cx.scene.set_position(stage, corner)?;
    Ok(())
}
