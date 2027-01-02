//! Textures for intermediate results that are used again.

use rpixi_core::interface::RenderError;

use crate::gpu::Gpu;
use crate::hash::IdMap;
use crate::registry::{GpuResources, ScratchTexture};
use crate::texture::ScreenSizes;
use crate::texture::screens::covering;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    samples: u32,
}

impl Key {
    fn of(texture: &wgpu::Texture) -> Self {
        Self {
            width: texture.width(),
            height: texture.height(),
            format: texture.format(),
            samples: texture.sample_count(),
        }
    }

    /// Count the whole allocation, including padding to the size used by the pool.
    fn bytes_after_hold(self, held: usize, used: u64) -> Option<u64> {
        if held >= EXTRA_INPUTS || self.samples != 1 || self.format.block_dimensions() != (1, 1) {
            return None;
        }
        let pixel = self.format.block_copy_size(None)?;
        let bytes =
            (u64::from(self.width) * u64::from(self.height)).checked_mul(u64::from(pixel))?;
        let total = used.checked_add(bytes.max(MIN_CHARGE))?;
        (total <= EXTRA_BYTES).then_some(total)
    }
}

/// A batch can keep 15 inputs alongside the last one, which was needed anyway.
const EXTRA_INPUTS: usize = 15;
const EXTRA_BYTES: u64 = 16 * 1024 * 1024;
const MIN_CHARGE: u64 = 64 * 1024;

/// A held input could require an extra allocation of its size. Keep that
/// allowance while the pool keeps the copies, even across batches and frames.
/// The limit covers these additional copies, excluding the ordinary working
/// set and driver overhead. A minimum charge bounds the number of tiny copies.
#[derive(Default)]
struct Extra {
    slots: IdMap<Key, usize>,
    bytes: u64,
}

impl Extra {
    fn reserve(&mut self, key: Key, held: &[(Key, ScratchTexture)]) -> bool {
        let same = held.iter().filter(|(other, _)| *other == key).count();
        self.allow(key, held.len(), same)
    }

    fn allow(&mut self, key: Key, held: usize, same: usize) -> bool {
        if held >= EXTRA_INPUTS {
            return false;
        }
        let reserved = self.slots.get(&key).copied().unwrap_or(0);
        if reserved > same {
            return true;
        }
        debug_assert_eq!(reserved, same);
        let Some(total) = key.bytes_after_hold(held, self.bytes) else {
            return false;
        };
        self.slots.insert(key, same + 1);
        self.bytes = total;
        true
    }

    /// One texture of a given size was necessary even without batching.
    fn trim(&mut self, remaining: impl Fn(&Key) -> usize) {
        self.slots.retain(|key, n| {
            let keep = (*n).min(remaining(key).saturating_sub(1));
            let cost = key
                .bytes_after_hold(0, 0)
                .expect("reserved a color texture");
            self.bytes -= (*n - keep) as u64 * cost;
            *n = keep;
            keep > 0
        });
    }
}

#[derive(Default)]
pub(crate) struct ScratchPool {
    free: IdMap<Key, Vec<ScratchTexture>>,
    /// Handed out in this frame.
    used: Vec<ScratchTexture>,
    /// Still sampled by a filter waiting for the main pass. A filter can
    /// recycle all its intermediates without making these available too soon.
    held: Vec<(Key, ScratchTexture)>,
    extra: Extra,
    /// Of the renderer.
    screen: ScreenSizes,
}

impl ScratchPool {
    /// Keeps the size of the screen, and nothing else.
    pub fn clear(&mut self) {
        self.free.clear();
        self.used.clear();
        self.held.clear();
        self.extra = Extra::default();
    }

    /// Lets textures be as large as the screen in pixels, instead of a power of two. Frees those with a size that was only
    /// good for the one before.
    pub fn set_screen(
        &mut self,
        resources: &mut GpuResources,
        (width, height): (u32, u32),
        resolution: f32,
    ) {
        if self.screen.set(0, width, height, resolution) {
            let screen = &self.screen;
            self.free.retain(|key, textures| {
                let is_usual = screen.is_usual(key.width, key.height);
                if !is_usual {
                    for texture in textures {
                        resources.release_texture(texture.handle);
                    }
                }
                is_usual
            });
            self.trim_extra();
        }
    }

    /// A texture of at least this size. Sizes are rounded up, so that contents whose size changes a little do not
    /// need another texture every time.
    pub fn rounded(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<ScratchTexture, RenderError> {
        let max = gpu.max_texture_size();
        if !(1..=max).contains(&width) || !(1..=max).contains(&height) {
            return Err(RenderError::Size { width, height });
        }
        let (width, height) = self.optimal_size(gpu, (width, height), 1.0);
        Ok(self.exact(gpu, resources, width, height, format, 1))
    }

    /// The size of a texture for so many pixels: powers of two, or the size of the screen. That also counts as it would
    /// be with another resolution.
    pub fn optimal_size(
        &self,
        gpu: &Gpu,
        (width, height): (u32, u32),
        resolution: f32,
    ) -> (u32, u32) {
        let max = gpu.max_texture_size();
        let (width, height) = self.screen.optimal_size(width, height, resolution);
        (width.min(max), height.min(max))
    }

    /// The size of a texture that covers the same area as one of `size`, but with `factor` times as many pixels in
    /// each direction. The same texture coordinates then lead to the same place.
    pub fn aligned_size(gpu: &Gpu, (width, height): (u32, u32), factor: f32) -> (u32, u32) {
        let max = gpu.max_texture_size();
        let scaled = |pixels: u32| covering(pixels as f32, factor).clamp(1, max);
        (scaled(width), scaled(height))
    }

    /// The size has to be possible.
    pub fn exact(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> ScratchTexture {
        let key = Key {
            width,
            height,
            format,
            samples,
        };
        while let Some(texture) = self.free.get_mut(&key).and_then(Vec::pop) {
            if resources.textures.touch(texture.handle).is_some() {
                self.used.push(texture.clone());
                return texture;
            }
        }
        let descriptor = Self::descriptor(width, height, format, samples, gpu.is_gl());
        let texture = resources.create_scratch(gpu, &descriptor);
        self.used.push(texture.clone());
        texture
    }

    /// Shared by pooled and retained attachments, including pending canvas depth.
    pub(crate) fn descriptor(
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        samples: u32,
        is_gl: bool,
    ) -> wgpu::TextureDescriptor<'static> {
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        // The depth-copy shader needs to read texels. WebGL2 can only use
        // an unsampleable renderbuffer for multisampled depth.
        if format.has_depth_aspect() && (samples == 1 || !is_gl) {
            usage |= wgpu::TextureUsages::TEXTURE_BINDING;
        } else if samples == 1 && !format.has_depth_aspect() {
            usage |= wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST;
        }
        wgpu::TextureDescriptor {
            label: Some("scratch"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format,
            usage,
            view_formats: &[],
        }
    }

    /// Keeps the sampled texture alive until the next pass on the filter's output.
    /// Refuse to delay the draw when the input is not ours or the batch is full.
    pub(crate) fn hold(&mut self, input: &wgpu::TextureView) -> bool {
        let key = Key::of(input.texture());
        let Some(i) = self.used.iter().rposition(|t| &t.view == input) else {
            return false;
        };
        if !self.extra.reserve(key, &self.held) {
            return false;
        }
        self.held.push((key, self.used.swap_remove(i)));
        true
    }

    pub(crate) fn release_held(&mut self) {
        while let Some((key, texture)) = self.held.pop() {
            self.free.entry(key).or_default().push(texture);
        }
    }

    /// Makes a texture available again before the end of the frame.
    pub fn recycle(&mut self, texture: &ScratchTexture) {
        let position = self
            .used
            .iter()
            .position(|used| used.handle == texture.handle);
        if let Some(position) = position {
            let texture = self.used.swap_remove(position);
            self.put_back(texture);
        }
    }

    fn put_back(&mut self, texture: ScratchTexture) {
        let key = Key::of(texture.view.texture());
        self.free.entry(key).or_default().push(texture);
    }

    pub fn end_frame(&mut self) {
        self.release_held();
        while let Some(texture) = self.used.pop() {
            self.put_back(texture);
        }
    }

    /// Frees what reached the idle limit.
    pub fn release_idle(&mut self, resources: &mut GpuResources, max_idle_ms: f64) {
        for textures in self.free.values_mut() {
            textures.retain(|texture| {
                let idle = resources.textures.collectable(texture.handle, max_idle_ms);
                if idle {
                    resources.release_texture(texture.handle);
                }
                !idle
            });
        }
        self.free.retain(|_, textures| !textures.is_empty());
        self.trim_extra();
    }

    fn trim_extra(&mut self) {
        if self.used.is_empty() && self.held.is_empty() {
            self.extra
                .trim(|key| self.free.get(key).map_or(0, Vec::len));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Extra, Key, ScratchPool};
    use crate::target::DEPTH_STENCIL;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;
    use wgpu::TextureFormat::*;

    #[test]
    fn delayed_inputs_fit_both_limits() {
        let k = Key {
            width: 1024,
            height: 1024,
            format: Rgba8Unorm,
            samples: 1,
        };
        let mib = 1024 * 1024;
        assert_eq!(k.bytes_after_hold(14, 12 * mib), Some(16 * mib));
        assert_eq!(k.bytes_after_hold(15, 0), None);
        assert_eq!(k.bytes_after_hold(1, 12 * mib + 1), None);
        let wide = Key {
            width: 2048,
            format: Rgba16Float,
            ..k
        };
        assert_eq!(wide.bytes_after_hold(0, 0), Some(16 * mib));
        assert_eq!(
            Key {
                height: 1025,
                ..wide
            }
            .bytes_after_hold(0, 0),
            None
        );
        assert_eq!(Key { samples: 4, ..k }.bytes_after_hold(0, 0), None);
        assert_eq!(
            Key {
                format: Bc1RgbaUnorm,
                ..k
            }
            .bytes_after_hold(0, 0),
            None
        );
        assert_eq!(
            Key {
                width: u32::MAX,
                height: u32::MAX,
                ..k
            }
            .bytes_after_hold(0, 0),
            None
        );
    }

    #[test]
    fn sizes_share_the_limit_until_their_spares_are_collected() {
        let big = Key {
            width: 1024,
            height: 256,
            format: Rgba8Unorm,
            samples: 1,
        };
        let tiny = Key {
            width: 8,
            height: 8,
            ..big
        };
        let last = Key { width: 16, ..tiny };
        let mut extras = Extra::default();
        for _ in 0..3 {
            for i in 0..15 {
                assert!(extras.allow(big, i, i));
            }
            assert!(!extras.allow(big, 15, 15));
            assert_eq!(extras.bytes, 15 * 1024 * 1024);
        }
        for i in 0..15 {
            assert!(extras.allow(tiny, i, i));
        }
        assert!(extras.allow(last, 0, 0));
        assert_eq!(extras.bytes, 16 * 1024 * 1024);
        assert!(!extras.allow(last, 1, 1));
        assert!(extras.allow(tiny, 0, 0));
        assert!(!extras.allow(tiny, 15, 0));
        extras.trim(|key| if *key == big { 3 } else { 1 });
        assert_eq!(extras.slots.len(), 1);
        assert_eq!(extras.bytes, 2 * 1024 * 1024);
        assert!(extras.allow(last, 0, 0));
        assert!(extras.allow(last, 1, 1));
        extras.trim(|_| 0);
        assert!(extras.slots.is_empty());
        assert_eq!(extras.bytes, 0);
    }

    #[test]
    fn retained_and_temporary_depth_can_be_copied_unless_multisampled_on_gl() {
        for gl in [true, false] {
            for samples in [1, 4] {
                let usage = ScratchPool::descriptor(4, 3, DEPTH_STENCIL, samples, gl).usage;
                assert!(usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
                assert_eq!(
                    usage.contains(wgpu::TextureUsages::TEXTURE_BINDING),
                    samples == 1 || !gl
                );
            }
        }
    }
}
