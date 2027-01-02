// Ported from PixiJS v8.24.0 examples/text_bitmap_web-font_loading.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::assets::LoadOptions;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_bitmap_web-font_loading", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const FONTS: [(&str, &str, &str); 4] = [
    ("ChaChicle", "ttf", "ChaChicle.ttf"),
    ("Lineal", "otf", "Lineal.otf"),
    ("Dotrice Regular", "woff", "Dotrice-Regular.woff"),
    ("Crosterian", "woff2", "Crosterian.woff2"),
];

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let assets = &cx.app.assets;
    if !assets.is_added("ChaChicle") {
        let files = FONTS.map(|(family, _, name)| {
            (
                family,
                format!("https://pixijs.com/assets/webfont-loader/{name}"),
            )
        });
        assets.add_bundle("fonts", files);
    }
    let loading = assets.load_bundle("fonts", LoadOptions::default());
    demo.wait_for(cx, loading, move |cx, _| {
        for (i, (family, extension, _)) in FONTS.into_iter().enumerate() {
            let style = TextStyle {
                font_family: vec![family.into()],
                font_size: 50.,
                ..TextStyle::default()
            };
            let text = Text::new(format!("{family}.{extension}"), style);
            let node = cx.scene.create_view(text);
            cx.scene.set_position(node, [0., 150. * i as f32])?;
            cx.scene.add_child(cx.app.stage(), node)?;
        }
        Ok(())
    });
    Ok(())
}
