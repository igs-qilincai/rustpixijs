// Ported from PixiJS v8.24.0 src/assets/resolver (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;
use std::rc::Rc;

use indexmap::IndexMap;
use serde_json::Value;

use super::parsers::ResolveCompressed;
use super::types::{AssetSrc, AssetsBundle, AssetsManifest, ResolvedAsset, ResolvedSrc};
use super::url::{
    encode_component, has_extension, is_data_url_of, retina_prefix, shorten, string_variations,
    url_extension,
};
use super::{AssetData, AssetError, UnresolvedAsset, path};

/// Reads what the name of a file says about it, such as its format.
pub trait ResolveParser {
    /// Parsers with a higher priority are asked first.
    fn priority(&self) -> i32 {
        -1
    }

    fn test(&self, url: &str) -> bool;

    fn parse(&self, url: &str) -> ResolvedSrc;
}

/// Which files to choose if an asset has several.
#[derive(Clone, Debug, Default)]
pub struct PreferOrder {
    /// Names of the parameters, most important first. By default their order in `params`.
    pub priority: Option<Vec<String>>,
    /// Values by the name of a property of the files, best first.
    pub params: IndexMap<String, Vec<Value>>,
}

impl PreferOrder {
    /// The usual preferences, formats before resolutions.
    pub fn new(formats: &[&str], resolutions: &[f64]) -> Self {
        Self::default()
            .with("format", formats.iter().copied())
            .with("resolution", resolutions.iter().copied())
    }

    pub fn with<V: Into<Value>>(mut self, name: &str, values: impl IntoIterator<Item = V>) -> Self {
        let values = values.into_iter().map(Into::into).collect();
        self.params.insert(name.to_owned(), values);
        self
    }

    pub fn with_priority(mut self, names: &[&str]) -> Self {
        self.priority = Some(names.iter().map(|name| (*name).to_owned()).collect());
        self
    }
}

type JoinIds = Rc<dyn Fn(&str, &str) -> String>;

/// How the names of assets in bundles are made, so that bundles can use the same names.
#[derive(Clone, Default)]
pub struct BundleIdentifier {
    /// Stands between the names of the bundle and the asset. `-` by default.
    pub connector: Option<String>,
    /// From the names of the bundle and the asset.
    pub create_bundle_asset_id: Option<JoinIds>,
    /// The name of the asset, from that of the bundle and the result of `create_bundle_asset_id`.
    pub extract_asset_id: Option<JoinIds>,
}

/// Finds the file for the name of an asset.
pub struct Resolver {
    parsers: Vec<Rc<dyn ResolveParser>>,
    assets: HashMap<String, Rc<[Rc<ResolvedAsset>]>>,
    /// The choices made so far.
    resolved: HashMap<String, Rc<ResolvedAsset>>,
    preferences: Vec<PreferOrder>,
    bundles: HashMap<String, Vec<String>>,
    bundle_identifier: BundleIdentifier,
    base_path: Option<String>,
    root_path: Option<String>,
    default_search_params: Option<String>,
    has_manifest: bool,
    /// Address of the application, see [`Platform::base_url`](super::Platform::base_url).
    page: String,
}

impl Default for Resolver {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl Resolver {
    /// A resolver without parsers.
    pub fn new(page: String) -> Self {
        Self {
            parsers: Vec::new(),
            assets: HashMap::new(),
            resolved: HashMap::new(),
            preferences: Vec::new(),
            bundles: HashMap::new(),
            bundle_identifier: BundleIdentifier::default(),
            base_path: None,
            root_path: None,
            default_search_params: None,
            has_manifest: false,
            page,
        }
    }

    pub(super) fn with_default_parsers(page: String) -> Self {
        let mut resolver = Self::new(page);
        resolver.add_parser(Rc::new(ResolveTexture));
        resolver.add_parser(Rc::new(ResolveCompressed));
        resolver.add_parser(Rc::new(ResolveJson));
        resolver.add_parser(Rc::new(ResolveSpritesheet));
        resolver
    }

    pub fn add_parser(&mut self, parser: Rc<dyn ResolveParser>) {
        let priority = parser.priority();
        let at = self
            .parsers
            .partition_point(|known| known.priority() >= priority);
        self.parsers.insert(at, parser);
    }

    /// Forgets everything except the parsers.
    pub fn reset(&mut self) {
        let parsers = std::mem::take(&mut self.parsers);
        let page = std::mem::take(&mut self.page);
        *self = Self::new(page);
        self.parsers = parsers;
    }

    /// Relative URLs that are added from now on refer to this path.
    pub fn set_base_path(&mut self, path: Option<String>) {
        self.base_path = path.filter(|path| !path.is_empty());
    }

    pub fn base_path(&self) -> Option<&str> {
        self.base_path.as_deref()
    }

    /// URLs that start with a slash and are added from now on refer to this path.
    pub fn set_root_path(&mut self, path: Option<String>) {
        self.root_path = path.filter(|path| !path.is_empty());
    }

    pub fn root_path(&self) -> Option<&str> {
        self.root_path.as_deref()
    }

    /// Appended to every URL that is added from now on, for example `version=2`.
    pub fn set_default_search_params(&mut self, params: impl Into<String>) {
        self.default_search_params = Some(params.into()).filter(|params| !params.is_empty());
    }

    /// Like [`Resolver::set_default_search_params`], with names and values that are escaped if needed.
    pub fn set_default_search_pairs<'a>(
        &mut self,
        pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) {
        let pairs: Vec<_> = pairs
            .into_iter()
            .map(|(name, value)| format!("{}={}", encode_component(name), encode_component(value)))
            .collect();
        self.set_default_search_params(pairs.join("&"));
    }

    /// Changes how the names of assets in bundles are made. What is `None` stays as it is.
    pub fn set_bundle_identifier(&mut self, options: BundleIdentifier) -> Result<(), AssetError> {
        let current = &mut self.bundle_identifier;
        current.connector = options.connector.or(current.connector.take());
        current.create_bundle_asset_id = options
            .create_bundle_asset_id
            .or(current.create_bundle_asset_id.take());
        current.extract_asset_id = options.extract_asset_id.or(current.extract_asset_id.take());
        if self.asset_id("foo", &self.bundle_asset_id("foo", "bar")) == "bar" {
            Ok(())
        } else {
            Err(AssetError::BundleIdentifier)
        }
    }

    fn connector(&self) -> &str {
        self.bundle_identifier.connector.as_deref().unwrap_or("-")
    }

    fn bundle_asset_id(&self, bundle: &str, asset: &str) -> String {
        match &self.bundle_identifier.create_bundle_asset_id {
            Some(create) => create(bundle, asset),
            None => format!("{bundle}{}{asset}", self.connector()),
        }
    }

    fn asset_id(&self, bundle: &str, id: &str) -> String {
        match &self.bundle_identifier.extract_asset_id {
            Some(extract) => extract(bundle, id),
            None => id.replacen(&format!("{bundle}{}", self.connector()), "", 1),
        }
    }

    /// Adds preferences. For each asset the first ones that know its format count, or else the first
    /// of all.
    pub fn prefer(&mut self, order: PreferOrder) {
        self.preferences.push(order);
        self.resolved.clear();
    }

    /// Adds preferences, or replaces those that were added as number `at`. Returns their number.
    pub(super) fn prefer_at(&mut self, at: Option<usize>, order: PreferOrder) -> usize {
        match at.and_then(|at| self.preferences.get_mut(at)) {
            Some(known) => *known = order,
            None => self.preferences.push(order),
        }
        self.resolved.clear();
        at.unwrap_or(self.preferences.len() - 1)
    }

    /// The names under which an asset is added.
    pub fn aliases(asset: &UnresolvedAsset) -> Vec<String> {
        fn name(src: &AssetSrc) -> String {
            match src {
                AssetSrc::Url(url) => url.clone(),
                AssetSrc::File(file) => file.src.clone(),
                AssetSrc::List(list) => list.iter().map(name).collect::<Vec<_>>().join(","),
            }
        }
        if !asset.alias.is_empty() {
            return asset.alias.clone();
        }
        match &asset.src {
            Some(AssetSrc::List(list)) => list.iter().map(name).collect(),
            Some(src) => vec![name(src)],
            None => Vec::new(),
        }
    }

    /// Forgets a name. With `asset` only if it stands for exactly this one.
    pub fn remove_alias(&mut self, alias: &str, asset: Option<&Rc<ResolvedAsset>>) {
        let is_other = asset.is_some_and(|asset| {
            !self
                .resolved
                .get(alias)
                .is_some_and(|known| Rc::ptr_eq(known, asset))
        });
        if !is_other && self.assets.remove(alias).is_some() {
            self.resolved.remove(alias);
        }
    }

    pub fn add_manifest(&mut self, manifest: AssetsManifest) {
        if self.has_manifest {
            log::warn!("[Resolver] there is a manifest already, it is overwritten");
        }
        self.has_manifest = true;
        for bundle in manifest.bundles {
            self.add_bundle(bundle);
        }
    }

    /// Adds the assets of a bundle, each under its own name and one that contains that of the bundle.
    pub fn add_bundle(&mut self, bundle: AssetsBundle) {
        let mut names = Vec::new();
        for mut asset in bundle.assets {
            asset.alias = Self::aliases(&asset);
            let ids: Vec<_> = asset
                .alias
                .iter()
                .map(|alias| self.bundle_asset_id(&bundle.name, alias))
                .collect();
            asset.alias.extend(ids.iter().cloned());
            names.extend(ids);
            self.add(asset);
        }
        self.bundles.insert(bundle.name, names);
    }

    /// Adds an asset. Its files are chosen when it is resolved.
    pub fn add(&mut self, asset: impl Into<UnresolvedAsset>) {
        let asset = asset.into();
        let aliases = Self::aliases(&asset);
        for alias in &aliases {
            if self.has_key(alias) {
                log::warn!("[Resolver] already has key: {} overwriting", shorten(alias));
            }
        }

        enum Source {
            Url(String),
            File(Box<ResolvedSrc>),
        }
        fn flatten(src: AssetSrc, expand: bool, sources: &mut Vec<Source>) {
            match src {
                AssetSrc::Url(url) if expand => {
                    sources.extend(string_variations(&url).into_iter().map(Source::Url));
                }
                AssetSrc::Url(url) => sources.push(Source::Url(url)),
                AssetSrc::File(file) => sources.push(Source::File(file)),
                AssetSrc::List(list) => {
                    for src in list {
                        flatten(src, false, sources);
                    }
                }
            }
        }
        let mut sources = Vec::new();
        match asset.src {
            Some(AssetSrc::List(list)) => {
                for src in list {
                    flatten(src, true, &mut sources);
                }
            }
            Some(src) => flatten(src, true, &mut sources),
            None => {}
        }

        // As in PixiJS, what one file states also holds for those after it.
        let (mut data, mut format, mut parser) = (asset.data, asset.format, asset.parser);
        let mut files: Vec<Rc<ResolvedAsset>> = Vec::with_capacity(sources.len());
        for source in sources {
            let mut file = match source {
                Source::Url(url) => self.parse_url(url),
                Source::File(file) => {
                    data = file.data.clone().or(data);
                    format = file.format.clone().or(format);
                    parser = file.parser.clone().or(parser);
                    let file = *file;
                    let mut known = self.parse_url(file.src.clone());
                    known.extra.extend(file.extra);
                    ResolvedSrc {
                        src: file.src,
                        format: file.format.or(known.format),
                        resolution: file.resolution.or(known.resolution),
                        parser: file.parser.or(known.parser),
                        data: file.data.or(known.data),
                        progress_size: file.progress_size.or(known.progress_size),
                        extra: known.extra,
                    }
                }
            };
            file.format = format.clone().or(file.format);
            file.parser = parser.clone().or(file.parser);
            file.progress_size = asset.progress_size.or(file.progress_size);
            files.push(Rc::new(self.build(file, aliases.clone(), data.as_ref())));
        }
        let files: Rc<[_]> = files.into();
        for alias in aliases {
            self.resolved.remove(&alias);
            self.assets.insert(alias, files.clone());
        }
    }

    fn parse_url(&self, url: String) -> ResolvedSrc {
        match self.parsers.iter().find(|parser| parser.test(&url)) {
            Some(parser) => parser.parse(&url),
            None => ResolvedSrc::new(url),
        }
    }

    fn build(
        &self,
        file: ResolvedSrc,
        aliases: Vec<String>,
        defaults: Option<&AssetData>,
    ) -> ResolvedAsset {
        let mut src = file.src;
        if self.base_path.is_some() || self.root_path.is_some() {
            let (base, root) = (self.base_path.as_deref(), self.root_path.as_deref());
            src = path::to_absolute(&src, base, root, &self.page);
        }
        if let Some(params) = &self.default_search_params {
            let is_embedded = ["data:", "blob:"]
                .iter()
                .any(|protocol| path::strip_prefix_ignoring_case(&src, protocol).is_some());
            if !is_embedded {
                src.push(if src.contains('?') { '&' } else { '?' });
                src.push_str(params);
            }
        }
        let mut data = defaults.cloned().unwrap_or_default();
        if let Some(own) = &file.data {
            data.merge(own);
        }
        let format = file
            .format
            .unwrap_or_else(|| format_of(&src, url_extension(&src)));
        ResolvedAsset {
            alias: aliases,
            src,
            data,
            format: Some(format),
            resolution: file.resolution,
            parser: file.parser,
            progress_size: file.progress_size,
            extra: file.extra,
        }
    }

    /// Chooses the files of a bundle, by the names of the assets. `None` if there is no such bundle.
    pub fn resolve_bundle(&mut self, bundle: &str) -> Option<IndexMap<String, Rc<ResolvedAsset>>> {
        let names = self.bundles.get(bundle)?.clone();
        let mut assets = IndexMap::with_capacity(names.len());
        for name in names {
            let asset = self.resolve(&name);
            assets.insert(self.asset_id(bundle, &name), asset);
        }
        Some(assets)
    }

    /// The URL of the file that is chosen for an asset.
    pub fn resolve_url(&mut self, key: &str) -> String {
        self.resolve(key).src.clone()
    }

    /// Chooses the file for an asset. Unknown names are taken for URLs.
    pub fn resolve(&mut self, key: &str) -> Rc<ResolvedAsset> {
        if let Some(asset) = self.resolved.get(key) {
            return asset.clone();
        }
        let choice = self.assets.get(key).and_then(|files| self.choose(files));
        let asset = choice.unwrap_or_else(|| {
            let aliases = vec![key.to_owned()];
            Rc::new(self.build(ResolvedSrc::new(key), aliases, None))
        });
        self.resolved.insert(key.to_owned(), asset.clone());
        asset
    }

    /// All choices for this asset. A bundle's short alias may now refer to a different bundle.
    pub(super) fn choices(&self, asset: &Rc<ResolvedAsset>) -> Option<&[Rc<ResolvedAsset>]> {
        asset.alias.iter().find_map(|alias| {
            let files = self.assets.get(alias)?;
            (files.len() > 1 && files.iter().any(|file| Rc::ptr_eq(file, asset)))
                .then_some(files.as_ref())
        })
    }

    fn choose(&self, files: &[Rc<ResolvedAsset>]) -> Option<Rc<ResolvedAsset>> {
        let known = files.iter().find_map(|file| {
            let format = file.format.as_deref()?;
            self.preferences.iter().find(|order| {
                let formats = order.params.get("format");
                formats.is_some_and(|formats| formats.iter().any(|value| value == format))
            })
        });
        let mut files: Vec<_> = files.iter().collect();
        if let Some(order) = known.or(self.preferences.first()) {
            let by_order = order.params.keys();
            let names: Vec<_> = match &order.priority {
                Some(names) => names.iter().collect(),
                None => by_order.collect(),
            };
            for name in names {
                for value in order.params.get(name).into_iter().flatten() {
                    let fitting: Vec<_> = files
                        .iter()
                        .copied()
                        .filter(|file| file.has(name, value))
                        .collect();
                    if !fitting.is_empty() {
                        files = fitting;
                    }
                }
            }
        }
        files.first().map(|file| Rc::clone(file))
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.assets.contains_key(key)
    }

    pub fn has_bundle(&self, name: &str) -> bool {
        self.bundles.contains_key(name)
    }
}

impl ResolvedAsset {
    /// Whether a property has a certain value, as preferences compare them.
    fn has(&self, name: &str, value: &Value) -> bool {
        let is_text =
            |text: Option<&str>| text.is_some_and(|text| !text.is_empty() && value == text);
        let is_number = |number: Option<f64>| {
            number.is_some_and(|number| number != 0.0 && value.as_f64() == Some(number))
        };
        match name {
            "format" => is_text(self.format.as_deref()),
            "src" => is_text(Some(&self.src)),
            "parser" => is_text(self.parser.as_deref()),
            "resolution" => is_number(self.resolution),
            "progressSize" => is_number(self.progress_size),
            _ => match self.extra.get(name) {
                Some(Value::Number(number)) => is_number(number.as_f64()),
                Some(Value::String(text)) => is_text(Some(text)),
                Some(Value::Bool(true)) => *value == true,
                _ => false,
            },
        }
    }
}

/// The format that a parser found, except for data URLs, which can be megabytes long.
fn format_of(url: &str, format: &str) -> String {
    let format = match url.strip_prefix("data:") {
        Some(rest) => {
            let mime = rest.split([';', ',']).next().unwrap_or_default();
            mime.rsplit('/').next().unwrap_or_default()
        }
        None => format,
    };
    format.to_owned()
}

fn parse_name(url: &str, format: &str) -> ResolvedSrc {
    ResolvedSrc {
        format: Some(format_of(url, format)),
        resolution: Some(retina_prefix(url).unwrap_or(1.0)),
        ..ResolvedSrc::new(url)
    }
}

pub(super) const IMAGE_EXTENSIONS: [&str; 5] = [".jpeg", ".jpg", ".png", ".webp", ".avif"];
pub(super) const IMAGE_MIMES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "image/avif"];

/// Images such as `image@2x.png`.
struct ResolveTexture;

impl ResolveParser for ResolveTexture {
    fn test(&self, url: &str) -> bool {
        is_data_url_of(url, &IMAGE_MIMES) || has_extension(url, &IMAGE_EXTENSIONS)
    }

    fn parse(&self, url: &str) -> ResolvedSrc {
        parse_name(url, url.rsplit('.').next().unwrap_or_default())
    }
}

/// Other JSON files with a resolution in their name.
struct ResolveJson;

impl ResolveParser for ResolveJson {
    fn priority(&self) -> i32 {
        -2
    }

    fn test(&self, url: &str) -> bool {
        url.ends_with(".json") && retina_prefix(url).is_some()
    }

    fn parse(&self, url: &str) -> ResolvedSrc {
        parse_name(url, url.rsplit('.').next().unwrap_or_default())
    }
}

// Ported from src/spritesheet/spritesheetAsset.ts
const SPRITESHEET_FORMATS: [&str; 16] = [
    "jpg", "png", "jpeg", "avif", "webp", "basis", "etc2", "bc7", "bc6h", "bc5", "bc4", "bc3",
    "bc2", "bc1", "eac", "astc",
];

/// Spritesheets that name the format of their image, such as `sheet@2x.webp.json`.
struct ResolveSpritesheet;

impl ResolveParser for ResolveSpritesheet {
    fn test(&self, url: &str) -> bool {
        if url.starts_with("data:") {
            return false;
        }
        let path = url.split('?').next().unwrap_or_default();
        let mut parts = path.rsplit('.');
        parts.next() == Some("json")
            && parts
                .next()
                .is_some_and(|format| SPRITESHEET_FORMATS.contains(&format))
    }

    fn parse(&self, url: &str) -> ResolvedSrc {
        parse_name(url, url.rsplit('.').nth(1).unwrap_or_default())
    }
}
