//! Non-owning groups of color, depth and stencil attachments.

use super::{TextureContent, TextureDescriptor, TextureFormat, TextureLibrary, TextureSource};
use crate::interface::{ContentId, RenderError, TextureId};

/// A set in one texture library. The same texture indices in another library cannot alias it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AttachmentSetId(ContentId);

/// A texture at a fragment output location.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorAttachment {
    pub id: TextureId,
    /// Preserve the contents even on a draw that clears other colors.
    pub load: bool,
    /// Replaces the color of [`RenderOptions::clear`](crate::interface::RenderOptions::clear)
    /// when clearing this attachment. Integer channels are exact and independent of alpha.
    pub clear_value: Option<[f64; 4]>,
}

impl ColorAttachment {
    /// Draw into `id`, clearing it only when requested by the renderer's caller.
    pub const fn new(id: TextureId) -> Self {
        Self {
            id,
            load: false,
            clear_value: None,
        }
    }
}

/// An explicit depth and stencil buffer that can be shared by several sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthStencilAttachment {
    pub id: TextureId,
    /// Read-only aspects are never cleared or written. A shader may read a read-only aspect.
    pub depth_read_only: bool,
    pub stencil_read_only: bool,
    /// The depth to clear to, between 0 and 1 inclusive.
    pub depth_clear_value: f32,
    pub stencil_clear_value: u8,
}

impl DepthStencilAttachment {
    /// Writable depth and stencil. Clears to depth one and stencil zero.
    pub const fn new(id: TextureId) -> Self {
        Self {
            id,
            depth_read_only: false,
            stencil_read_only: false,
            depth_clear_value: 1.,
            stencil_clear_value: 0,
        }
    }
}

/// The textures rendered into together. The library still owns each texture separately.
/// All texture IDs must come from the same library that creates this set, also when
/// editing it later. Bare texture IDs can have the same value in different libraries.
///
/// For several colors, use literal WGSL fragment locations and match each output's
/// scalar kind to the corresponding texture. Omitted outputs keep the loaded or
/// cleared value. Do not sample a color texture during the same render call.
/// Filters operate on the first color. On devices without independent blending,
/// use consecutive locations starting at zero and one blend mode for all of them.
/// The renderer splits consecutive batches and meshes when their output counts differ.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentSet {
    /// Up to four colors in order from location zero. With no colors an explicit depth
    /// and stencil attachment is required.
    pub colors: Vec<ColorAttachment>,
    /// Adding an unused, single-layer multisampled depth texture to a set
    /// retains its automatic depth and stencil samples when both were stored.
    /// A previously drawn explicit texture keeps its own contents.
    pub depth_stencil: Option<DepthStencilAttachment>,
}

impl TextureLibrary {
    /// Check the single color target of [`RenderTarget::Texture`](crate::interface::RenderTarget::Texture)
    /// before updating a scene. Use an attachment set to draw to depth and stencil.
    pub fn render_color(
        &self,
        id: TextureId,
        mip_level: u32,
        layer: u32,
    ) -> Result<&TextureSource, RenderError> {
        let error = RenderError::Target(id);
        let source = self.get(id).ok_or_else(|| error.clone())?;
        let descriptor = source.descriptor();
        if *source.content() == TextureContent::Gpu
            && descriptor.format != TextureFormat::Depth24PlusStencil8
            && descriptor.format.compression().is_none()
            && mip_level < descriptor.mip_level_count
            && layer < descriptor.shape.layers(mip_level)
        {
            Ok(source)
        } else {
            Err(error)
        }
    }

    /// Look up the group and the descriptor that gives the draw its size and resolution.
    /// This checks the conditions common to all renderers. The GPU also checks each
    /// allocation, including externally supplied textures, against its own limits.
    ///
    /// Depth and stencil use layer zero even when drawing into an array or a cube face.
    /// A one-level depth texture can match the size of a selected color mipmap.
    pub fn render_attachments(
        &self,
        id: AttachmentSetId,
        mip_level: u32,
        layer: u32,
    ) -> Result<(&AttachmentSet, &TextureDescriptor), RenderError> {
        let error = RenderError::Attachment;
        let set = self
            .attachment_set(id)
            .ok_or_else(|| error(format!("unknown set {id:?}")))?;
        if set.colors.len() > 4 {
            return Err(error("at most four color attachments are supported".into()));
        }
        let mut first: Option<&TextureDescriptor> = None;
        let mut check = |id, depth: bool, index| {
            let name = || {
                if depth {
                    "depth and stencil".to_owned()
                } else {
                    format!("color {index}")
                }
            };
            let source = self
                .get(id)
                .filter(|s| *s.content() == TextureContent::Gpu)
                .ok_or_else(|| error(format!("{} needs a live target {id:?}", name())))?;
            let descriptor = source.descriptor();
            let format = descriptor.format;
            if depth != (format == TextureFormat::Depth24PlusStencil8)
                || format.compression().is_some()
            {
                return Err(error(format!("{} cannot use {format:?}", name())));
            }
            let level = if depth && first.is_some() && descriptor.mip_level_count == 1 {
                0
            } else {
                mip_level
            };
            let slice = if depth && first.is_some() { 0 } else { layer };
            if level >= descriptor.mip_level_count || slice >= descriptor.shape.layers(level) {
                return Err(error(format!(
                    "{} lacks mip {level}, layer {slice}",
                    name()
                )));
            }
            if let Some(base) = first {
                if descriptor.level_size(level) != base.level_size(mip_level)
                    || descriptor.resolution != base.resolution
                    || descriptor.antialias != base.antialias
                {
                    return Err(error(format!(
                        "{} differs in size, resolution or antialiasing",
                        name()
                    )));
                }
            } else {
                first = Some(descriptor);
            }
            Ok(())
        };
        for (index, color) in set.colors.iter().enumerate() {
            if set.colors[..index]
                .iter()
                .any(|earlier| earlier.id == color.id)
            {
                return Err(error(format!(
                    "color {index} repeats an earlier attachment"
                )));
            }
            if color
                .clear_value
                .is_some_and(|rgba| !rgba.into_iter().all(f64::is_finite))
            {
                return Err(error(format!("color {index} has a non-finite clear value")));
            }
            check(color.id, false, index)?;
        }
        if let Some(depth) = set.depth_stencil {
            if !(0.0..=1.0).contains(&depth.depth_clear_value) {
                return Err(error(
                    "the depth clear value must be between 0 and 1".into(),
                ));
            }
            check(depth.id, true, 0)?;
        }
        let descriptor = first.ok_or_else(|| error("the set is empty".into()))?;
        Ok((set, descriptor))
    }

    /// Group targets for [`RenderTarget::attachments`](crate::interface::RenderTarget::attachments).
    /// Textures can change or be destroyed afterwards. The renderer checks the attachments
    /// and device limits each time the set is drawn into.
    pub fn create_attachment_set(&mut self, set: AttachmentSet) -> AttachmentSetId {
        let id = AttachmentSetId(ContentId::next());
        self.attachments.insert(id, set);
        id
    }

    pub fn attachment_set(&self, id: AttachmentSetId) -> Option<&AttachmentSet> {
        self.attachments.get(&id)
    }

    pub fn attachment_set_mut(&mut self, id: AttachmentSetId) -> Option<&mut AttachmentSet> {
        self.attachments.get_mut(&id)
    }

    /// Remove a group. Its textures, including those shared by other sets, are unchanged.
    pub fn destroy_attachment_set(&mut self, id: AttachmentSetId) -> bool {
        self.attachments.remove(&id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interface::{RenderTarget, TextureDescriptor};
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn one(library: &mut TextureLibrary) -> (AttachmentSetId, TextureId) {
        let id = library.create_target(TextureDescriptor::new(2, 2)).unwrap();
        let set = library.create_attachment_set(AttachmentSet {
            colors: vec![ColorAttachment::new(id)],
            depth_stencil: None,
        });
        (set, id)
    }

    fn depth(width: u32) -> TextureDescriptor {
        TextureDescriptor {
            format: TextureFormat::Depth24PlusStencil8,
            ..TextureDescriptor::new(width, width)
        }
    }

    #[test]
    fn depth_and_stencil_live_only_on_the_gpu() {
        use crate::interface::{TextureError, TextureShape};
        let mut library = TextureLibrary::default();
        assert_eq!(
            library.create(depth(2), vec![0; 16]),
            Err(TextureError::DepthStencil)
        );
        for descriptor in [
            TextureDescriptor {
                shape: TextureShape::Cube,
                ..depth(2)
            },
            TextureDescriptor {
                generate_mipmaps: true,
                ..depth(2)
            },
            TextureDescriptor {
                mip_level_count: 2,
                antialias: true,
                ..depth(2)
            },
        ] {
            assert_eq!(
                library.create_target(descriptor),
                Err(TextureError::DepthStencil)
            );
        }
        assert!(library.is_empty());
        let id = library.create_target(depth(2)).unwrap();
        assert_eq!(
            library.write_texels(id, 0, 0..4, &[0; 16]),
            Err(TextureError::NoPixels(id))
        );
        assert_eq!(
            library.replace(id, 2, 2, vec![0; 16]),
            Err(TextureError::NoPixels(id))
        );
        assert_eq!(library.get(id).unwrap().content(), &TextureContent::Gpu);
    }

    #[test]
    fn groups_require_compatible_targets_at_each_draw() {
        use crate::interface::TextureShape;
        let mut library = TextureLibrary::default();
        let (set, a) = one(&mut library);
        let depth = library.create_target(depth(2)).unwrap();
        let cube = library
            .create_target(TextureDescriptor {
                shape: TextureShape::Cube,
                mip_level_count: 2,
                ..TextureDescriptor::new(4, 4)
            })
            .unwrap();
        let msaa = library
            .create_target(TextureDescriptor {
                antialias: true,
                ..TextureDescriptor::new(2, 2)
            })
            .unwrap();
        let dpi = library
            .create_target(TextureDescriptor {
                resolution: 2.,
                ..TextureDescriptor::new(2, 2)
            })
            .unwrap();
        let pixel = library
            .create(TextureDescriptor::new(2, 2), vec![0; 16])
            .unwrap();
        let mut use_colors = |ids: &[TextureId]| {
            let group = library.attachment_set_mut(set).unwrap();
            group.colors = ids.iter().copied().map(ColorAttachment::new).collect();
            library.render_attachments(set, 0, 0).map(|_| ())
        };
        for ids in [
            &[][..],
            &[a, a],
            &[a, dpi],
            &[a, msaa],
            &[a, cube],
            &[a, pixel],
            &[depth],
            &[a; 5],
        ] {
            assert!(matches!(use_colors(ids), Err(RenderError::Attachment(_))));
        }
        use_colors(&[cube]).unwrap();
        library.attachment_set_mut(set).unwrap().depth_stencil =
            Some(DepthStencilAttachment::new(depth));
        for (level, face) in [(0, 0), (2, 0), (1, 6), (u32::MAX, 0)] {
            assert!(library.render_attachments(set, level, face).is_err());
        }
        library.render_attachments(set, 1, 5).unwrap();
        library.attachment_set_mut(set).unwrap().colors.clear();
        library.render_attachments(set, 0, 0).unwrap();
        library.destroy(depth);
        assert!(library.render_attachments(set, 0, 0).is_err());
    }

    #[test]
    fn sets_distinguish_libraries_even_with_identical_texture_keys() {
        let (mut a, mut b) = (TextureLibrary::default(), TextureLibrary::default());
        let (first, x) = one(&mut a);
        let (second, y) = one(&mut b);
        assert_eq!(x, y);
        assert_ne!(first, second);
        assert_eq!(a.attachment_set(second), None);
        assert_eq!(b.attachment_set_mut(first), None);
        assert!(!a.destroy_attachment_set(second));
        assert_eq!(b.attachment_set(second).unwrap().colors[0].id, y);
    }

    #[test]
    fn sets_borrow_textures_and_stale_handles_are_not_reused() {
        let mut library = TextureLibrary::default();
        let (first, x) = one(&mut library);
        let second = library.create_attachment_set(library.attachment_set(first).unwrap().clone());
        let target = RenderTarget::attachments(first);
        assert!(
            matches!(target, RenderTarget::Attachments { id, mip_level: 0, layer: 0, frame: None, flip_y: false, clear_depth: None, clear_stencil: None } if id == first)
        );
        assert!(library.destroy_attachment_set(first));
        assert!(!library.destroy_attachment_set(first));
        assert!(library.get(x).is_some());
        library.attachment_set_mut(second).unwrap().colors[0].load = true;
        assert!(library.attachment_set(second).unwrap().colors[0].load);
        assert!(library.destroy(x));
        let (third, y) = one(&mut library);
        assert_eq!(library.attachment_set(first), None);
        assert_ne!(first, third);
        assert_ne!(x, y);
        assert_eq!(library.attachment_set(second).unwrap().colors[0].id, x);
        assert!(library.get(x).is_none());
    }
}
