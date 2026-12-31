//! Textures of the library that are drawn into for a short time and used again.
//!
//! Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/TexturePool.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;

use rpixi_core::interface::{
    SamplerStyle, ScaleMode, Texture, TextureDescriptor, TextureError, TextureFormat, TextureFrame,
    TextureId, TextureLibrary,
};
use rpixi_core::shapes::Rectangle;

use super::screens::{ScreenSizes, covering};
use crate::owner::PerOwner;

/// What a texture is needed for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoolRequest {
    /// In logical units.
    pub width: f32,
    /// In logical units.
    pub height: f32,
    /// Pixels per logical unit.
    pub resolution: f32,
    pub antialias: bool,
    pub generate_mipmaps: bool,
    /// `None` takes the default of the pool.
    pub format: Option<TextureFormat>,
    /// `None` takes the default of the pool.
    pub scale_mode: Option<ScaleMode>,
}

impl PoolRequest {
    pub const fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            resolution: 1.0,
            antialias: false,
            generate_mipmaps: false,
            format: None,
            scale_mode: None,
        }
    }
}

/// Textures with the same key can replace each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    width: u32,
    height: u32,
    antialias: bool,
    generate_mipmaps: bool,
    format: TextureFormat,
    scale_mode: ScaleMode,
}

/// The textures of the pool in one library.
#[derive(Default)]
struct Textures {
    /// Those that nobody uses.
    buckets: HashMap<Key, Vec<TextureId>>,
    /// All of them with the style they were created with.
    known: HashMap<TextureId, (Key, SamplerStyle)>,
}

type EvictListener = Box<dyn FnMut(&TextureLibrary, &[TextureId])>;

/// Lends textures that only exist on the GPU. They are larger than requested, so that a few sizes are enough for
/// everything: powers of two, or the size of a screen.
///
/// The content of a lent texture is undefined, so whoever draws into it first has to clear it.
pub struct TexturePool {
    /// For everything that requests do not say.
    defaults: TextureDescriptor,
    textures: PerOwner<Textures>,
    screens: ScreenSizes,
    on_evict: Option<EvictListener>,
}

impl Default for TexturePool {
    fn default() -> Self {
        Self::new(TextureDescriptor::new(1, 1))
    }
}

impl TexturePool {
    /// Textures get the format, style and alpha mode of `defaults` if a request does not say something else.
    pub fn new(defaults: TextureDescriptor) -> Self {
        Self {
            defaults,
            textures: PerOwner::default(),
            screens: ScreenSizes::default(),
            on_evict: None,
        }
    }

    /// Calls `listener` with textures right before the pool destroys them.
    pub fn on_evict(&mut self, listener: impl FnMut(&TextureLibrary, &[TextureId]) + 'static) {
        self.on_evict = Some(Box::new(listener));
    }

    /// Turns to the textures in a library.
    fn select(&mut self, library: &mut TextureLibrary) {
        if self.textures.select(library.id(), || library.watch()) {
            _ = self.textures.orphans().count();
            // Screens could have changed since it was used.
            self.prune(library);
        }
    }

    /// Lends a texture with a frame of the requested size.
    pub fn optimal_texture(
        &mut self,
        library: &mut TextureLibrary,
        request: &PoolRequest,
    ) -> Result<Texture, TextureError> {
        let (width, height) = self.optimal_size(request.width, request.height, request.resolution);
        self.texture(library, width, height, request)
    }

    /// Lends a texture that covers the same area as another one, with another resolution. The same coordinates then lead
    /// to the same place in both.
    pub fn aligned_texture(
        &mut self,
        library: &mut TextureLibrary,
        texture: &Texture,
        resolution: f32,
        format: Option<TextureFormat>,
    ) -> Result<Texture, TextureError> {
        let (size, frame) = Self::measure(library, texture)?;
        let request = PoolRequest {
            resolution,
            format,
            ..PoolRequest::new(frame.width, frame.height)
        };
        let [width, height] = size.map(|length| covering(length, resolution));
        self.texture(library, width, height, &request)
    }

    /// Lends a texture with the size and resolution of another one.
    pub fn same_size_texture(
        &mut self,
        library: &mut TextureLibrary,
        texture: &Texture,
        antialias: bool,
    ) -> Result<Texture, TextureError> {
        let (_, frame) = Self::measure(library, texture)?;
        let source = library.get(texture.source());
        let resolution = source.map_or(1.0, |source| source.descriptor().resolution);
        let request = PoolRequest {
            resolution,
            antialias,
            ..PoolRequest::new(frame.width, frame.height)
        };
        self.optimal_texture(library, &request)
    }

    /// The size of a source in logical units, and the frame in it.
    fn measure(
        library: &TextureLibrary,
        texture: &Texture,
    ) -> Result<([f32; 2], Rectangle), TextureError> {
        let id = texture.source();
        let size = library.size(id).ok_or(TextureError::Unknown(id))?;
        let whole = Rectangle::new(0.0, 0.0, size.x, size.y);
        let frame = texture.frame().frame.unwrap_or(whole);
        Ok(([size.x, size.y], frame))
    }

    /// Width and height in pixels of the texture that a request of this size gets.
    pub fn optimal_size(&self, width: f32, height: f32, resolution: f32) -> (u32, u32) {
        let (width, height) = (covering(width, resolution), covering(height, resolution));
        self.screens.optimal_size(width, height, resolution)
    }

    fn texture(
        &mut self,
        library: &mut TextureLibrary,
        width: u32,
        height: u32,
        request: &PoolRequest,
    ) -> Result<Texture, TextureError> {
        let resolution = request.resolution;
        if !(resolution.is_finite() && resolution > 0.0) {
            return Err(TextureError::Resolution(resolution));
        }
        let format = request.format.unwrap_or(self.defaults.format);
        let default_mode = self.defaults.style.mag_filter;
        let key = Key {
            width,
            height,
            antialias: request.antialias,
            generate_mipmaps: request.generate_mipmaps,
            format,
            scale_mode: request.scale_mode.unwrap_or(default_mode),
        };
        self.select(library);
        let bucket = self.textures.buckets.entry(key).or_default();
        // Someone else could have destroyed it.
        let known = std::iter::from_fn(|| bucket.pop()).find(|id| library.contains(*id));
        let id = match known {
            Some(id) => id,
            None => {
                let id = self.create_texture(library, width, height, request)?;
                let style = library.get(id).map(|source| source.descriptor().style);
                let entry = (key, style.unwrap_or_default());
                self.textures.known.insert(id, entry);
                id
            }
        };
        library.set_resolution(id, resolution)?;
        let frame = TextureFrame {
            frame: Some(Rectangle::new(0.0, 0.0, request.width, request.height)),
            ..TextureFrame::default()
        };
        Ok(Texture::new(id, frame))
    }

    /// Creates a texture of exactly this size in pixels, which does not belong to the pool.
    pub fn create_texture(
        &self,
        library: &mut TextureLibrary,
        width: u32,
        height: u32,
        request: &PoolRequest,
    ) -> Result<TextureId, TextureError> {
        let mut style = self.defaults.style;
        if let Some(scale_mode) = request.scale_mode {
            style.mag_filter = scale_mode;
            style.min_filter = scale_mode;
            style.mipmap_filter = scale_mode;
        }
        let mip_level_count = if request.generate_mipmaps {
            width.max(height).max(1).ilog2() + 1
        } else {
            1
        };
        library.create_target(TextureDescriptor {
            label: "pool".to_owned(),
            width,
            height,
            resolution: 1.0,
            format: request.format.unwrap_or(self.defaults.format),
            mip_level_count,
            generate_mipmaps: request.generate_mipmaps,
            antialias: request.antialias,
            style,
            ..self.defaults.clone()
        })
    }

    /// Takes a texture back, so that it can be lent again. `reset_style` undoes changes of its style. Returns `false` if
    /// it does not belong to the pool, which then does nothing.
    pub fn return_texture(
        &mut self,
        library: &mut TextureLibrary,
        id: TextureId,
        reset_style: bool,
    ) -> bool {
        self.select(library);
        let Some((key, style)) = self.textures.known.get(&id).copied() else {
            return false;
        };
        if reset_style {
            _ = library.set_style(id, style);
        }
        match self.textures.buckets.get_mut(&key) {
            Some(bucket) => {
                // Lending it to two at once would mix up their contents.
                if !bucket.contains(&id) {
                    bucket.push(id);
                }
            }
            // No request can get this size any more.
            None => self.drop_textures(library, &[id], true),
        }
        true
    }

    /// Tells the pool the size of a screen in pixels, for textures that cover it. `owner` identifies the screen.
    pub fn set_screen_size(
        &mut self,
        library: &mut TextureLibrary,
        owner: u64,
        width: u32,
        height: u32,
        resolution: f32,
    ) {
        self.select(library);
        if self.screens.set(owner, width, height, resolution) {
            self.prune(library);
        }
    }

    pub fn remove_screen(&mut self, library: &mut TextureLibrary, owner: u64) {
        self.select(library);
        if self.screens.remove(owner) {
            self.prune(library);
        }
    }

    /// Destroys unused textures with the size of a screen that is gone.
    fn prune(&mut self, library: &mut TextureLibrary) {
        let mut dropped = Vec::new();
        self.textures.buckets.retain(|key, bucket| {
            let is_usual = self.screens.is_usual(key.width, key.height);
            if !is_usual {
                dropped.append(bucket);
            }
            is_usual
        });
        self.drop_textures(library, &dropped, true);
    }

    fn drop_textures(
        &mut self,
        library: &mut TextureLibrary,
        textures: &[TextureId],
        destroy: bool,
    ) {
        if destroy
            && !textures.is_empty()
            && let Some(listener) = &mut self.on_evict
        {
            listener(library, textures);
        }
        for id in textures {
            self.textures.known.remove(id);
            if destroy {
                library.destroy(*id);
            }
        }
    }

    /// Forgets all textures in the library that nobody uses, and destroys them if `destroy` says so. Those that are
    /// lent are destroyed when they come back.
    pub fn clear(&mut self, library: &mut TextureLibrary, destroy: bool) {
        self.select(library);
        let buckets = std::mem::take(&mut self.textures.buckets);
        let textures: Vec<_> = buckets.into_values().flatten().collect();
        self.drop_textures(library, &textures, destroy);
    }
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/__tests__/TexturePool.test.ts and
/// src/scene/text/utils/__tests__/getPo2TextureFromSource.test.ts.
#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use rpixi_core::interface::WrapMode;

    use super::*;

    #[derive(Default)]
    struct Pool {
        pool: TexturePool,
        library: TextureLibrary,
    }

    fn request(width: f32, height: f32) -> PoolRequest {
        PoolRequest::new(width, height)
    }

    fn mipmapped(width: f32, height: f32) -> PoolRequest {
        PoolRequest {
            generate_mipmaps: true,
            ..request(width, height)
        }
    }

    fn at_resolution(width: f32, height: f32, resolution: f32) -> PoolRequest {
        PoolRequest {
            resolution,
            ..request(width, height)
        }
    }

    impl Pool {
        fn get(&mut self, request: PoolRequest) -> TextureId {
            self.texture(request).source()
        }

        fn texture(&mut self, request: PoolRequest) -> Texture {
            self.pool
                .optimal_texture(&mut self.library, &request)
                .unwrap()
        }

        fn put(&mut self, id: TextureId) -> bool {
            self.pool.return_texture(&mut self.library, id, false)
        }

        fn screen(&mut self, owner: u64, width: u32, height: u32, resolution: f32) {
            let library = &mut self.library;
            self.pool
                .set_screen_size(library, owner, width, height, resolution);
        }

        fn remove_screen(&mut self, owner: u64) {
            self.pool.remove_screen(&mut self.library, owner);
        }

        fn descriptor(&self, id: TextureId) -> &TextureDescriptor {
            self.library.get(id).unwrap().descriptor()
        }

        fn pixels(&self, id: TextureId) -> (u32, u32) {
            let descriptor = self.descriptor(id);
            (descriptor.width, descriptor.height)
        }

        fn pixels_for(&mut self, request: PoolRequest) -> (u32, u32) {
            let id = self.get(request);
            let pixels = self.pixels(id);
            self.put(id);
            pixels
        }

        fn is_alive(&self, id: TextureId) -> bool {
            self.library.contains(id)
        }

        /// Records for each call of the listener whether the textures still existed.
        fn record_evictions(&mut self) -> Rc<RefCell<Vec<bool>>> {
            let calls = Rc::new(RefCell::new(Vec::new()));
            let log = Rc::clone(&calls);
            self.pool.on_evict(move |library, textures| {
                let alive = textures.iter().all(|id| library.contains(*id));
                log.borrow_mut().push(alive);
            });
            calls
        }
    }

    fn all_different(ids: &[TextureId]) {
        for (index, id) in ids.iter().enumerate() {
            assert!(!ids[..index].contains(id));
        }
    }

    #[test]
    fn only_equal_requests_share_a_texture() {
        let mut pool = Pool::default();
        let antialiased = PoolRequest {
            antialias: true,
            ..request(100.0, 100.0)
        };
        let both = PoolRequest {
            generate_mipmaps: true,
            ..antialiased
        };
        let requests = [
            request(100.0, 100.0),
            antialiased,
            mipmapped(100.0, 100.0),
            both,
            request(200.0, 100.0),
            request(100.0, 200.0),
            // Small sizes, whose bits are close to those of the flags upstream.
            request(64.0, 1.0),
            mipmapped(64.0, 1.0),
            request(64.0, 2.0),
            mipmapped(64.0, 2.0),
            request(64.0, 3.0),
            mipmapped(64.0, 3.0),
        ];
        let ids = requests.map(|request| pool.get(request));
        all_different(&ids);
        for (id, request) in ids.iter().zip(&requests) {
            let descriptor = pool.descriptor(*id);
            assert_eq!(descriptor.antialias, request.antialias);
            assert_eq!(descriptor.generate_mipmaps, request.generate_mipmaps);
        }
        for id in ids {
            assert!(pool.put(id));
        }
        for (id, request) in ids.iter().zip(requests).rev() {
            assert_eq!(pool.get(request), *id);
        }
    }

    #[test]
    fn many_textures_stay_separated() {
        let mut pool = Pool::default();
        let mut ids = Vec::new();
        for _ in 0..10 {
            ids.push(pool.get(mipmapped(64.0, 64.0)));
            ids.push(pool.get(request(64.0, 64.0)));
        }
        all_different(&ids);
        for id in &ids {
            pool.put(*id);
        }
        for _ in 0..10 {
            let (with, without) = (
                pool.get(mipmapped(64.0, 64.0)),
                pool.get(request(64.0, 64.0)),
            );
            assert!(pool.descriptor(with).generate_mipmaps);
            assert!(!pool.descriptor(without).generate_mipmaps);
            assert!(ids.contains(&with) && ids.contains(&without));
        }
        assert_eq!(pool.library.len(), 20);
    }

    #[test]
    fn requests_decide_about_mipmaps_and_not_the_defaults() {
        let defaults = TextureDescriptor {
            generate_mipmaps: true,
            ..TextureDescriptor::new(1, 1)
        };
        let mut pool = Pool {
            pool: TexturePool::new(defaults),
            library: TextureLibrary::default(),
        };
        let text = pool.get(mipmapped(256.0, 256.0));
        assert!(pool.descriptor(text).generate_mipmaps);
        assert_eq!(pool.descriptor(text).mip_level_count, 9);
        pool.put(text);
        let filter = pool.get(request(256.0, 256.0));
        assert!(!pool.descriptor(filter).generate_mipmaps);
        assert_eq!(pool.descriptor(filter).mip_level_count, 1);
        assert_ne!(filter, text);
    }

    #[test]
    fn formats_and_scale_modes_have_their_own_textures() {
        let mut pool = Pool::default();
        let float = PoolRequest {
            format: Some(TextureFormat::Rgba16Float),
            ..request(100.0, 100.0)
        };
        let nearest = PoolRequest {
            scale_mode: Some(ScaleMode::Nearest),
            ..request(100.0, 100.0)
        };
        let requests = [request(100.0, 100.0), float, nearest];
        let ids = requests.map(|request| pool.get(request));
        all_different(&ids);
        assert_eq!(pool.descriptor(ids[1]).format, TextureFormat::Rgba16Float);
        assert_eq!(pool.descriptor(ids[2]).style.mag_filter, ScaleMode::Nearest);
        for id in ids {
            pool.put(id);
        }
        for (id, request) in ids.into_iter().zip(requests).rev() {
            assert_eq!(pool.get(request), id);
        }
        // Asking for the defaults is the same as asking for nothing.
        pool.put(ids[0]);
        let plain = pool.descriptor(ids[0]).clone();
        let explicit = PoolRequest {
            format: Some(plain.format),
            scale_mode: Some(plain.style.mag_filter),
            ..request(100.0, 100.0)
        };
        assert_eq!(pool.get(explicit), ids[0]);
    }

    #[test]
    fn every_bucket_is_pruned_and_cleared() {
        let mut pool = Pool::default();
        pool.screen(1, 300, 300, 1.0);
        let capped = pool.get(PoolRequest {
            format: Some(TextureFormat::Rgba16Float),
            ..request(300.0, 300.0)
        });
        pool.put(capped);
        pool.screen(1, 400, 400, 1.0);
        assert!(!pool.is_alive(capped));
        let power = pool.get(PoolRequest {
            scale_mode: Some(ScaleMode::Nearest),
            ..request(100.0, 100.0)
        });
        pool.put(power);
        pool.pool.clear(&mut pool.library, true);
        assert!(!pool.is_alive(power));
    }

    #[test]
    fn sizes_are_limited_by_screens() {
        let mut pool = Pool::default();
        assert_eq!(pool.pixels_for(request(1280.0, 300.0)), (2048, 512));
        assert_eq!(pool.pixels_for(request(100.0, 100.0)), (128, 128));
        pool.screen(1, 1280, 720, 1.0);
        let texture = pool.texture(request(1280.0, 300.0));
        assert_eq!(pool.pixels(texture.source()), (1280, 512));
        let frame = texture.frame().frame.unwrap();
        assert_eq!((frame.width, frame.height), (1280.0, 300.0));
        // Without taking a texture.
        assert_eq!(pool.pool.optimal_size(1280.0, 300.0, 1.0), (1280, 512));
        assert_eq!(pool.pool.optimal_size(640.0, 150.0, 2.0), (1280, 512));
        // Never less than requested.
        assert_eq!(pool.pixels_for(request(1300.0, 300.0)), (2048, 512));

        let id = pool.get(at_resolution(640.0, 360.0, 2.0));
        assert_eq!(pool.pixels(id), (1280, 720));
        let size = pool.library.size(id).unwrap();
        assert_eq!((size.x, size.y), (640.0, 360.0));
    }

    #[test]
    fn other_resolutions_fit_the_screen_too() {
        let mut pool = Pool::default();
        pool.screen(1, 1179, 2556, 3.0);
        assert_eq!(pool.pixels_for(request(393.0, 852.0)), (393, 852));
        assert_eq!(pool.pixels_for(request(200.0, 852.0)), (256, 852));
        let physical = at_resolution(393.0, 852.0, 3.0);
        assert_eq!(pool.pixels_for(physical), (1179, 2556));
    }

    #[test]
    fn screens_and_powers_of_two_have_their_own_textures() {
        let mut pool = Pool::default();
        pool.screen(1, 1280, 720, 1.0);
        let capped = pool.get(request(1280.0, 300.0));
        let power = pool.get(request(1300.0, 300.0));
        assert_ne!(capped, power);
        pool.put(capped);
        pool.put(power);
        assert_eq!(pool.get(request(1300.0, 300.0)), power);
        assert_eq!(pool.get(request(1280.0, 300.0)), capped);

        pool.screen(2, 800, 600, 1.0);
        assert_eq!(pool.pixels_for(request(1280.0, 720.0)), (1280, 720));
        assert_eq!(pool.pixels_for(request(800.0, 600.0)), (800, 600));
        assert_eq!(pool.pixels_for(request(700.0, 500.0)), (800, 512));
    }

    #[test]
    fn a_changed_screen_drops_its_textures() {
        let mut pool = Pool::default();
        pool.screen(1, 1280, 720, 1.0);
        let old = pool.get(request(1280.0, 720.0));
        let power = pool.get(request(256.0, 256.0));
        pool.put(old);
        pool.put(power);
        // The same size again changes nothing.
        pool.screen(1, 1280, 720, 1.0);
        assert!(pool.is_alive(old));
        assert_eq!(pool.get(request(1280.0, 720.0)), old);
        pool.put(old);

        pool.screen(1, 800, 600, 1.0);
        assert!(!pool.is_alive(old));
        let new = pool.get(request(800.0, 600.0));
        assert_ne!(new, old);
        assert_eq!(pool.pixels(new), (800, 600));
        pool.put(new);

        pool.remove_screen(1);
        assert!(!pool.is_alive(new));
        assert!(pool.is_alive(power));
        assert_eq!(pool.get(request(256.0, 256.0)), power);
    }

    #[test]
    fn textures_are_destroyed_if_they_return_too_late() {
        let mut pool = Pool::default();
        pool.screen(1, 1280, 720, 1.0);
        let id = pool.get(request(1280.0, 720.0));
        pool.remove_screen(1);
        assert!(pool.is_alive(id));
        assert!(pool.put(id));
        assert!(!pool.is_alive(id));
    }

    #[test]
    fn strange_textures_are_refused() {
        let mut pool = Pool::default();
        let exact = request(64.0, 64.0);
        let strange = pool
            .pool
            .create_texture(&mut pool.library, 64, 64, &exact)
            .unwrap();
        assert!(!pool.put(strange));
        assert!(pool.is_alive(strange));
        assert_ne!(pool.get(exact), strange);
        // Textures that the pool destroyed or gave up are strange too.
        pool.screen(1, 100, 100, 1.0);
        let pruned = pool.get(request(90.0, 90.0));
        pool.put(pruned);
        pool.remove_screen(1);
        assert!(!pool.is_alive(pruned));
        assert!(!pool.put(pruned));
        for destroy in [true, false] {
            let cleared = pool.get(request(32.0, 32.0));
            pool.put(cleared);
            pool.pool.clear(&mut pool.library, destroy);
            assert_eq!(pool.is_alive(cleared), !destroy);
            assert!(!pool.put(cleared));
            assert_ne!(pool.get(request(32.0, 32.0)), cleared);
        }
    }

    #[test]
    fn a_texture_is_never_lent_twice() {
        let mut pool = Pool::default();
        let id = pool.get(request(64.0, 64.0));
        pool.put(id);
        pool.put(id);
        assert_eq!(pool.get(request(64.0, 64.0)), id);
        assert_ne!(pool.get(request(64.0, 64.0)), id);
        // Neither is one that somebody destroyed.
        pool.put(id);
        pool.library.destroy(id);
        let next = pool.get(request(64.0, 64.0));
        assert!(pool.is_alive(next));
    }

    #[test]
    fn the_listener_is_told_before_textures_are_destroyed() {
        let mut pool = Pool::default();
        let calls = pool.record_evictions();
        // By a new screen.
        pool.screen(1, 1280, 720, 1.0);
        let id = pool.get(request(1280.0, 720.0));
        pool.put(id);
        pool.screen(1, 800, 600, 1.0);
        assert!(!pool.is_alive(id));
        assert_eq!(calls.take(), [true]);
        // By clearing.
        let id = pool.get(request(64.0, 64.0));
        pool.put(id);
        pool.pool.clear(&mut pool.library, true);
        assert!(!pool.is_alive(id));
        assert_eq!(calls.take(), [true]);
        // By returning it too late.
        let id = pool.get(request(800.0, 600.0));
        pool.screen(1, 640, 480, 1.0);
        assert!(pool.is_alive(id));
        assert!(calls.take().is_empty());
        pool.put(id);
        assert!(!pool.is_alive(id));
        assert_eq!(calls.take(), [true]);
        // Textures that stay alive are not mentioned.
        let id = pool.get(request(64.0, 64.0));
        pool.put(id);
        pool.pool.clear(&mut pool.library, false);
        assert!(calls.take().is_empty());
    }

    #[test]
    fn styles_can_be_reset() {
        let mut pool = Pool::default();
        let id = pool.get(request(64.0, 64.0));
        let own = pool.descriptor(id).style;
        let repeat = SamplerStyle {
            wrap: [WrapMode::Repeat; 3],
            ..own
        };
        pool.library.set_style(id, repeat).unwrap();
        pool.put(id);
        assert_eq!(pool.descriptor(id).style, repeat);
        assert_eq!(pool.get(request(64.0, 64.0)), id);
        assert!(pool.pool.return_texture(&mut pool.library, id, true));
        assert_eq!(pool.descriptor(id).style, own);
        assert_eq!(pool.get(request(64.0, 64.0)), id);
    }

    #[test]
    fn aligned_textures_cover_the_same_area() {
        let mut pool = Pool::default();
        let align = |pool: &mut Pool, texture: &Texture, resolution: f32| {
            pool.pool
                .aligned_texture(&mut pool.library, texture, resolution, None)
                .unwrap()
        };
        let input = pool.texture(request(100.0, 60.0));
        let aligned = align(&mut pool, &input, 3.0);
        assert_eq!(pool.pixels(aligned.source()), (384, 192));
        assert_eq!(
            pool.library.size(aligned.source()),
            pool.library.size(input.source())
        );
        let frame = aligned.frame().frame.unwrap();
        assert_eq!((frame.width, frame.height), (100.0, 60.0));

        // They use the same textures as other requests.
        let input = pool.texture(at_resolution(100.0, 60.0, 2.0));
        let optimal = pool.get(at_resolution(100.0, 60.0, 2.0));
        pool.put(optimal);
        for _ in 0..2 {
            let aligned = align(&mut pool, &input, 2.0);
            assert_eq!(aligned.source(), optimal);
            pool.put(optimal);
        }

        pool.screen(1, 375, 667, 1.0);
        let input = pool.texture(request(375.0, 100.0));
        assert_eq!(pool.pixels(input.source()).0, 375);
        let aligned = align(&mut pool, &input, 0.5);
        assert_eq!(pool.pixels(aligned.source()), (188, 64));

        let same = pool
            .pool
            .same_size_texture(&mut pool.library, &input, true)
            .unwrap();
        assert_eq!(pool.pixels(same.source()), (375, 128));
        assert!(pool.descriptor(same.source()).antialias);
        assert_eq!(same.frame(), input.frame());
    }

    #[test]
    fn pixels_always_fit() {
        let mut pool = Pool::default();
        for resolution in [1.23, 2.51, 3.0, 4.0] {
            for size in 1..=300_u16 {
                let other = 301 - size;
                let length = |pixels: u16| f32::from(pixels) / resolution;
                let request = at_resolution(length(size), length(other), resolution);
                let (width, height) = pool.pixels_for(request);
                assert!(width >= u32::from(size) && height >= u32::from(other));
                // Sizes that are a power of two do not grow by an inexact division.
                assert_eq!(width, u32::from(size).next_power_of_two());
            }
        }
        let texture = pool.texture(at_resolution(100.0, 100.0, 2.0));
        assert_eq!(pool.pixels(texture.source()), (256, 256));
        let size = pool.library.size(texture.source()).unwrap();
        assert_eq!((size.x, size.y), (128.0, 128.0));
    }

    #[test]
    fn impossible_requests_are_errors() {
        let mut pool = Pool::default();
        for request in [
            at_resolution(100.0, 100.0, 0.0),
            at_resolution(100.0, 100.0, f32::NAN),
        ] {
            let result = pool.pool.optimal_texture(&mut pool.library, &request);
            assert!(result.is_err());
        }
        assert!(pool.library.is_empty());
        assert_eq!(pool.pixels_for(request(-5.0, f32::NAN)), (1, 1));
    }

    #[test]
    fn libraries_have_their_own_textures() {
        let mut pool = TexturePool::default();
        let request = request(100.0, 50.0);
        let (mut first, mut second) = (TextureLibrary::default(), TextureLibrary::default());
        let lent = pool.optimal_texture(&mut first, &request).unwrap().source();
        assert!(!pool.return_texture(&mut second, lent, false));
        assert!(pool.return_texture(&mut first, lent, false));
        let other = pool.optimal_texture(&mut second, &request).unwrap();
        assert_eq!((first.len(), second.len()), (1, 1));
        assert!(pool.return_texture(&mut second, other.source(), false));
        let again = pool.optimal_texture(&mut first, &request).unwrap();
        assert_eq!((again.source(), first.len()), (lent, 1));

        // Only those that nobody uses are destroyed.
        pool.clear(&mut second, true);
        pool.clear(&mut first, true);
        assert_eq!((first.len(), second.len()), (1, 0));

        // The size of a screen counts for all, and those of an old one go as soon as their library is used again.
        pool.set_screen_size(&mut first, 1, 300, 200, 1.0);
        let request = PoolRequest::new(300.0, 200.0);
        let covering = pool.optimal_texture(&mut first, &request).unwrap().source();
        let descriptor = first.get(covering).unwrap().descriptor();
        assert_eq!((descriptor.width, descriptor.height), (300, 200));
        assert!(pool.return_texture(&mut first, covering, false));
        pool.remove_screen(&mut second, 1);
        assert!(first.contains(covering));
        assert!(!pool.return_texture(&mut first, TextureId::default(), false));
        assert!(!first.contains(covering));
    }
}
