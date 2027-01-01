// Ported from PixiJS v8.24.0 examples/text_tagged-text.ts.

use rpixi::app::Context;
use rpixi_core::interface::FillStyle;
use rpixi_text::style::{FontStyle, TagStyle, TextStyle};
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_tagged-text", start).with_setup(Setup {
    background: "#1a1a2e",
    antialias: true,
    ..Setup::DEFAULT
});

const TEXT: &str = "<bold>PixiJS v8.16</bold> ships with <highlight>tagged text</highlight>, letting you apply \
                    <italic>per-word styling</italic> using simple <bold><highlight>inline tags</highlight></bold>.";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let filled = |color| TagStyle {
        fill: Some(FillStyle::new(color, 1.0)),
        ..TagStyle::default()
    };
    let bold = TagStyle {
        font_weight: Some(700),
        ..filled("white")
    };
    let highlight = TagStyle {
        font_size: Some(30.0),
        ..filled("#00d4ff")
    };
    let italic = TagStyle {
        font_style: Some(FontStyle::Italic),
        ..filled("#ffd700")
    };
    let tags = [("bold", bold), ("highlight", highlight), ("italic", italic)];
    let style = TextStyle {
        font_size: 28.0,
        fill: FillStyle::new("#e0e0e0", 1.0),
        word_wrap: true,
        word_wrap_width: screen.width - 80.0,
        line_height: 42.0,
        tag_styles: Some(tags.map(|(name, style)| (name.to_owned(), style)).into()),
        ..TextStyle::default()
    };
    let text = cx.scene.create_view(Text::new(TEXT, style));
    let top = (screen.height - cx.scene.height(text)?) / 2.0;
    cx.scene.set_position(text, [40.0, top])?;
    cx.scene.add_child(demo.stage(), text)?;
    Ok(())
}
