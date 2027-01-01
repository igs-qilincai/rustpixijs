//! M5: application layer, spritesheets and compressed textures.

use rpixi::assets::{AssetData, AssetError, Spritesheet, UnresolvedAsset};
use rpixi_core::interface::Texture;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

mod bitmap_text_orient_texture;
mod compressed;
mod sprite_asset_sheet;
mod sprite_asset_sheet_texture_options;
mod sprite_trim;
mod spritesheet_mutli;
mod svg_decimal_resolution;

pub const SCENES: &[Scene] = &[
    svg_decimal_resolution::SCENE,
    compressed::ASTC_RESOLUTION,
    compressed::ASTC,
    compressed::DDS,
    compressed::KTX_MIPMAP,
    compressed::KTX,
    compressed::RESTORE_CONTEXT,
    sprite_asset_sheet_texture_options::SCENE,
    sprite_asset_sheet::SCENE,
    sprite_trim::SCENE,
    spritesheet_mutli::SCENE,
    bitmap_text_orient_texture::SCENE,
];

const SHEET: &str = "/tests/utils/assets/spritesheet/spritesheet.json";

fn nearest(file: &str) -> UnresolvedAsset {
    let data = AssetData::new().with("textureOptions", serde_json::json!({"scaleMode":"nearest"}));
    UnresolvedAsset::new(file).with_data(data)
}

fn frame(sheet: &Spritesheet, name: &str) -> Result<Texture, SceneError> {
    Ok(sheet
        .texture(name)
        .cloned()
        .ok_or_else(|| AssetError::Missing(name.to_owned()))?)
}

fn cached(cx: &mut SceneContext, name: &str) -> Result<Texture, SceneError> {
    Ok(cx
        .stage
        .app
        .context()
        .app
        .assets
        .get::<Texture>(name)
        .ok_or_else(|| AssetError::Missing(name.to_owned()))?)
}
