// Ported from PixiJS v8.24.0 src/assets/types.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::any::Any;
use std::fmt;
use std::rc::Rc;

use serde_json::{Map, Value};

use super::AssetError;

/// Settings for the parser of an asset, by the names that PixiJS uses in manifests.
///
/// Besides JSON it can hold objects, such as a texture that is loaded already. See
/// [`TextureOptions`](super::TextureOptions) for those of images.
#[derive(Clone, Default)]
pub struct AssetData {
    values: Map<String, Value>,
    objects: Vec<(String, Rc<dyn Any>)>,
}

impl AssetData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.values.insert(key.to_owned(), value.into());
        self
    }

    /// Adds something that is not JSON.
    pub fn with_object<T: Any>(mut self, key: &str, object: T) -> Self {
        self.objects.retain(|(known, _)| known != key);
        self.objects.push((key.to_owned(), Rc::new(object)));
        self
    }

    /// `None` also stands for `null`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key).filter(|value| !value.is_null())
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }

    pub fn flag(&self, key: &str) -> Option<bool> {
        self.get(key)?.as_bool()
    }

    pub fn object<T: Any>(&self, key: &str) -> Option<&T> {
        let (_, object) = self.objects.iter().find(|(known, _)| known == key)?;
        object.downcast_ref()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.objects.is_empty()
    }

    /// Takes over everything that `other` has, replacing values of the same name.
    pub fn merge(&mut self, other: &Self) {
        for (key, value) in &other.values {
            self.values.insert(key.clone(), value.clone());
        }
        for (key, object) in &other.objects {
            self.objects.retain(|(known, _)| known != key);
            self.objects.push((key.clone(), object.clone()));
        }
    }
}

/// Whether a condition with this value holds in JavaScript.
pub(super) fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

impl From<Map<String, Value>> for AssetData {
    fn from(values: Map<String, Value>) -> Self {
        Self {
            values,
            objects: Vec::new(),
        }
    }
}

impl fmt::Debug for AssetData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let objects = self.objects.iter().map(|(key, _)| (key, &"object"));
        f.debug_map()
            .entries(&self.values)
            .entries(objects)
            .finish()
    }
}

/// One file that can provide an asset, with what is known about it.
#[derive(Clone, Debug, Default)]
pub struct ResolvedSrc {
    pub src: String,
    /// Usually the extension. Compared with the preferred formats.
    pub format: Option<String>,
    /// Pixels per logical unit. Compared with the preferred resolutions.
    pub resolution: Option<f64>,
    /// Id of the parser, if the URL does not show it.
    pub parser: Option<String>,
    pub data: Option<AssetData>,
    pub progress_size: Option<f64>,
    /// Anything else, for preferences and parsers of the application.
    pub extra: Map<String, Value>,
}

impl ResolvedSrc {
    pub fn new(src: impl Into<String>) -> Self {
        Self {
            src: src.into(),
            ..Self::default()
        }
    }

    fn from_object(mut object: Map<String, Value>) -> Result<Self, AssetError> {
        let src = match object.remove("src") {
            Some(Value::String(src)) => src,
            _ => return Err(malformed("the src of an asset has to be a string")),
        };
        Ok(Self {
            src,
            format: take_text(&mut object, "format")?,
            resolution: object.remove("resolution").as_ref().and_then(Value::as_f64),
            parser: take_parser(&mut object, &["parser", "loadParser"])?,
            data: take_data(&mut object)?,
            progress_size: object
                .remove("progressSize")
                .as_ref()
                .and_then(Value::as_f64),
            extra: object,
        })
    }
}

/// Where an asset comes from: one file, or several to choose from.
#[derive(Clone, Debug)]
pub enum AssetSrc {
    /// May contain groups like `image.{webp,png}`.
    Url(String),
    File(Box<ResolvedSrc>),
    List(Vec<AssetSrc>),
}

impl AssetSrc {
    fn from_json(value: Value) -> Result<Self, AssetError> {
        match value {
            Value::String(url) => Ok(Self::Url(url)),
            Value::Object(object) => Ok(Self::File(Box::new(ResolvedSrc::from_object(object)?))),
            Value::Array(list) => {
                // Deeper lists have no meaning.
                let item = |value| match value {
                    Value::Array(inner) => inner
                        .into_iter()
                        .map(|value| match value {
                            Value::Array(_) => Err(malformed("src is nested too deeply")),
                            value => Self::from_json(value),
                        })
                        .collect::<Result<_, _>>()
                        .map(Self::List),
                    value => Self::from_json(value),
                };
                Ok(Self::List(
                    list.into_iter().map(item).collect::<Result<_, _>>()?,
                ))
            }
            _ => Err(malformed("src has to be a string, an object or a list")),
        }
    }
}

impl From<&str> for AssetSrc {
    fn from(url: &str) -> Self {
        Self::Url(url.to_owned())
    }
}

impl From<String> for AssetSrc {
    fn from(url: String) -> Self {
        Self::Url(url)
    }
}

impl From<ResolvedSrc> for AssetSrc {
    fn from(src: ResolvedSrc) -> Self {
        Self::File(Box::new(src))
    }
}

impl<T: Into<Self>> From<Vec<T>> for AssetSrc {
    fn from(list: Vec<T>) -> Self {
        Self::List(list.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Self>, const N: usize> From<[T; N]> for AssetSrc {
    fn from(list: [T; N]) -> Self {
        Self::List(list.into_iter().map(Into::into).collect())
    }
}

/// Describes an asset before a file is chosen for it. A plain string is both its alias and its source.
#[derive(Clone, Debug, Default)]
pub struct UnresolvedAsset {
    /// Names of the asset. If there are none, the sources are its names.
    pub alias: Vec<String>,
    /// Can be left out if the alias is known already.
    pub src: Option<AssetSrc>,
    pub data: Option<AssetData>,
    pub format: Option<String>,
    /// Id of the parser, if the URL does not show it.
    pub parser: Option<String>,
    /// Share of the asset in the progress, for example its size in bytes. 1 by default.
    pub progress_size: Option<f64>,
}

impl UnresolvedAsset {
    pub fn new(src: impl Into<AssetSrc>) -> Self {
        Self {
            src: Some(src.into()),
            ..Self::default()
        }
    }

    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        self.alias.push(alias.into());
        self
    }

    pub fn with_data(mut self, data: impl Into<AssetData>) -> Self {
        self.data = Some(data.into());
        self
    }

    pub fn with_parser(mut self, id: impl Into<String>) -> Self {
        self.parser = Some(id.into());
        self
    }

    pub fn with_format(mut self, format: impl Into<String>) -> Self {
        self.format = Some(format.into());
        self
    }

    pub fn with_progress_size(mut self, size: f64) -> Self {
        self.progress_size = Some(size);
        self
    }

    /// Reads an entry of a manifest.
    pub fn from_json(value: Value) -> Result<Self, AssetError> {
        match value {
            Value::Object(mut object) => Ok(Self {
                alias: match object.remove("alias") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::String(alias)) => vec![alias],
                    Some(Value::Array(list)) => list
                        .into_iter()
                        .map(|alias| match alias {
                            Value::String(alias) => Ok(alias),
                            _ => Err(malformed("an alias has to be a string")),
                        })
                        .collect::<Result<_, _>>()?,
                    Some(_) => return Err(malformed("an alias has to be a string")),
                },
                src: match object.remove("src") {
                    None | Some(Value::Null) => None,
                    Some(src) => Some(AssetSrc::from_json(src)?),
                },
                data: take_data(&mut object)?,
                format: take_text(&mut object, "format")?,
                parser: take_parser(&mut object, &["parser", "loadParser"])?,
                progress_size: object
                    .remove("progressSize")
                    .as_ref()
                    .and_then(Value::as_f64),
            }),
            value => Ok(Self::new(AssetSrc::from_json(value)?)),
        }
    }
}

impl From<&str> for UnresolvedAsset {
    fn from(src: &str) -> Self {
        Self::new(src).with_alias(src)
    }
}

impl From<String> for UnresolvedAsset {
    fn from(src: String) -> Self {
        Self::new(src.clone()).with_alias(src)
    }
}

impl From<&String> for UnresolvedAsset {
    fn from(src: &String) -> Self {
        Self::from(src.as_str())
    }
}

/// An alias and its source.
impl<S: Into<AssetSrc>> From<(&str, S)> for UnresolvedAsset {
    fn from((alias, src): (&str, S)) -> Self {
        Self::new(src).with_alias(alias)
    }
}

/// The file that was chosen for an asset.
#[derive(Clone, Debug, Default)]
pub struct ResolvedAsset {
    pub alias: Vec<String>,
    pub src: String,
    pub data: AssetData,
    pub format: Option<String>,
    pub resolution: Option<f64>,
    pub parser: Option<String>,
    pub progress_size: Option<f64>,
    pub extra: Map<String, Value>,
}

impl ResolvedAsset {
    pub fn new(src: impl Into<String>, data: AssetData) -> Self {
        let src = src.into();
        Self {
            alias: vec![src.clone()],
            src,
            data,
            ..Self::default()
        }
    }

    /// Weight of the asset in the progress.
    pub(super) fn weight(&self) -> f64 {
        self.progress_size
            .filter(|size| *size > 0.0 && size.is_finite())
            .unwrap_or(1.0)
    }
}

/// Assets that are loaded together.
#[derive(Clone, Debug, Default)]
pub struct AssetsBundle {
    pub name: String,
    pub assets: Vec<UnresolvedAsset>,
}

impl AssetsBundle {
    pub fn new<A: Into<UnresolvedAsset>>(
        name: impl Into<String>,
        assets: impl IntoIterator<Item = A>,
    ) -> Self {
        Self {
            name: name.into(),
            assets: assets.into_iter().map(Into::into).collect(),
        }
    }

    fn from_json(value: Value) -> Result<Self, AssetError> {
        let Value::Object(mut object) = value else {
            return Err(malformed("a bundle has to be an object"));
        };
        let Some(name) = take_text(&mut object, "name")? else {
            return Err(malformed("a bundle has no name"));
        };
        let assets = match object.remove("assets") {
            Some(Value::Array(list)) => list
                .into_iter()
                .map(UnresolvedAsset::from_json)
                .collect::<Result<_, _>>()?,
            Some(Value::Object(map)) => map
                .into_iter()
                .map(|(alias, value)| {
                    let mut asset = UnresolvedAsset::from_json(value)?;
                    if asset.alias.is_empty() {
                        asset.alias.push(alias);
                    }
                    Ok(asset)
                })
                .collect::<Result<_, AssetError>>()?,
            _ => {
                return Err(malformed(
                    "the assets of a bundle have to be a list or a map",
                ));
            }
        };
        Ok(Self { name, assets })
    }
}

/// All assets of an application.
#[derive(Clone, Debug, Default)]
pub struct AssetsManifest {
    pub bundles: Vec<AssetsBundle>,
}

impl AssetsManifest {
    /// Reads a manifest in the format of PixiJS.
    pub fn from_json(value: Value) -> Result<Self, AssetError> {
        let bundles = match value {
            Value::Object(mut object) => object.remove("bundles"),
            _ => None,
        };
        let Some(Value::Array(bundles)) = bundles else {
            return Err(malformed("there is no list of bundles"));
        };
        Ok(Self {
            bundles: bundles
                .into_iter()
                .map(AssetsBundle::from_json)
                .collect::<Result<_, _>>()?,
        })
    }
}

fn malformed(message: &str) -> AssetError {
    AssetError::invalid("manifest", message)
}

fn take_text(object: &mut Map<String, Value>, key: &str) -> Result<Option<String>, AssetError> {
    match object.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(malformed(&format!("{key} has to be a string"))),
    }
}

/// The first one wins. The second is the deprecated name.
fn take_parser(
    object: &mut Map<String, Value>,
    keys: &[&str],
) -> Result<Option<String>, AssetError> {
    let mut parser = None;
    for key in keys {
        let found = take_text(object, key)?;
        parser = parser.or(found);
    }
    Ok(parser)
}

fn take_data(object: &mut Map<String, Value>) -> Result<Option<AssetData>, AssetError> {
    match object.remove("data") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(data)) => Ok(Some(data.into())),
        Some(_) => Err(malformed("data has to be an object")),
    }
}
