// Ported from PixiJS v8.24.0 src/assets/cache (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;
use std::rc::Rc;

use indexmap::IndexMap;

use super::Asset;
use super::url::shorten;

/// Adds names for the parts of an asset, such as the images of a spritesheet.
pub trait CacheParser {
    fn test(&self, asset: &Asset) -> bool;

    /// Everything to store for an asset that was loaded under `keys`, which are not added by themselves.
    fn cacheable_assets(&self, keys: &[String], asset: &Asset) -> IndexMap<String, Asset>;
}

/// The names that were added together.
struct Group {
    keys: Vec<String>,
    cache_keys: Vec<String>,
}

/// Everything that is loaded, by its names.
#[derive(Default)]
pub struct Cache {
    parsers: Vec<Rc<dyn CacheParser>>,
    assets: HashMap<String, Asset>,
    groups: HashMap<String, Rc<Group>>,
}

impl Cache {
    pub fn add_parser(&mut self, parser: Rc<dyn CacheParser>) {
        self.parsers.push(parser);
    }

    /// Forgets everything except the parsers. Textures stay in the library.
    pub fn reset(&mut self) {
        self.assets.clear();
        self.groups.clear();
    }

    pub fn has(&self, key: &str) -> bool {
        self.assets.contains_key(key)
    }

    pub fn get(&self, key: &str) -> Option<&Asset> {
        self.assets.get(key)
    }

    pub fn len(&self) -> usize {
        self.assets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.assets.is_empty()
    }

    /// Stores an asset under all of the keys.
    pub fn set(&mut self, keys: &[String], asset: &Asset) {
        let parser = self.parsers.iter().find(|parser| parser.test(asset));
        let assets = match parser {
            Some(parser) => parser.cacheable_assets(keys, asset),
            None => keys
                .iter()
                .map(|key| (key.clone(), asset.clone()))
                .collect(),
        };
        let group = Rc::new(Group {
            keys: keys.to_vec(),
            cache_keys: assets.keys().cloned().collect(),
        });
        for key in keys {
            self.groups.insert(key.clone(), group.clone());
        }
        for (key, asset) in assets {
            let is_other = self
                .assets
                .get(&key)
                .is_some_and(|known| !known.same_as(&asset));
            if is_other {
                log::warn!("[Cache] already has key: {}", shorten(&key));
            }
            self.assets.insert(key, asset);
        }
    }

    /// Forgets the asset with all of its names, and what was stored with it.
    pub fn remove(&mut self, key: &str) {
        let Some(group) = self.groups.get(key).cloned() else {
            log::warn!("[Assets] asset {} was not found in the cache", shorten(key));
            return;
        };
        for key in &group.cache_keys {
            self.assets.remove(key);
        }
        for key in &group.keys {
            self.groups.remove(key);
        }
    }

    /// Move matching assets out so a custom destructor can use the cache again.
    pub(super) fn remove_if(&mut self, mut test: impl FnMut(&Asset) -> bool) -> Vec<Asset> {
        let removed = self
            .assets
            .extract_if(|_, asset| test(asset))
            .map(|(_, asset)| asset)
            .collect();
        let assets = &self.assets;
        self.groups
            .retain(|_, group| group.cache_keys.iter().any(|key| assets.contains_key(key)));
        removed
    }
}

/// Numbers several textures of one file: `name`, `name2`, `name3`.
pub(super) struct CacheTextures;

impl CacheParser for CacheTextures {
    fn test(&self, asset: &Asset) -> bool {
        matches!(asset, Asset::Textures(_))
    }

    fn cacheable_assets(&self, keys: &[String], asset: &Asset) -> IndexMap<String, Asset> {
        let Asset::Textures(textures) = asset else {
            return IndexMap::new();
        };
        let mut assets = IndexMap::new();
        for key in keys {
            for (index, texture) in textures.iter().enumerate() {
                let name = match index {
                    0 => key.clone(),
                    _ => format!("{key}{}", index + 1),
                };
                assets.insert(name, Asset::Texture(texture.clone()));
            }
        }
        assets
    }
}
