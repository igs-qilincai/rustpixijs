// Ported from PixiJS v8.24.0 examples/nine-slice-sprite_basic.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::{FillStyle, Texture, TextureBorders};
use rpixi_core::math::Point;
use rpixi_core::objects::NineSliceSprite;
use rpixi_text::style::{TextAlign, TextStyle};
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("nine-slice-sprite_basic", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

pub(super) const IMAGE: &str = "https://pixijs.com/assets/nine-slice/panel-031.png";

pub(super) fn panel(texture: Texture, width: f32, height: f32) -> NineSliceSprite {
    let mut panel = NineSliceSprite::new(texture, width, height);
    panel.anchor = Point::splat(0.5);
    panel.borders = TextureBorders {
        left: 30.0,
        right: 30.0,
        top: 30.0,
        bottom: 30.0,
    };
    panel
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let image = cx.app.assets.load(IMAGE);
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture| {
        let screen = app.screen();
        let node = cx.scene.create_view(panel(texture, 500.0, 300.0));
        cx.scene.set_position(node, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.add_child(app.stage(), node)?;
        let mut counter = 0.0f64;
        app.on_tick(cx, move |cx, _| {
            counter += 1.0;
            let (sine, cosine) = (counter / 20.0).sin_cos();
            let sprite = cx.scene.view_mut::<NineSliceSprite>(node).ok_or("missing panel")?;
            sprite.set_size((500.0 + sine * 100.0) as f32, (300.0 + cosine * 50.0) as f32);
            Ok(())
        });
        let style = TextStyle {
            font_size: 24.0,
            fill: FillStyle::new("#ffffff", 1.0),
            align: TextAlign::Center,
            word_wrap: true,
            word_wrap_width: screen.width - 300.0,
            ..TextStyle::default()
        };
        let caption = Text::new(
            "As you resize the NineSliceSprite, the edges and corners will remain intact, while the center stretches.",
            style,
        ).with_anchor(Point::splat(0.5));
        let text = cx.scene.create_view(caption);
        cx.scene.set_position(text, [screen.width * 0.5, screen.height - 50.0])?;
        cx.scene.add_child(app.stage(), text)?;
        Ok(())
    });
    Ok(())
}
