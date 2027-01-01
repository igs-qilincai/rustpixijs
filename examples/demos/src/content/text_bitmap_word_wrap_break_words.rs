// Ported from PixiJS v8.24.0 examples/text_bitmap_word-wrap_break-words.ts.

use std::rc::Rc;

use rpixi::app::Context;
use rpixi::assets::BitmapFont;
use rpixi_core::math::Point;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::style::TextStyle;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_bitmap_word-wrap_break-words", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const TEXT: &str =
    "This_Is_A_Really_Long_Word_That_Would_Normally_Overflow_But_With_BreakWords_It_Wraps!";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let url = "https://pixijs.com/assets/bitmap-font/desyrel.xml";
    let font = cx.app.assets.load(url);
    let app = demo.clone();
    demo.wait_for(cx, font, move |cx, _: Rc<BitmapFont>| {
        let screen = app.screen();
        let style = TextStyle {
            font_family: vec!["Desyrel".into()],
            font_size: 50.0,
            letter_spacing: 10.0,
            word_wrap: true,
            word_wrap_width: screen.width - 100.0,
            break_words: true,
            ..BitmapText::default_style()
        };
        let text = BitmapText::new(TEXT, style).with_anchor(Point::splat(0.5));
        let text = cx.scene.create_view(text);
        cx.scene
            .set_position(text, [screen.width / 2.0, screen.height / 2.0])?;
        cx.scene.add_child(app.stage(), text)?;
        Ok(())
    });
    Ok(())
}
