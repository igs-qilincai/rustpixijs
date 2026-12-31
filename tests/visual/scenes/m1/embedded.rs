//! Pictures that upstream keeps in the source code of its scenes, as base64. They are read from there instead of copying
//! them.

use rpixi_core::interface::Texture;

use crate::engine::SceneError;
use crate::scene::SceneContext;

/// Loads the picture in the constant `name` of a scene.
pub async fn load(cx: &mut SceneContext, scene: &str, name: &str) -> Result<Texture, SceneError> {
    let path = format!("tests/visual/scenes/textures/{scene}.scene.ts");
    let source = cx.assets.load_upstream(&path).await?;
    let source = String::from_utf8_lossy(&source);
    let data = constant(&source, name).ok_or_else(|| SceneError::Asset {
        path,
        message: format!("there is no constant {name}"),
    })?;
    // Upstream says so for the JPEG file as well.
    cx.stage.load(format!("data:image/png;base64,{data}")).await
}

fn constant<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = source.split_once(&format!("const {name} = "))?;
    let quote = rest.chars().next()?;
    rest[quote.len_utf8()..].split(quote).next()
}
