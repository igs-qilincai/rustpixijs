//! HTMLText with the fixed fonts of the text tests, drawn by all three backends.

use rpixi_text::font::FontDescriptor;
use rpixi_text::html_text::HtmlText;
use rpixi_text::style::{FillStyle, TextStyle};

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

// In the first ten pictures, compare the same letters before and after styling.
pub const SCENES: &[Scene] = &[
    Scene::new("m9-html-b", |cx| Box::pin(show(cx, "Bold<br><b>Bold</b>"))),
    Scene::new("m9-html-strong", |cx| {
        Box::pin(show(cx, "A9<br><strong>A9</strong>"))
    }),
    Scene::new("m9-html-i", |cx| Box::pin(show(cx, "Tilt<br><i>Tilt</i>"))),
    Scene::new("m9-html-em", |cx| {
        Box::pin(show(cx, "Rise<br><em>Rise</em>"))
    }),
    Scene::new("m9-html-u", |cx| Box::pin(show(cx, "Line<br><u>Line</u>"))),
    Scene::new("m9-html-s", |cx| Box::pin(show(cx, "Out<br><s>Out</s>"))),
    Scene::new("m9-html-span-color", |cx| {
        Box::pin(show(cx, r#"Sun<br><span style="color:#ffdb51">Sun</span>"#))
    }),
    Scene::new("m9-html-span-font-size", |cx| {
        Box::pin(show(cx, r#"Aa<br><span style="font-size:44px">Aa</span>"#))
    }),
    Scene::new("m9-html-span-font-family", |cx| {
        Box::pin(show(
            cx,
            r#"Rag<br><span style="font-family:'Rpixi Test Variable'">Rag</span>"#,
        ))
    }),
    Scene::new("m9-html-span-font-weight", |cx| {
        Box::pin(show(
            cx,
            r#"<span style="font-family:'Rpixi Test Variable'">Big<br><span style="font-weight:900">Big</span></span>"#,
        ))
    }),
    Scene::new("m9-html-br", |cx| Box::pin(show(cx, "Up<br>Down"))),
    Scene::new("m9-html-p", |cx| Box::pin(show(cx, "<p>One</p><p>Two</p>"))),
];

async fn show(cx: &mut SceneContext, markup: &str) -> Result<(), SceneError> {
    let files: [&[u8]; 2] = [
        include_bytes!("../../../../crates/rpixi-text/tests/fonts/RpixiTestSans.ttf"),
        include_bytes!("../../../../crates/rpixi-text/tests/fonts/RpixiTestVariable.ttf"),
    ];
    for file in files {
        cx.stage
            .app
            .context()
            .with_fonts(|fonts| fonts.add(file.to_vec(), &FontDescriptor::default()))
            .map_err(|error| SceneError::Engine(error.to_string()))?;
    }
    let style = TextStyle {
        font_family: vec!["Rpixi Test Sans".into()],
        font_size: 32.,
        fill: FillStyle::default(),
        ..TextStyle::default()
    };
    let root = cx.stage.root;
    let scene = cx.stage.scene();
    let node = scene.create_view(HtmlText::new(markup, style));
    scene.add_child(root, node)?;
    scene.set_position(node, [12., 13.])?;
    Ok(())
}
