// Ported from PixiJS v8.24.0 src/spritesheet (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::fmt;
use std::rc::{Rc, Weak};

use indexmap::IndexMap;
use rpixi_core::interface::{Texture, TextureBorders, TextureFrame, TextureId, TextureLibrary};
use rpixi_core::math::{GroupD8, Point};
use rpixi_core::shapes::Rectangle;
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::assets::cache::CacheParser;
use crate::assets::task::all;
use crate::assets::url::{copy_search_params, parse_float};
use crate::assets::{
    Asset, AssetData, AssetError, FromAsset, LoadContext, LoaderParser, LocalFuture, ResolvedAsset,
    path,
};

/// The content of a spritesheet file, as TexturePacker and many other tools write it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpritesheetData {
    /// The images by their names. Lists are accepted, too; their images are numbered.
    #[serde(deserialize_with = "map_or_list")]
    pub frames: IndexMap<String, Frame>,
    /// Names of images for each animation.
    #[serde(default, deserialize_with = "null_as_default")]
    pub animations: IndexMap<String, Vec<String>>,
    #[serde(default)]
    pub meta: SpritesheetMeta,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpritesheetMeta {
    /// Path of the image, relative to the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Pixels per logical unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<SpritesheetScale>,
    /// Other files that belong to this one.
    #[serde(default, deserialize_with = "names_or_nothing")]
    pub related_multi_packs: Vec<String>,
}

/// Tools write the scale as a number or as text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpritesheetScale {
    Number(f64),
    Text(String),
}

/// One image. All sizes are in pixels.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    /// Where the image is. The size is that before it was rotated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameRect>,
    /// Whether the image is stored turned by 90 degrees clockwise.
    #[serde(default, deserialize_with = "null_as_default")]
    pub rotated: bool,
    /// Anything but `Some(false)` allows the two fields below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trimmed: Option<bool>,
    /// Size with the transparent borders that were cut off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_size: Option<FrameSize>,
    /// Where the image was before the borders were cut off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite_source_size: Option<FrameTrim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<FrameAnchor>,
    /// What nine-slice sprites do not stretch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borders: Option<FrameBorders>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameSize {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameTrim {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameAnchor {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameBorders {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

fn null_as_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    Option::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// Some tools write other things there, which are ignored.
fn names_or_nothing<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Array(names) => names
            .into_iter()
            .filter_map(|name| match name {
                Value::String(name) => Some(name),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    })
}

fn map_or_list<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<IndexMap<String, Frame>, D::Error> {
    struct Frames;

    impl<'de> Visitor<'de> for Frames {
        type Value = IndexMap<String, Frame>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("the images of a spritesheet")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut frames = IndexMap::new();
            while let Some((name, frame)) = map.next_entry()? {
                frames.insert(name, frame);
            }
            Ok(frames)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Self::Value, A::Error> {
            let mut frames = IndexMap::new();
            while let Some(frame) = list.next_element()? {
                frames.insert(frames.len().to_string(), frame);
            }
            Ok(frames)
        }
    }

    deserializer.deserialize_any(Frames)
}

impl SpritesheetData {
    pub fn from_json(json: &Value) -> Result<Self, AssetError> {
        Self::deserialize(json).map_err(|error| AssetError::invalid("spritesheet", error))
    }

    fn scale(&self) -> Option<f32> {
        let scale = match self.meta.scale.as_ref()? {
            SpritesheetScale::Number(scale) => *scale,
            SpritesheetScale::Text(scale) => parse_float(scale)?,
        };
        Some(scale as f32).filter(|scale| *scale != 0.0)
    }
}

/// Another part of a spritesheet that has several files. Only the part that was loaded first keeps the
/// others alive, since parts that keep each other would never be freed.
enum Link {
    Owned {
        file: String,
        sheet: Rc<Spritesheet>,
    },
    Shared(Weak<Spritesheet>),
}

/// Many images in one texture.
pub struct Spritesheet {
    source: Texture,
    resolution: f32,
    textures: IndexMap<String, Texture>,
    animations: IndexMap<String, Vec<Texture>>,
    data: SpritesheetData,
    cache_prefix: String,
    links: RefCell<Vec<Link>>,
}

impl fmt::Debug for Spritesheet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spritesheet")
            .field("source", &self.source.source())
            .field("textures", &self.textures.keys())
            .finish_non_exhaustive()
    }
}

impl Spritesheet {
    /// Creates the textures for all images. If the data contains a scale, the source of `texture` gets it
    /// as its resolution.
    pub fn new(
        texture: &Texture,
        data: SpritesheetData,
        library: &mut TextureLibrary,
    ) -> Result<Self, AssetError> {
        Self::with_prefix(texture, data, String::new(), library)
    }

    /// Also sets what comes before the names of the images in the cache.
    pub fn with_prefix(
        texture: &Texture,
        data: SpritesheetData,
        cache_prefix: String,
        library: &mut TextureLibrary,
    ) -> Result<Self, AssetError> {
        let source = texture.source();
        let scale = data.scale();
        if let Some(scale) = scale {
            library.set_resolution(source, scale)?;
        }
        let known = library
            .get(source)
            .map(|source| source.descriptor().resolution);
        let resolution = scale
            .or(known)
            .ok_or(rpixi_core::interface::TextureError::Unknown(source))?;

        let textures: IndexMap<_, _> = data
            .frames
            .iter()
            .filter_map(|(name, frame)| Some((name.clone(), frame.texture(source, resolution)?)))
            .collect();
        let animations = data
            .animations
            .iter()
            .map(|(name, frames)| {
                let frames = frames
                    .iter()
                    .filter_map(|frame| {
                        let texture = textures.get(frame);
                        if texture.is_none() {
                            log::warn!("[Spritesheet] animation {name} has no image {frame}");
                        }
                        texture.cloned()
                    })
                    .collect();
                (name.clone(), frames)
            })
            .collect();
        Ok(Self {
            source: texture.clone(),
            resolution,
            textures,
            animations,
            data,
            cache_prefix,
            links: RefCell::default(),
        })
    }

    /// The texture with all images.
    pub fn source(&self) -> &Texture {
        &self.source
    }

    pub fn resolution(&self) -> f32 {
        self.resolution
    }

    /// The images by their names, in the order of the file.
    pub fn textures(&self) -> &IndexMap<String, Texture> {
        &self.textures
    }

    pub fn texture(&self, name: &str) -> Option<&Texture> {
        self.textures.get(name)
    }

    /// The images of each animation.
    pub fn animations(&self) -> &IndexMap<String, Vec<Texture>> {
        &self.animations
    }

    pub fn animation(&self, name: &str) -> Option<&[Texture]> {
        self.animations.get(name).map(Vec::as_slice)
    }

    pub fn data(&self) -> &SpritesheetData {
        &self.data
    }

    pub fn cache_prefix(&self) -> &str {
        &self.cache_prefix
    }

    /// The other parts, if the images are spread over several files.
    pub fn linked_sheets(&self) -> Vec<Rc<Self>> {
        self.links
            .borrow()
            .iter()
            .filter_map(|link| match link {
                Link::Owned { sheet, .. } => Some(sheet.clone()),
                Link::Shared(sheet) => sheet.upgrade(),
            })
            .collect()
    }

    /// `others` are the other parts with the names of their files.
    fn link(self: &Rc<Self>, others: Vec<(String, Rc<Self>)>) {
        for (_, sheet) in &others {
            let siblings = others.iter().map(|(_, other)| other);
            let links = std::iter::once(self)
                .chain(siblings)
                .filter(|other| !Rc::ptr_eq(other, sheet))
                .map(|other| Link::Shared(Rc::downgrade(other)))
                .collect();
            sheet.links.replace(links);
        }
        let links = others
            .into_iter()
            .map(|(file, sheet)| Link::Owned { file, sheet })
            .collect();
        self.links.replace(links);
    }
}

impl Frame {
    fn texture(&self, source: TextureId, resolution: f32) -> Option<Texture> {
        let rect = self.frame?;
        let is_trimmed = self.trimmed != Some(false);
        let units = |pixels: f32| pixels.floor() / resolution;
        let (width, height) = (units(rect.w), units(rect.h));
        let orig = match self.source_size.filter(|_| is_trimmed) {
            Some(size) => Rectangle::new(0.0, 0.0, units(size.w), units(size.h)),
            None => Rectangle::new(0.0, 0.0, width, height),
        };
        let (stored_width, stored_height) = if self.rotated {
            (height, width)
        } else {
            (width, height)
        };
        let trim = self.sprite_source_size.filter(|_| is_trimmed);
        let frame = TextureFrame {
            frame: Some(Rectangle::new(
                units(rect.x),
                units(rect.y),
                stored_width,
                stored_height,
            )),
            orig: Some(orig),
            trim: trim.map(|trim| Rectangle::new(units(trim.x), units(trim.y), width, height)),
            rotate: if self.rotated { GroupD8::S } else { GroupD8::E },
        };
        let anchor = self.anchor.map(|anchor| Point::new(anchor.x, anchor.y));
        let borders = self.borders.map(|borders| TextureBorders {
            left: borders.left,
            top: borders.top,
            right: borders.right,
            bottom: borders.bottom,
        });
        Some(Texture::with_defaults(source, frame, anchor, borders))
    }
}

/// Turns JSON files with images into spritesheets. The `data` of the asset can contain:
///
/// - `texture`, a [`Texture`] to use instead of loading one, added with `with_object`
/// - `imageFilename` instead of the name in the file
/// - `textureOptions` for the image
/// - `cachePrefix` for the names of the images in the cache
/// - `ignoreMultiPack`, not to load the other parts
pub(in crate::assets) struct LoadSpritesheet;

impl LoaderParser for LoadSpritesheet {
    fn id(&self) -> &str {
        "spritesheet"
    }

    fn name(&self) -> &str {
        "spritesheetLoader"
    }

    fn priority(&self) -> i32 {
        1
    }

    fn test_parse(&self, asset: &Asset, resolved: &ResolvedAsset) -> bool {
        let is_present = |frames: &Value| match frames {
            Value::Null | Value::Bool(false) => false,
            Value::Number(number) => number.as_f64() != Some(0.0),
            Value::String(text) => !text.is_empty(),
            _ => true,
        };
        matches!(asset, Asset::Json(json) if json.get("frames").is_some_and(is_present))
            && !resolved.src.starts_with("data:")
            && path::extname(&resolved.src).eq_ignore_ascii_case(".json")
    }

    fn parse(
        &self,
        asset: Asset,
        resolved: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, resolved) = (ctx.clone(), resolved.clone());
        Box::pin(async move {
            let Asset::Json(json) = asset else {
                return Ok(asset);
            };
            let sheet = parse_sheet(&json, &resolved, &ctx).await?;
            Ok(Asset::Spritesheet(sheet))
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
            // A texture that came from the application has no origin and stays.
            if let Asset::Spritesheet(sheet) = asset
                && let Some(url) = ctx.origin(&sheet.source)
            {
                ctx.unload(&url).await?;
            }
            Ok(())
        })
    }
}

async fn parse_sheet(
    json: &Value,
    resolved: &ResolvedAsset,
    ctx: &LoadContext,
) -> Result<Rc<Spritesheet>, AssetError> {
    let sheet = SpritesheetData::from_json(json)?;
    let data = &resolved.data;
    let mut directory = path::dirname(&resolved.src);
    if !directory.is_empty() && !directory.ends_with('/') {
        directory.push('/');
    }
    let texture_options = match data.get("textureOptions") {
        Some(Value::Object(options)) => AssetData::from(options.clone()),
        _ => AssetData::new(),
    };
    let texture = match data.object::<Texture>("texture") {
        Some(texture) => texture.clone(),
        None => {
            let name = data.text("imageFilename").or(sheet.meta.image.as_deref());
            let name = name
                .ok_or_else(|| AssetError::invalid("spritesheet", "it does not name its image"))?;
            let url = copy_search_params(format!("{directory}{name}"), &resolved.src);
            let image = ctx.load(ResolvedAsset::new(&url, texture_options.clone()));
            Texture::convert(&url, image.await?.as_ref())?
        }
    };
    let parts = sheet.meta.related_multi_packs.clone();
    let prefix = data.text("cachePrefix").unwrap_or_default().to_owned();
    let sheet = ctx.commit(move |stores| {
        Spritesheet::with_prefix(&texture, sheet, prefix, stores.textures).map(Rc::new)
    });
    let sheet = sheet.await?;
    if parts.is_empty() || data.flag("ignoreMultiPack") == Some(true) {
        return Ok(sheet);
    }

    let mut part_data = AssetData::new().with("ignoreMultiPack", true);
    if let Some(options) = data.get("textureOptions") {
        part_data = part_data.with("textureOptions", options.clone());
    }
    let parts = parts.into_iter().map(|file| {
        let ctx = ctx.clone();
        let url = copy_search_params(format!("{directory}{file}"), &resolved.src);
        let asset = ResolvedAsset::new(&url, part_data.clone());
        ctx.shared.clone().tasks.spawn(async move {
            match ctx.load(asset).await {
                Ok(asset) => {
                    let sheet = Rc::<Spritesheet>::convert(&url, asset.as_ref())?;
                    Ok(Some((file, sheet)))
                }
                // Two parts that are loaded at the same time refer to each other.
                Err(error) if matches!(error.cause(), AssetError::Cycle(_)) => {
                    log::warn!("[Spritesheet] {error}");
                    Ok(None)
                }
                Err(error) => Err(error),
            }
        })
    });
    let parts = all(parts.collect()).await?;
    sheet.link(parts.into_iter().flatten().collect());
    Ok(sheet)
}

/// Adds the images of a spritesheet and of its other parts.
pub(in crate::assets) struct CacheSpritesheet;

impl CacheSpritesheet {
    fn add(keys: &[String], sheet: &Rc<Spritesheet>, assets: &mut IndexMap<String, Asset>) {
        for key in keys {
            assets.insert(key.clone(), Asset::Spritesheet(sheet.clone()));
        }
        for (name, texture) in &sheet.textures {
            let name = format!("{}{name}", sheet.cache_prefix);
            assets.insert(name, Asset::Texture(texture.clone()));
        }
    }
}

impl CacheParser for CacheSpritesheet {
    fn test(&self, asset: &Asset) -> bool {
        matches!(asset, Asset::Spritesheet(_))
    }

    fn cacheable_assets(&self, keys: &[String], asset: &Asset) -> IndexMap<String, Asset> {
        let mut assets = IndexMap::new();
        let Asset::Spritesheet(sheet) = asset else {
            return assets;
        };
        Self::add(keys, sheet, &mut assets);
        let directory = keys.first().map(|key| path::dirname(key));
        let directory = directory.unwrap_or_default();
        for link in &*sheet.links.borrow() {
            if let Link::Owned { file, sheet } = link {
                Self::add(&[format!("{directory}/{file}")], sheet, &mut assets);
            }
        }
        assets
    }
}
