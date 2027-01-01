// Ported from PixiJS v8.24.0 examples/text_texture-style_scale-mode.ts.

use std::rc::Rc;

use rpixi::app::Context;
use rpixi::assets::FontAsset;
use rpixi_core::interface::{FillStyle, SamplerStyle, ScaleMode, WrapMode};
use rpixi_core::math::Point;
use rpixi_text::bitmap_library::BitmapFontInstallOptions;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::style::{TextAlign, TextStyle};
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_texture-style_scale-mode", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let url = "https://pixijs.com/assets/webfont-loader/PixelifySans.ttf";
    let font = cx.app.assets.load(url);
    let app = demo.clone();
    demo.wait_for(cx, font, move |cx, _: Rc<FontAsset>| {
        let sampled = |mode| SamplerStyle::new(WrapMode::ClampToEdge, mode);
        let mut options = BitmapFontInstallOptions::new("Custom", styled("PixelifySans", 140.0));
        options.drawing.resolution = 2.0;
        options.texture_style = sampled(ScaleMode::Nearest);
        cx.install_bitmap_font(&options)?;

        let centered = |family| TextStyle {
            align: TextAlign::Center,
            ..styled(family, 70.0)
        };
        let middle = Point::splat(0.5);
        let nearest = BitmapText::new("Nearest", centered("Custom")).with_anchor(middle);
        let mut linear = Text::new("Linear", centered("PixelifySans")).with_anchor(middle);
        linear.set_texture_style(sampled(ScaleMode::Linear));
        let texts = [cx.scene.create_view(nearest), cx.scene.create_view(linear)];
        let screen = app.screen();
        for (text, offset) in texts.into_iter().zip([-75.0, 75.0]) {
            cx.scene.set_scale(text, Point::splat(2.0))?;
            cx.scene
                .set_position(text, [screen.width / 2.0, screen.height / 2.0 + offset])?;
            cx.scene.add_child(app.stage(), text)?;
        }
        Ok(())
    });
    Ok(())
}

fn styled(family: &str, font_size: f32) -> TextStyle {
    TextStyle {
        font_family: vec![family.into()],
        font_size,
        fill: FillStyle::new("white", 1.0),
        ..TextStyle::default()
    }
}
