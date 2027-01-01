// Ported from PixiJS v8.24.0 examples/text_bitmap_xml.ts.

use std::rc::Rc;

use rpixi::app::Context;
use rpixi::assets::BitmapFont;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::style::TextStyle;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_bitmap_xml", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let url = "https://pixijs.com/assets/bitmap-font/desyrel.xml";
    let font = cx.app.assets.load(url);
    let app = demo.clone();
    demo.wait_for(cx, font, move |cx, _: Rc<BitmapFont>| {
        let style = TextStyle {
            font_family: vec!["Desyrel".into()],
            font_size: 55.0,
            ..BitmapText::default_style()
        };
        let text = BitmapText::new("bitmap fonts are supported!\nWoo yay!", style);
        let text = cx.scene.create_view(text);
        cx.scene.set_position(text, [50.0, 200.0])?;
        cx.scene.add_child(app.stage(), text)?;
        Ok(())
    });
    Ok(())
}
