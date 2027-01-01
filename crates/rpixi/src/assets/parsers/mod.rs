//! The kinds of assets that rpixi can load.

use std::rc::Rc;

use super::url::{has_extension, is_data_url_of};
use super::{Asset, AssetError, LoadContext, LoaderParser, LocalFuture, ResolvedAsset};

#[cfg(feature = "bitmap-text")]
mod bitmap_font;
mod compressed;
#[cfg(feature = "text")]
mod font;
mod spritesheet;
mod svg;
mod texture;

#[cfg(feature = "bitmap-text")]
pub use bitmap_font::{BitmapFont, BitmapFontChar};
#[cfg(feature = "bitmap-text")]
pub(super) use bitmap_font::{CacheBitmapFont, LoadBitmapFont};
pub(super) use compressed::{LoadCompressed, ResolveCompressed};
#[cfg(feature = "text")]
pub(super) use font::LoadFont;
#[cfg(feature = "text")]
pub use font::{FontAsset, font_family_name};
pub(super) use spritesheet::{CacheSpritesheet, LoadSpritesheet};
pub use spritesheet::{
    Frame, FrameAnchor, FrameBorders, FrameRect, FrameSize, FrameTrim, Spritesheet,
    SpritesheetData, SpritesheetMeta, SpritesheetScale,
};
pub(super) use svg::LoadSvg;
pub(super) use texture::LoadTexture;
pub use texture::TextureOptions;

// Ported from PixiJS v8.24.0 src/assets/loader/parsers/loadJson.ts and loadTxt.ts

pub(super) struct LoadJson;

impl LoaderParser for LoadJson {
    fn id(&self) -> &str {
        "json"
    }

    fn name(&self) -> &str {
        "loadJson"
    }

    fn priority(&self) -> i32 {
        0
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        is_data_url_of(url, &["application/json"]) || has_extension(url, &[".json"])
    }

    fn load(
        &self,
        url: &str,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let bytes = ctx.fetch(url);
        Box::pin(async move {
            let bytes = bytes.await?;
            let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            // Also refuses values that are nested so deeply that reading them would overflow the stack.
            let json = serde_json::from_slice(text)
                .map_err(|error| AssetError::invalid("JSON file", error))?;
            Ok(Asset::Json(Rc::new(json)))
        })
    }
}

pub(super) struct LoadText;

impl LoaderParser for LoadText {
    fn id(&self) -> &str {
        "text"
    }

    fn name(&self) -> &str {
        "loadTxt"
    }

    fn priority(&self) -> i32 {
        0
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        is_data_url_of(url, &["text/plain"]) || has_extension(url, &[".txt"])
    }

    fn load(
        &self,
        url: &str,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, url) = (ctx.clone(), url.to_owned());
        Box::pin(async move { Ok(Asset::Text(ctx.fetch_text(&url).await?.into())) })
    }
}
