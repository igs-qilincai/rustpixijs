// Ported from PixiJS v8.24.0 examples/text_web-font_google.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::FillStyle;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_web-font_google", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    // The player loads the pinned Snippet file before starting this demo.
    let style = TextStyle {
        font_family: vec!["Snippet".into()],
        font_size: 50.,
        fill: FillStyle::new("white", 1.),
        ..TextStyle::default()
    };
    let sample = Text::new("PixiJS text using the\ncustom \"Snippet\" Webfont", style);
    let node = cx.scene.create_view(sample);
    cx.scene.set_position(node, [50., 200.])?;
    cx.scene.add_child(demo.stage(), node)?;
    Ok(())
}
