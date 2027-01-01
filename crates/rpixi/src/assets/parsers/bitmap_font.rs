// Ported from PixiJS v8.24.0 src/scene/text-bitmap/asset/loadBitmapFont.ts and src/scene/text-bitmap/BitmapFont.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;
use std::rc::Rc;

use indexmap::IndexMap;
use rpixi_core::interface::{AlphaMode, ScaleMode, Texture, TextureFrame};
use rpixi_core::shapes::Rectangle;
use rpixi_text::bitmap_font::{BitmapChar, BitmapFontData};
use rpixi_text::bitmap_library::BitmapFontId;

use crate::assets::cache::CacheParser;
use crate::assets::url::{copy_search_params, has_extension};
use crate::assets::{
    Asset, AssetData, AssetError, AssetStores, FromAsset, LoadContext, LoadOptions, LoaderParser,
    LocalFuture, ResolvedAsset, TextureOptions, path,
};

/// A character of a [`BitmapFont`] with its image.
#[derive(Clone, Debug)]
pub struct BitmapFontChar {
    /// Position, advance and kerning.
    pub data: BitmapChar,
    pub texture: Texture,
}

/// A font whose characters are images.
#[derive(Debug)]
pub struct BitmapFont {
    /// Sizes and names from the file. The characters are in [`BitmapFont::chars`].
    pub data: BitmapFontData,
    /// The images with the characters.
    pub pages: Vec<Texture>,
    /// By the text that they stand for.
    pub chars: HashMap<String, BitmapFontChar>,
    pub url: String,
    /// What the font is for texts, if they can use it.
    pub id: Option<BitmapFontId>,
}

impl BitmapFont {
    /// Connects a font file with its images, which are in the order of `BitmapFontData::pages`. Characters
    /// without an image are left out.
    pub fn new(mut data: BitmapFontData, pages: Vec<Texture>, stores: &AssetStores<'_>) -> Self {
        let chars = std::mem::take(&mut data.chars)
            .into_iter()
            .filter_map(|(text, data)| {
                let page = pages.get(data.page)?;
                let rotate = page.frame().rotate;
                let frame = Rectangle::new(data.x, data.y, data.width, data.height);
                let page_frame = stores.textures.layout(page)?.frame;
                let frame = TextureFrame {
                    frame: Some(rotate.transform_rect_coords(&frame, &page_frame)),
                    orig: Some(Rectangle::new(0.0, 0.0, data.width, data.height)),
                    trim: None,
                    rotate,
                };
                let texture = Texture::new(page.source(), frame);
                Some((text, BitmapFontChar { data, texture }))
            })
            .collect();
        Self {
            data,
            pages,
            chars,
            url: String::new(),
            id: None,
        }
    }
}

pub(in crate::assets) struct LoadBitmapFont;

impl LoaderParser for LoadBitmapFont {
    fn id(&self) -> &str {
        "bitmap-font"
    }

    fn name(&self) -> &str {
        "loadBitmapFont"
    }

    fn priority(&self) -> i32 {
        1
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        has_extension(url, &[".xml", ".fnt"])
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

    fn test_parse(&self, asset: &Asset, _: &ResolvedAsset) -> bool {
        // Text files can begin with "info", too.
        matches!(
            asset,
            Asset::Text(text) if BitmapFontData::is_bitmap_font(text) && text.contains("face=")
        )
    }

    fn parse(
        &self,
        asset: Asset,
        resolved: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, resolved) = (ctx.clone(), resolved.clone());
        Box::pin(async move {
            let Asset::Text(text) = asset else {
                return Ok(asset);
            };
            let data = BitmapFontData::parse(&text)
                .map_err(|error| AssetError::invalid("bitmap font", error))?;
            let options = if data.distance_field.is_some() {
                TextureOptions {
                    generate_mipmaps: Some(false),
                    ..TextureOptions::default()
                        .with_scale_mode(ScaleMode::Linear)
                        .with_alpha_mode(AlphaMode::PremultiplyOnUpload)
                        .with_resolution(1.0)
                }
                .into()
            } else {
                AssetData::new()
            };
            let src = resolved.src.clone();
            let directory = path::dirname(&src);
            let urls: Vec<_> = data
                .pages
                .iter()
                .map(|page| copy_search_params(path::join(&[&directory, &page.file]), &src))
                .collect();
            let assets = urls
                .iter()
                .map(|url| ResolvedAsset::new(url, options.clone()))
                .collect();
            let loaded = ctx.load_all(assets, LoadOptions::default()).await?;
            let pages = urls
                .iter()
                .map(|url| Texture::convert(url, loaded.get(url).and_then(Option::as_ref)))
                .collect::<Result<Vec<Texture>, AssetError>>()?;
            let font = ctx.commit(move |stores| {
                let id = stores.bitmap_fonts.as_deref_mut().map(|library| {
                    // Texts find it under the names of the asset as well.
                    let names = resolved.alias.iter().chain([&data.font_family, &src]);
                    let names = names.filter(|name| !name.is_empty()).cloned();
                    library.add(names, &data, pages.clone(), stores.textures)
                });
                let font = BitmapFont::new(data, pages, stores);
                let url = src;
                Ok(Rc::new(BitmapFont { url, id, ..font }))
            });
            Ok(Asset::BitmapFont(font.await?))
        })
    }

    fn unload(
        &self,
        asset: Asset,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<(), AssetError>> {
        let ctx = ctx.clone();
        Box::pin(async move {
            if let Asset::BitmapFont(font) = asset {
                if let Some(id) = font.id {
                    let removed = ctx.commit(move |stores| {
                        if let Some(library) = stores.bitmap_fonts.as_deref_mut() {
                            library.remove(id, stores.textures);
                        }
                        Ok(())
                    });
                    removed.await?;
                }
                for page in &font.pages {
                    if let Some(url) = ctx.origin(page) {
                        ctx.unload(&url).await?;
                    }
                }
            }
            Ok(())
        })
    }
}

/// Bitmap fonts are found under their family as well.
pub(in crate::assets) struct CacheBitmapFont;

impl CacheParser for CacheBitmapFont {
    fn test(&self, asset: &Asset) -> bool {
        matches!(asset, Asset::BitmapFont(font) if !font.data.font_family.is_empty())
    }

    fn cacheable_assets(&self, keys: &[String], asset: &Asset) -> IndexMap<String, Asset> {
        let mut assets = IndexMap::new();
        for key in keys {
            assets.insert(key.clone(), asset.clone());
            assets.insert(format!("{key}-bitmap"), asset.clone());
        }
        if let Asset::BitmapFont(font) = asset {
            assets.insert(format!("{}-bitmap", font.data.font_family), asset.clone());
        }
        assets
    }
}
