//! What a plan draws into.

use crate::gpu::Gpu;
use crate::registry::{GpuResources, ScratchTexture};
use crate::target::Attachments;
use crate::texture::ScratchPool;

/// A texture that only exists while the plan is executed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Part {
    /// Of the texture.
    pub size: (u32, u32),
    pub format: wgpu::TextureFormat,
    pub samples: u32,
    /// The used part, which starts at the top left corner.
    pub content: [u32; 2],
}

/// Something to draw into. Parts of the picture get their texture when something is drawn into them, and give it back
/// after it was used, so that the next ones can have it.
#[derive(Debug)]
pub(crate) struct PlanTarget {
    attachments: Option<Attachments>,
    part: Option<Part>,
    texture: Option<ScratchTexture>,
}

impl PlanTarget {
    pub(super) fn color_formats(
        &self,
        format: wgpu::TextureFormat,
    ) -> [Option<wgpu::TextureFormat>; 4] {
        if format.is_depth_stencil_format() {
            return [None; 4];
        }
        let mut colors = [Some(format), None, None, None];
        if let Some(target) = &self.attachments {
            for (slot, (_, other)) in colors[1..].iter_mut().zip(&target.additional) {
                *slot = Some(other.color().texture().format());
            }
        }
        colors
    }

    pub(super) fn explicit_depth(&self) -> Option<rpixi_core::interface::DepthStencilAttachment> {
        self.attachments
            .as_ref()?
            .explicit
            .as_ref()
            .map(|pair| pair.0)
    }

    pub(super) fn flip_y(&self) -> bool {
        self.attachments.as_ref().is_some_and(Attachments::flip_y)
    }

    /// Something that already has a texture.
    pub const fn new(attachments: Attachments) -> Self {
        Self {
            attachments: Some(attachments),
            part: None,
            texture: None,
        }
    }

    pub(super) const fn part(part: Part) -> Self {
        Self {
            attachments: None,
            part: Some(part),
            texture: None,
        }
    }

    /// Takes a texture from the pool if there is none yet.
    pub fn attach(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        pool: &mut ScratchPool,
    ) -> Option<&mut Attachments> {
        if let (None, Some(part)) = (&self.attachments, &self.part) {
            let (width, height) = part.size;
            let texture = pool.exact(gpu, resources, width, height, part.format, 1);
            let mut target = Attachments::new(texture.view.clone(), part.size, part.samples, true);
            let [width, height] = part.content;
            target.set_viewport(Some([0, 0, width, height]));
            self.attachments = Some(target);
            self.texture = Some(texture);
        }
        self.attachments.as_mut()
    }

    /// `None` if there is no texture yet.
    pub const fn attachments(&mut self) -> Option<&mut Attachments> {
        self.attachments.as_mut()
    }

    /// `None` if nothing was drawn yet.
    pub fn color(&self) -> Option<&wgpu::TextureView> {
        self.attachments.as_ref().map(Attachments::color)
    }

    /// Nobody needs the content any more.
    pub fn release(&mut self, pool: &mut ScratchPool) {
        if let Some(texture) = self.texture.take() {
            if let Some(mut attachments) = self.attachments.take() {
                attachments.recycle(pool);
            }
            pool.recycle(&texture);
        }
    }

    /// Of the texture, in pixels.
    pub(super) fn size(&self) -> (u32, u32) {
        match (&self.attachments, &self.part) {
            (Some(attachments), _) => {
                let texture = attachments.color().texture();
                (texture.width(), texture.height())
            }
            (None, Some(part)) => part.size,
            (None, None) => (1, 1),
        }
    }

    /// The part to draw into, the format and the number of samples.
    pub(super) fn describe(&self) -> Option<([u32; 4], wgpu::TextureFormat, u32)> {
        if let Some(attachments) = &self.attachments {
            let format = attachments.color().texture().format();
            return Some((attachments.viewport(), format, attachments.samples()));
        }
        let part = self.part?;
        let [width, height] = part.content;
        Some(([0, 0, width, height], part.format, part.samples))
    }

    pub fn into_attachments(self) -> Option<Attachments> {
        self.attachments
    }
}
