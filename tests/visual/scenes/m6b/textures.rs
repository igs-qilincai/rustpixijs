// Ported from PixiJS v8.24.0 tests/visual/scenes/mesh/mesh-textures.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::MeshRope;
use rpixi_core::interface::{FillStyle, Texture};
use rpixi_core::math::Point;
use rpixi_render::GenerateTextureOptions;
use rpixi_text::font::FontDescriptor;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use super::{Scene, SceneContext, SceneError, add};

pub const TEXTURES: Scene = Scene::new("mesh-textures", |cx| Box::pin(ropes(cx)));

fn failed(error: impl std::fmt::Display) -> SceneError {
    SceneError::Engine(error.to_string())
}

fn text(cx: &mut SceneContext, message: &str, weight: u16) -> Result<Texture, SceneError> {
    let style = TextStyle {
        font_family: vec!["Rpixi Test Sans".into()],
        font_weight: weight,
        font_size: 50.,
        fill: FillStyle::default(),
        ..TextStyle::default()
    };
    let mut context = cx.stage.app.context();
    let text = context.scene.create_view(Text::new(message, style));
    let region = context
        .scene
        .local_bounds(text)
        .map_err(failed)?
        .rectangle();
    let options = GenerateTextureOptions::new(region);
    let texture = context.generate_texture(text, &options)?;
    context.scene.destroy(text)?;
    Ok(texture.into())
}

fn circle(radius: f64) -> Vec<Point> {
    (0..300)
        .map(|i| {
            let angle = f64::from(i) / 300. * std::f64::consts::TAU;
            Point::new((angle.cos() * radius) as f32, (angle.sin() * radius) as f32)
        })
        .collect()
}

async fn ropes(cx: &mut SceneContext) -> Result<(), SceneError> {
    // This scene uses a reference picture of our own, like the text scenes of M4.
    let file = include_bytes!("../../../../crates/rpixi-text/tests/fonts/RpixiTestSans.ttf");
    cx.stage
        .app
        .context()
        .with_fonts(|fonts| fonts.add(file.to_vec(), &FontDescriptor::default()))
        .map_err(failed)?;
    let small = text(cx, "Hello World", 100)?;
    let large = text(cx, "HELLO WORLD, HOW ARE YOU TODAY?", 400)?;
    for (radius, texture) in [(250., large), (200., small)] {
        let rope =
            MeshRope::new(texture, &cx.stage.scene().textures, circle(radius)).map_err(failed)?;
        let node = add(cx, rope)?;
        cx.stage.scene().set_position(node, [64., 64.])?;
        cx.stage.scene().set_scale(node, [0.2, 0.2])?;
    }
    Ok(())
}
