use std::any::{Any, TypeId};
use std::cell::{Ref, RefCell, RefMut};

use super::{NodeId, TextureLibrary};

/// Data that many views share, such as a font library or a glyph atlas.
///
/// The crate that needs a resource defines it. The core only knows this trait.
pub trait SharedResource: Any {
    /// Has to change when views that used the resource need to run again. Merely borrowing the
    /// resource mutably is no change, so only the resource itself can tell.
    ///
    /// It may only change outside of a frame, during `onRender` and in [`SharedResource::maintain`].
    fn version(&self) -> u64 {
        0
    }

    /// The only place where the resource may move or remove what views refer to, apart from changes
    /// the application makes itself.
    ///
    /// The core calls it once per frame, after `onRender` and before it looks for changed views. The
    /// views that used the resource therefore run in the same frame if the version changes.
    fn maintain(&mut self, _ctx: &mut MaintainContext<'_>) {}
}

/// What [`SharedResource::maintain`] can use.
pub struct MaintainContext<'a> {
    pub textures: &'a mut TextureLibrary,
    /// The other resources. The one being maintained is reported as in use.
    pub resources: &'a Resources,
    node_exists: &'a dyn Fn(NodeId) -> bool,
}

impl MaintainContext<'_> {
    /// Whether the scene still has the node, for resources that keep data per node.
    pub fn node_exists(&self, node: NodeId) -> bool {
        (self.node_exists)(node)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceError {
    #[error("the scene has no resource {0}")]
    Missing(&'static str),
    #[error("resource {0} is already borrowed")]
    InUse(&'static str),
}

/// Identifies a resource by its type.
#[derive(Clone, Copy, Debug)]
pub struct ResourceKey {
    id: TypeId,
    name: &'static str,
}

impl ResourceKey {
    pub fn of<T: SharedResource>() -> Self {
        Self {
            id: TypeId::of::<T>(),
            name: std::any::type_name::<T>(),
        }
    }

    pub const fn name(&self) -> &'static str {
        self.name
    }
}

impl PartialEq for ResourceKey {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for ResourceKey {}

/// Differs whenever the resource was replaced or reported another version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceVersion {
    insertion: u64,
    version: u64,
}

struct Entry {
    key: ResourceKey,
    insertion: u64,
    value: RefCell<Box<dyn SharedResource>>,
}

/// The shared resources of a scene, one per type.
///
/// Different resources can be borrowed at the same time, also mutably. Borrowing one twice is an error.
#[derive(Default)]
pub struct Resources {
    entries: Vec<Entry>,
    insertions: u64,
}

impl Resources {
    /// Adds a resource and returns the one of the same type that it replaces. Views that used that one,
    /// or missed it, run again.
    pub fn insert<T: SharedResource>(&mut self, resource: T) -> Option<T> {
        let previous = self.remove::<T>();
        self.insertions += 1;
        self.entries.push(Entry {
            key: ResourceKey::of::<T>(),
            insertion: self.insertions,
            value: RefCell::new(Box::new(resource)),
        });
        previous
    }

    pub fn remove<T: SharedResource>(&mut self) -> Option<T> {
        let key = ResourceKey::of::<T>();
        let index = self.entries.iter().position(|entry| entry.key == key)?;
        let resource: Box<dyn Any> = self.entries.remove(index).value.into_inner();
        resource.downcast().ok().map(|resource| *resource)
    }

    pub fn get<T: SharedResource>(&self) -> Result<Ref<'_, T>, ResourceError> {
        let key = ResourceKey::of::<T>();
        let value = self
            .entry(key)?
            .value
            .try_borrow()
            .map_err(|_| ResourceError::InUse(key.name))?;
        Ref::filter_map(value, |resource| {
            let resource: &dyn Any = &**resource;
            resource.downcast_ref()
        })
        .map_err(|_| ResourceError::Missing(key.name))
    }

    pub fn get_mut<T: SharedResource>(&self) -> Result<RefMut<'_, T>, ResourceError> {
        let key = ResourceKey::of::<T>();
        let value = self
            .entry(key)?
            .value
            .try_borrow_mut()
            .map_err(|_| ResourceError::InUse(key.name))?;
        RefMut::filter_map(value, |resource| {
            let resource: &mut dyn Any = &mut **resource;
            resource.downcast_mut()
        })
        .map_err(|_| ResourceError::Missing(key.name))
    }

    /// The version to compare with later. `None` if there is no such resource or it is borrowed mutably.
    pub fn version(&self, key: ResourceKey) -> Option<ResourceVersion> {
        let entry = self.entry(key).ok()?;
        Some(ResourceVersion {
            insertion: entry.insertion,
            version: entry.value.try_borrow().ok()?.version(),
        })
    }

    pub fn keys(&self) -> impl Iterator<Item = ResourceKey> {
        self.entries.iter().map(|entry| entry.key)
    }

    /// Lets every resource clean up, in the order in which they were added.
    pub fn maintain(&self, textures: &mut TextureLibrary, node_exists: &dyn Fn(NodeId) -> bool) {
        for entry in &self.entries {
            if let Ok(mut resource) = entry.value.try_borrow_mut() {
                resource.maintain(&mut MaintainContext {
                    textures,
                    resources: self,
                    node_exists,
                });
            }
        }
    }

    fn entry(&self, key: ResourceKey) -> Result<&Entry, ResourceError> {
        self.entries
            .iter()
            .find(|entry| entry.key == key)
            .ok_or(ResourceError::Missing(key.name))
    }
}

/// Lends resources to a view and remembers which ones it asked for, so that the view runs again when
/// one of them changes.
pub struct TrackedResources<'a> {
    table: &'a Resources,
    used: RefCell<UsedKeys>,
}

/// Every changed view gets a list of its own, which allocates only for an unusual number of resources.
#[derive(Default)]
struct UsedKeys {
    first: [Option<ResourceKey>; 4],
    others: Vec<ResourceKey>,
}

impl UsedKeys {
    fn add(&mut self, key: ResourceKey) {
        for slot in &mut self.first {
            match slot {
                Some(used) if *used == key => return,
                Some(_) => {}
                None => {
                    *slot = Some(key);
                    return;
                }
            }
        }
        if !self.others.contains(&key) {
            self.others.push(key);
        }
    }
}

impl<'a> TrackedResources<'a> {
    pub(super) fn new(table: &'a Resources) -> Self {
        Self {
            table,
            used: RefCell::default(),
        }
    }

    pub fn get<T: SharedResource>(&self) -> Result<Ref<'a, T>, ResourceError> {
        self.track(ResourceKey::of::<T>());
        self.table.get()
    }

    pub fn get_mut<T: SharedResource>(&self) -> Result<RefMut<'a, T>, ResourceError> {
        self.track(ResourceKey::of::<T>());
        self.table.get_mut()
    }

    /// The version of a resource, `None` if it is missing or borrowed mutably.
    pub fn version<T: SharedResource>(&self) -> Option<ResourceVersion> {
        self.track(ResourceKey::of::<T>());
        self.table.version(ResourceKey::of::<T>())
    }

    /// In the order of the first use.
    pub(super) fn into_used(self) -> impl Iterator<Item = ResourceKey> {
        let UsedKeys { first, others } = self.used.into_inner();
        first.into_iter().flatten().chain(others)
    }

    fn track(&self, key: ResourceKey) {
        self.used.borrow_mut().add(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[derive(Debug, PartialEq)]
    struct Fonts(u64);

    impl SharedResource for Fonts {
        fn version(&self) -> u64 {
            self.0
        }
    }

    #[derive(Debug, PartialEq)]
    struct Atlas(u32);

    impl SharedResource for Atlas {
        fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
            assert!(ctx.resources.get_mut::<Self>().is_err());
            self.0 = ctx
                .resources
                .get::<Fonts>()
                .map_or(0, |fonts| fonts.0 as u32);
        }
    }

    #[test]
    fn lends_several_resources_at_once_but_none_twice() {
        let mut table = Resources::default();
        table.insert(Fonts(1));
        table.insert(Atlas(7));

        let mut fonts = table.get_mut::<Fonts>().unwrap();
        let mut atlas = table.get_mut::<Atlas>().unwrap();
        fonts.0 += 1;
        atlas.0 += 1;
        assert!(matches!(table.get::<Fonts>(), Err(ResourceError::InUse(_))));
        assert!(matches!(
            table.get_mut::<Fonts>(),
            Err(ResourceError::InUse(_))
        ));
        assert_eq!(table.version(ResourceKey::of::<Fonts>()), None);
        drop((fonts, atlas));

        assert_eq!(*table.get::<Fonts>().unwrap(), Fonts(2));
        assert_eq!(table.remove::<Atlas>(), Some(Atlas(8)));
        assert!(matches!(
            table.get::<Atlas>(),
            Err(ResourceError::Missing(_))
        ));
    }

    #[test]
    fn only_the_resource_itself_and_a_replacement_change_the_version() {
        let mut table = Resources::default();
        let key = ResourceKey::of::<Fonts>();
        assert_eq!(table.version(key), None);
        table.insert(Fonts(1));
        let first = table.version(key);
        drop(table.get_mut::<Fonts>());
        assert_eq!(table.version(key), first);

        table.get_mut::<Fonts>().unwrap().0 = 2;
        let second = table.version(key);
        assert_ne!(second, first);

        assert_eq!(table.insert(Fonts(2)), Some(Fonts(2)));
        assert_ne!(table.version(key), second);
    }

    #[test]
    fn maintenance_can_use_the_other_resources() {
        let mut table = Resources::default();
        table.insert(Fonts(5));
        table.insert(Atlas(0));
        table.maintain(&mut TextureLibrary::default(), &|_| true);
        assert_eq!(*table.get::<Atlas>().unwrap(), Atlas(5));
    }

    #[test]
    fn asking_for_a_resource_is_remembered_even_if_it_is_missing() {
        let table = Resources::default();
        let tracked = TrackedResources::new(&table);
        assert!(tracked.get::<Fonts>().is_err());
        assert!(tracked.get_mut::<Fonts>().is_err());
        assert!(tracked.into_used().eq([ResourceKey::of::<Fonts>()]));
    }

    #[test]
    fn any_number_of_resources_is_remembered_once_each() {
        struct Numbered<const N: usize>;
        impl<const N: usize> SharedResource for Numbered<N> {}

        let table = Resources::default();
        let tracked = TrackedResources::new(&table);
        macro_rules! use_all {
            ($($number:literal)*) => {{
                $(assert!(tracked.get::<Numbered<$number>>().is_err());)*
                $(assert_eq!(tracked.version::<Numbered<$number>>(), None);)*
                [$(ResourceKey::of::<Numbered<$number>>()),*]
            }};
        }
        let keys = use_all!(1 2 3 4 5 6 7);
        assert!(tracked.into_used().eq(keys));
    }
}
