// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics/svg (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::assets::{AssetData, UnresolvedAsset};
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::Texture;
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

/// A scene with the shapes of a file, as large as the picture.
macro_rules! file {
    ($id:literal, $name:literal) => {
        Scene::new($id, |cx| {
            Box::pin(async {
                let context = load(cx, $name).await?;
                let node = cx.stage.add(Graphics::from_context(context))?;
                cx.stage.scene().set_width(node, 128.0)?;
                cx.stage.scene().set_height(node, 128.0)?;
                Ok(())
            })
        })
    };
}

/// A scene with the shapes of the document in the source code of the same scene upstream.
macro_rules! text {
    ($id:literal, $size:expr) => {
        Scene::new($id, |cx| Box::pin(show_text(cx, $id, $size)))
    };
}

pub const FILL_RULE_COMPARISON: Scene = Scene::new("graphics-svg-fill-rule-comparison", |cx| {
    Box::pin(fill_rule_comparison(cx))
});
pub const EVENODD_BASIC: Scene = file!(
    "graphics-svg-fill-rule-evenodd-basic",
    "svg-fill-rule-evenodd-basic.svg"
);
pub const MULTIPLE_HOLES: Scene = file!(
    "graphics-svg-fill-rule-multiple-holes",
    "svg-fill-rule-multiple-holes.svg"
);
pub const NESTED_HOLES: Scene = file!(
    "graphics-svg-fill-rule-nested-holes",
    "svg-fill-rule-nested-holes.svg"
);
pub const NONZERO_BASIC: Scene = file!(
    "graphics-svg-fill-rule-nonzero-basic",
    "svg-fill-rule-nonzero-basic.svg"
);
pub const STAR_EVENODD: Scene = file!(
    "graphics-svg-fill-rule-star-evenodd",
    "svg-fill-rule-star-evenodd.svg"
);
pub const STAR_NONZERO: Scene = file!(
    "graphics-svg-fill-rule-star-nonzero",
    "svg-fill-rule-star-nonzero.svg"
);
pub const GRADIENT_BUG: Scene = text!("graphics-svg-gradient-bug", Some(128.0));
pub const GRADIENT: Scene = text!("graphics-svg-gradient", Some(118.0));
pub const GRAPHICS_CONTEXT: Scene = file!("graphics-svg-graphics-context", "logo.svg");
pub const POLYGON_POLYLINE: Scene = text!("graphics-svg-polygon-polyline", None);
pub const RADIAL_GRADIENT: Scene = text!("graphics-svg-radial-gradient", Some(118.0));
pub const TEXTURE: Scene = Scene::new("graphics-svg-texture", |cx| {
    Box::pin(async {
        let texture: Texture = cx.stage.load("logo.svg").await?;
        let sprite = cx.stage.add(Sprite::new(texture))?;
        cx.stage.scene().set_size(sprite, [128.0, 128.0])?;
        Ok(())
    })
});
pub const SVG: Scene = text!("graphics-svg", Some(128.0));

async fn load(cx: &mut SceneContext, name: &str) -> Result<GraphicsContext, SceneError> {
    let data = AssetData::new().with("parseAsGraphicsContext", true);
    cx.stage
        .load(UnresolvedAsset::from(name).with_data(data))
        .await
}

async fn show_text(cx: &mut SceneContext, id: &str, size: Option<f32>) -> Result<(), SceneError> {
    let path = format!("tests/visual/scenes/graphics/svg/{id}.scene.ts");
    let source = cx.assets.load_upstream(&path).await?;
    let source = String::from_utf8_lossy(&source);
    let mut literals = source.split('`').skip(1).step_by(2);
    let text = literals
        .find(|text| text.contains("<svg"))
        .ok_or_else(|| SceneError::Asset {
            path,
            message: "there is no SVG document".to_owned(),
        })?;
    let graphics = Graphics::new();
    graphics
        .svg(text)
        .map_err(|error| SceneError::Engine(error.to_string()))?;
    let node = cx.stage.add(graphics)?;
    if let Some(size) = size {
        cx.stage.scene().set_size(node, [size, size])?;
    }
    Ok(())
}

async fn fill_rule_comparison(cx: &mut SceneContext) -> Result<(), SceneError> {
    for (name, x, y) in [
        ("evenodd-basic", 10.0, 10.0),
        ("nonzero-basic", 90.0, 10.0),
        ("multiple-holes", 10.0, 90.0),
        ("nested-holes", 90.0, 90.0),
        ("star-evenodd", 10.0, 170.0),
        ("star-nonzero", 90.0, 170.0),
    ] {
        let context = load(cx, &format!("svg-fill-rule-{name}.svg")).await?;
        let node = cx.stage.add(Graphics::from_context(context))?;
        cx.stage.scene().set_scale(node, [0.4, 0.4])?;
        cx.stage.scene().set_position(node, [x, y])?;
    }
    Ok(())
}
