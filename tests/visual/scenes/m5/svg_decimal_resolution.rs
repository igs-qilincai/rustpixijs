// Ported from PixiJS v8.24.0 tests/visual/scenes/assets/svg-decimal-resolution.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::assets::{AssetData, UnresolvedAsset};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{StrokeStyle, Texture};
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("svg-decimal-resolution", |cx| Box::pin(circles(cx)));

async fn circles(cx: &mut SceneContext) -> Result<(), SceneError> {
    let positions = [50.0, 200.0];
    for x in positions {
        let background = Graphics::new();
        background.rect(x - 2.0, 98.0, 84.0, 84.0).fill(0x444444);
        cx.stage.add(background)?;
    }
    for (x, resolution) in positions.into_iter().zip([1.0_f64, 1.0125]) {
        let url = format!(
            r#"data:image/svg+xml;utf8,<svg id="circle{x}" xmlns="http://www.w3.org/2000/svg" width="80" height="80"><circle cx="40" cy="40" r="39" fill="%23ffffff" stroke="%23ff0000" stroke-width="2"/></svg>"#,
        );
        let asset = UnresolvedAsset::new(url)
            .with_alias(format!("circle-{resolution}"))
            .with_data(AssetData::new().with("resolution", resolution));
        let texture: Texture = cx.stage.load(asset).await?;
        // At x = 200 the second circle is outside the 128 px reference image.
        let source = cx
            .stage
            .scene()
            .textures
            .get(texture.source())
            .ok_or_else(|| SceneError::Engine("missing SVG texture".to_owned()))?;
        let desc = source.descriptor();
        let side = (80.0 * resolution).ceil() as u32;
        if (desc.width, desc.height, desc.resolution) != (side, side, resolution as f32) {
            return Err(SceneError::Engine(format!(
                "wrong SVG size at resolution {resolution}: {desc:?}"
            )));
        }
        let circle = cx.stage.add(Sprite::new(texture))?;
        cx.stage.scene().set_position(circle, [x, 100.0])?;
    }
    for x in positions {
        let label = Graphics::new();
        label
            .rect(x, 50.0, 100.0, 25.0)
            .fill(0x333333)
            .stroke(StrokeStyle::new(1.0, 0xffffff));
        cx.stage.add(label)?;
    }
    Ok(())
}
