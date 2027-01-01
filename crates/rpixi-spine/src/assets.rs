// Follows the Spine Runtimes 4.3.17 spine-ts/spine-pixi-v8/src/assets, see LICENSE.

use std::collections::HashMap;
use std::rc::Rc;

use rpixi::assets::{
    Asset, AssetData, AssetError, Assets, FromAsset, LoadContext, LoadOptions, LoaderParser,
    LocalFuture, ResolveParser, ResolvedAsset, ResolvedSrc, TextureOptions, copy_search_params,
    has_extension, path, resolution_of_url,
};
use rpixi_core::interface::Texture;

use crate::data::AtlasPage;
use crate::{SpineAtlas, SpineData, SpineError, SpineSkeleton};

/// Lets [`Assets`] load atlases as [`SpineAtlas`] and skeletons as [`SpineSkeleton`]. Call it once.
///
/// - `.atlas` files are loaded with their images, for which [`SpineAtlasOptions`] has options.
/// - `.skel` files and the `.json` files of Spine are loaded with the number `scale` in their data, which applies to all
///   lengths. Those of another version than 4.3 are errors.
/// - If the extension is another one, `spineTextureAtlasLoader` and `spineSkeletonLoader` are the names of the parsers.
pub fn add_parsers(assets: &Assets) {
    assets.add_parser(LoadAtlas);
    assets.add_parser(LoadSkeleton);
    assets.add_resolve_parser(ResolveAtlas);
}

/// An image for a page of an atlas.
#[derive(Clone, Debug)]
pub enum SpineImage {
    Url(String),
    /// Stays when the atlas is unloaded.
    Texture(Texture),
}

/// Options for [`UnresolvedAsset::with_data`](rpixi::assets::UnresolvedAsset::with_data). In manifests, they are called
/// `images` and `imageMetadata`.
#[derive(Clone, Debug, Default)]
pub struct SpineAtlasOptions {
    /// Replacements for the image files next to the atlas, by the names of the pages.
    pub images: HashMap<String, SpineImage>,
    /// For the images that are loaded. What the atlas says about them goes first.
    pub image_options: TextureOptions,
}

const IMAGES: &str = "images";
const IMAGE_OPTIONS: &str = "imageMetadata";

impl From<SpineAtlasOptions> for AssetData {
    fn from(options: SpineAtlasOptions) -> Self {
        Self::new()
            .with_object(IMAGES, options.images)
            .with_object(IMAGE_OPTIONS, Self::from(options.image_options))
    }
}

/// The replacement for the image of a page. In a manifest, a single URL stands for the first page.
fn image_of(data: &AssetData, index: usize, page: &AtlasPage) -> Option<SpineImage> {
    if let Some(images) = data.object::<HashMap<String, SpineImage>>(IMAGES) {
        return images.get(&page.path).cloned();
    }
    let images = data.get(IMAGES)?;
    let url = images.as_str().filter(|_| index == 0);
    let url = url.or_else(|| images.get(&page.path)?.as_str())?;
    Some(SpineImage::Url(url.to_owned()))
}

fn image_options(data: &AssetData, page: &AtlasPage) -> AssetData {
    let mut options = if let Some(options) = data.object::<AssetData>(IMAGE_OPTIONS) {
        options.clone()
    } else {
        let options = data.get(IMAGE_OPTIONS).and_then(|value| value.as_object());
        options.cloned().unwrap_or_default().into()
    };
    let [u, v, _] = page.style.wrap;
    let of_page = TextureOptions {
        alpha_mode: Some(page.alpha_mode()),
        mag_filter: Some(page.style.mag_filter),
        min_filter: Some(page.style.min_filter),
        mipmap_filter: Some(page.style.mipmap_filter),
        address_mode: [Some(u), Some(v), None],
        generate_mipmaps: Some(page.mipmaps),
        ..TextureOptions::default()
    };
    options.merge(&of_page.into());
    options
}

fn failed(error: &SpineError) -> AssetError {
    AssetError::Other(error.to_string())
}

/// Atlas files with a resolution suffix such as `@2x` before the `.atlas` extension.
struct ResolveAtlas;

impl ResolveParser for ResolveAtlas {
    fn test(&self, url: &str) -> bool {
        has_extension(url, &[".atlas"])
    }

    fn parse(&self, url: &str) -> ResolvedSrc {
        ResolvedSrc {
            resolution: Some(resolution_of_url(url).unwrap_or(1.0)),
            // As upstream, what comes before the extension.
            format: url.rsplit('.').nth(1).map(str::to_owned),
            ..ResolvedSrc::new(url)
        }
    }
}

struct LoadAtlas;

const ATLAS_LOADER: &str = "spineTextureAtlasLoader";

impl LoaderParser for LoadAtlas {
    fn id(&self) -> &str {
        ATLAS_LOADER
    }

    fn priority(&self) -> i32 {
        1
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        has_extension(url, &[".atlas"])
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

    fn test_parse(&self, asset: &Asset, resolved: &ResolvedAsset) -> bool {
        matches!(asset, Asset::Text(_))
            && (has_extension(&resolved.src, &[".atlas"])
                || resolved.parser.as_deref() == Some(ATLAS_LOADER))
    }

    fn parse(
        &self,
        asset: Asset,
        resolved: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, resolved) = (ctx.clone(), Rc::clone(resolved));
        Box::pin(async move {
            let Asset::Text(text) = asset else {
                return Ok(asset);
            };
            let atlas = SpineAtlas::parse(&text).map_err(|error| failed(&error))?;
            let (src, data) = (&resolved.src, &resolved.data);
            let directory = path::dirname(src);
            let images: Vec<_> = atlas
                .pages()
                .iter()
                .enumerate()
                .map(|(index, page)| {
                    let image = image_of(data, index, page)
                        .unwrap_or_else(|| SpineImage::Url(path::join(&[&directory, &page.path])));
                    match image {
                        SpineImage::Url(url) => SpineImage::Url(copy_search_params(url, src)),
                        texture => texture,
                    }
                })
                .collect();
            let files = images.iter().zip(atlas.pages());
            let files = files.filter_map(|(image, page)| match image {
                SpineImage::Url(url) => Some(ResolvedAsset::new(url, image_options(data, page))),
                SpineImage::Texture(_) => None,
            });
            let loaded = ctx
                .load_all(files.collect(), LoadOptions::default())
                .await?;
            let mut owned = Vec::new();
            let mut textures = Vec::new();
            for image in images {
                let texture = match image {
                    SpineImage::Texture(texture) => texture,
                    SpineImage::Url(url) => {
                        let asset = loaded.get(&url).and_then(Option::as_ref);
                        let texture = asset.and_then(Texture::from_asset);
                        let texture = texture.ok_or(AssetError::Missing(url))?;
                        owned.push(texture.clone());
                        texture
                    }
                };
                textures.push(texture.source());
            }
            let atlas = atlas.with_textures(textures);
            let mut atlas = atlas.map_err(|error| failed(&error))?;
            atlas.owned = owned;
            Ok(Asset::custom(atlas))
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
            for texture in SpineAtlas::from_asset(&asset).map_or(Vec::new(), |atlas| atlas.owned) {
                if let Some(url) = ctx.origin(&texture) {
                    ctx.unload(&url).await?;
                }
            }
            Ok(())
        })
    }
}

struct LoadSkeleton;

const SKELETON_LOADER: &str = "spineSkeletonLoader";

impl LoaderParser for LoadSkeleton {
    fn id(&self) -> &str {
        SKELETON_LOADER
    }

    fn priority(&self) -> i32 {
        1
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        has_extension(url, &[".skel"])
    }

    fn load(
        &self,
        url: &str,
        resolved: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (bytes, scale) = (ctx.fetch(url), scale_of(resolved));
        let binary = has_extension(url, &[".skel"]);
        let json = has_extension(url, &[".json"]);
        Box::pin(async move {
            let bytes = bytes.await?;
            let from_skel = || SpineSkeleton::from_skel(&bytes, scale);
            let from_json = || SpineSkeleton::from_json(&String::from_utf8_lossy(&bytes), scale);
            // A binary hash can start with '{'. Only guess if the application named the parser for another extension.
            let skeleton = if json {
                from_json()
            } else if binary || !bytes.trim_ascii_start().starts_with(b"{") {
                from_skel()
            } else {
                from_json().or_else(|error| from_skel().map_err(|_| error))
            };
            Ok(Asset::custom(skeleton.map_err(|error| failed(&error))?))
        })
    }

    /// JSON files are loaded by another parser.
    fn test_parse(&self, asset: &Asset, _: &ResolvedAsset) -> bool {
        // Other files can have bones, too, so this looks for more than upstream.
        matches!(
            asset,
            Asset::Json(json) if json.get("bones").is_some_and(|bones| bones.is_array())
                && json.get("skeleton").is_some_and(|skeleton| skeleton.get("spine").is_some())
        )
    }

    fn parse(
        &self,
        asset: Asset,
        resolved: &Rc<ResolvedAsset>,
        _: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let scale = scale_of(resolved);
        Box::pin(std::future::ready(match asset {
            Asset::Json(json) => SpineSkeleton::from_json(&json.to_string(), scale)
                .map(Asset::custom)
                .map_err(|error| failed(&error)),
            asset => Ok(asset),
        }))
    }
}

fn scale_of(resolved: &ResolvedAsset) -> f32 {
    resolved.data.number("scale").unwrap_or(1.0) as f32
}

macro_rules! from_asset {
    ($type:ty, $kind:literal) => {
        impl FromAsset for $type {
            const KIND: &'static str = $kind;

            fn from_asset(asset: &Asset) -> Option<Self> {
                match asset {
                    Asset::Custom(value) => value.downcast_ref::<Self>().cloned(),
                    _ => None,
                }
            }
        }
    };
}

from_asset!(SpineAtlas, "Spine atlas");
from_asset!(SpineSkeleton, "Spine skeleton");

impl SpineData {
    /// Connects a skeleton with an atlas that were both loaded under these names, see [`add_parsers`].
    pub fn from_assets(assets: &Assets, skeleton: &str, atlas: &str) -> Result<Self, SpineError> {
        fn get<T: FromAsset>(assets: &Assets, name: &str) -> Result<T, SpineError> {
            let missing = || SpineError::NotLoaded {
                kind: T::KIND,
                name: name.to_owned(),
            };
            assets.get(name).ok_or_else(missing)
        }
        Self::new(&get(assets, skeleton)?, &get(assets, atlas)?)
    }
}
