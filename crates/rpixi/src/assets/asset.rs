use std::any::Any;
use std::fmt;
use std::rc::Rc;

use indexmap::IndexMap;
use rpixi_core::graphics::GraphicsContext;
use rpixi_core::interface::{Texture, TextureId};
use serde::de::DeserializeOwned;
use serde_json::Value;

#[cfg(feature = "bitmap-text")]
use super::BitmapFont;
#[cfg(feature = "text")]
use super::FontAsset;
use super::{AssetError, Bytes, Spritesheet};

/// Something that was loaded. Clones share it.
#[derive(Clone)]
#[non_exhaustive]
pub enum Asset {
    Texture(Texture),
    /// Several textures from one file.
    Textures(Rc<[Texture]>),
    /// The shapes of an SVG file.
    GraphicsContext(GraphicsContext),
    Spritesheet(Rc<Spritesheet>),
    #[cfg(feature = "gif")]
    Gif(Rc<super::GifSource>),
    #[cfg(feature = "video")]
    Video(Rc<super::VideoSource>),
    #[cfg(feature = "bitmap-text")]
    BitmapFont(Rc<BitmapFont>),
    #[cfg(feature = "text")]
    Font(Rc<FontAsset>),
    Json(Rc<Value>),
    Text(Rc<str>),
    Bytes(Bytes),
    /// Whatever a parser of the application returns.
    Custom(Rc<dyn Any>),
    /// A custom asset whose cached value is invalidated when any of its textures disappears.
    CustomWithTextures {
        value: Rc<dyn Any>,
        textures: Rc<[TextureId]>,
    },
}

impl Asset {
    pub fn custom<T: Any>(value: T) -> Self {
        Self::Custom(Rc::new(value))
    }

    /// Like [`Self::custom`], but records which textures must remain live for the asset to be reusable.
    /// This does not transfer ownership. Parsers can share a file with [`super::LoadContext::load_shared`].
    pub fn custom_with_textures<T: Any>(value: T, textures: impl Into<Rc<[TextureId]>>) -> Self {
        Self::CustomWithTextures {
            value: Rc::new(value),
            textures: textures.into(),
        }
    }

    const fn kind(&self) -> &'static str {
        match self {
            Self::Texture(_) => "texture",
            Self::Textures(_) => "list of textures",
            Self::GraphicsContext(_) => "graphics context",
            Self::Spritesheet(_) => "spritesheet",
            #[cfg(feature = "gif")]
            Self::Gif(_) => "GIF",
            #[cfg(feature = "video")]
            Self::Video(_) => "video",
            #[cfg(feature = "bitmap-text")]
            Self::BitmapFont(_) => "bitmap font",
            #[cfg(feature = "text")]
            Self::Font(_) => "font",
            Self::Json(_) => "JSON file",
            Self::Text(_) => "text file",
            Self::Bytes(_) => "binary file",
            Self::Custom(_) | Self::CustomWithTextures { .. } => "custom asset",
        }
    }

    /// Whether both are the same object, not just equal ones.
    pub fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Texture(a), Self::Texture(b)) => a.same_as(b),
            (Self::Textures(a), Self::Textures(b)) => Rc::ptr_eq(a, b),
            (Self::GraphicsContext(a), Self::GraphicsContext(b)) => a.same_as(b),
            (Self::Spritesheet(a), Self::Spritesheet(b)) => Rc::ptr_eq(a, b),
            #[cfg(feature = "gif")]
            (Self::Gif(a), Self::Gif(b)) => Rc::ptr_eq(a, b),
            #[cfg(feature = "video")]
            (Self::Video(a), Self::Video(b)) => Rc::ptr_eq(a, b),
            #[cfg(feature = "bitmap-text")]
            (Self::BitmapFont(a), Self::BitmapFont(b)) => Rc::ptr_eq(a, b),
            #[cfg(feature = "text")]
            (Self::Font(a), Self::Font(b)) => Rc::ptr_eq(a, b),
            (Self::Json(a), Self::Json(b)) => Rc::ptr_eq(a, b),
            (Self::Text(a), Self::Text(b)) => Rc::ptr_eq(a, b),
            (Self::Bytes(a), Self::Bytes(b)) => std::ptr::eq(&raw const **a, &raw const **b),
            (Self::Custom(a), Self::Custom(b)) => Rc::ptr_eq(a, b),
            (
                Self::CustomWithTextures { value: a, .. },
                Self::CustomWithTextures { value: b, .. },
            ) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Asset {
    /// Whether a test is true for one of the textures in the library that belong to this.
    pub(super) fn uses_texture(&self, test: impl Fn(TextureId) -> bool) -> bool {
        match self {
            Self::Texture(texture) => test(texture.source()),
            Self::Textures(textures) => textures.iter().any(|texture| test(texture.source())),
            #[cfg(feature = "video")]
            Self::Video(video) => test(video.texture().source()),
            Self::CustomWithTextures { textures, .. } => textures.iter().copied().any(test),
            Self::Spritesheet(sheet) => test(sheet.source().source()),
            #[cfg(feature = "gif")]
            Self::Gif(source) => source
                .all_textures()
                .iter()
                .any(|texture| test(texture.source())),
            #[cfg(feature = "bitmap-text")]
            Self::BitmapFont(font) => font.pages.iter().any(|page| test(page.source())),
            _ => false,
        }
    }
}

impl fmt::Debug for Asset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Texture(texture) => f.debug_tuple("Texture").field(&texture.source()).finish(),
            Self::Text(text) => f.debug_tuple("Text").field(text).finish(),
            Self::Json(json) => f.debug_tuple("Json").field(json).finish(),
            _ => f.write_str(self.kind()),
        }
    }
}

/// A type that [`Assets::load`](super::Assets::load) and [`Assets::get`](super::Assets::get) can return.
pub trait FromAsset: Sized {
    /// Name of the type for messages.
    const KIND: &'static str;

    /// `None` for any other kind of asset.
    fn from_asset(asset: &Asset) -> Option<Self>;

    /// What to return if there is no asset, because it failed and was skipped or nothing can read it.
    fn missing() -> Option<Self> {
        None
    }

    #[doc(hidden)]
    fn convert(name: &str, asset: Option<&Asset>) -> Result<Self, AssetError> {
        match asset {
            Some(asset) => Self::from_asset(asset).ok_or(AssetError::WrongType {
                expected: Self::KIND,
                actual: asset.kind(),
            }),
            None => Self::missing()
                .ok_or_else(|| AssetError::Missing(super::url::shorten(name).into_owned())),
        }
    }
}

impl FromAsset for Asset {
    const KIND: &'static str = "asset";

    fn from_asset(asset: &Asset) -> Option<Self> {
        Some(asset.clone())
    }
}

/// Accepts anything, for code that only wants to know when it is there.
impl FromAsset for () {
    const KIND: &'static str = "asset";

    fn from_asset(_: &Asset) -> Option<Self> {
        Some(())
    }
}

impl<T: FromAsset> FromAsset for Option<T> {
    const KIND: &'static str = T::KIND;

    fn from_asset(asset: &Asset) -> Option<Self> {
        T::from_asset(asset).map(Some)
    }

    fn missing() -> Option<Self> {
        Some(None)
    }
}

macro_rules! from_asset {
    ($($(#[$attribute:meta])* $variant:ident($type:ty) = $kind:literal,)*) => {$(
        $(#[$attribute])*
        impl FromAsset for $type {
            const KIND: &'static str = $kind;

            fn from_asset(asset: &Asset) -> Option<Self> {
                match asset {
                    Asset::$variant(value) => Some(value.clone()),
                    _ => None,
                }
            }
        }
    )*};
}

impl FromAsset for Texture {
    const KIND: &'static str = "texture";

    fn from_asset(asset: &Asset) -> Option<Self> {
        match asset {
            Asset::Texture(texture) => Some(texture.clone()),
            #[cfg(feature = "video")]
            Asset::Video(video) => Some(video.texture()),
            _ => None,
        }
    }
}

from_asset! {
    Textures(Rc<[Texture]>) = "list of textures",
    GraphicsContext(GraphicsContext) = "graphics context",
    Spritesheet(Rc<Spritesheet>) = "spritesheet",
    #[cfg(feature = "gif")]
    Gif(Rc<super::GifSource>) = "GIF",
    #[cfg(feature = "video")]
    Video(Rc<super::VideoSource>) = "video",
    #[cfg(feature = "bitmap-text")]
    BitmapFont(Rc<BitmapFont>) = "bitmap font",
    #[cfg(feature = "text")]
    Font(Rc<FontAsset>) = "font",
    Json(Rc<Value>) = "JSON file",
    Text(Rc<str>) = "text file",
    Bytes(Bytes) = "binary file",
}

impl FromAsset for String {
    const KIND: &'static str = "text file";

    fn from_asset(asset: &Asset) -> Option<Self> {
        match asset {
            Asset::Text(text) => Some((**text).to_owned()),
            _ => None,
        }
    }
}

/// What a parser of the application returned with [`Asset::custom`].
#[derive(Clone, Debug)]
pub struct Custom<T>(pub Rc<T>);

impl<T: Any> FromAsset for Custom<T> {
    const KIND: &'static str = "custom asset of this type";

    fn from_asset(asset: &Asset) -> Option<Self> {
        match asset {
            Asset::Custom(value) | Asset::CustomWithTextures { value, .. } => {
                value.clone().downcast().ok().map(Self)
            }
            _ => None,
        }
    }
}

/// A JSON file as a type of the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Json<T>(pub T);

impl<T: DeserializeOwned> FromAsset for Json<T> {
    const KIND: &'static str = "JSON file of this form";

    fn from_asset(asset: &Asset) -> Option<Self> {
        match asset {
            Asset::Json(value) => T::deserialize(&**value).ok().map(Self),
            _ => None,
        }
    }
}

/// Several assets by their names. Each is there under its alias as well as its URL.
#[derive(Clone, Debug, Default)]
pub struct LoadedAssets(pub(super) IndexMap<String, Option<Asset>>);

impl LoadedAssets {
    pub fn get<T: FromAsset>(&self, name: &str) -> Result<T, AssetError> {
        T::convert(name, self.0.get(name).and_then(Option::as_ref))
    }

    pub fn contains(&self, name: &str) -> bool {
        matches!(self.0.get(name), Some(Some(_)))
    }

    /// All names with their assets. Those that failed and were skipped are left out.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Asset)> {
        self.0
            .iter()
            .filter_map(|(name, asset)| Some((name.as_str(), asset.as_ref()?)))
    }
}
