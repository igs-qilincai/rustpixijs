//! Check the complete set before lending its first image to a pass.

use rpixi_core::interface::{
    AttachmentSet, AttachmentSetId, RenderError, TextureAspect, TextureFormat, TextureId,
    TextureLibrary, TextureShape,
};

use super::{
    Attachments, Gpu, GpuResources, RenderStats, TextureStore, sample_count, view_dimension,
};

fn attachment_cost(
    formats: &[wgpu::TextureFormat],
    limits: &wgpu::Limits,
) -> Result<(), RenderError> {
    let error = RenderError::Attachment;
    if formats.len() > limits.max_color_attachments as usize {
        return Err(error(format!(
            "the device allows {} color attachments",
            limits.max_color_attachments
        )));
    }
    // WebGPU's color attachment cost includes per-format alignment. It is not
    // the number of bytes that a copy to a buffer would use.
    let mut total = 0u32;
    for (index, format) in formats.iter().enumerate() {
        let (Some(alignment), Some(bytes)) = (
            format.target_component_alignment(),
            format.target_pixel_byte_cost(),
        ) else {
            return Err(error(format!("color {index} cannot use {format:?}")));
        };
        total = total.next_multiple_of(alignment) + bytes;
        if total > limits.max_color_attachment_bytes_per_sample {
            return Err(error(format!(
                "color {index} exceeds the device's color attachment byte limit"
            )));
        }
    }
    Ok(())
}

impl TextureStore {
    /// Also covers two external bindings of one GPU resource.
    pub(crate) fn is_attached(&self, id: TextureId) -> bool {
        if self.drawn_into[0].is_none() {
            return false;
        }
        if self.drawn_into.contains(&Some(id)) {
            return true;
        }
        if self.copies.external.is_empty() {
            return false;
        }
        let other = self.copies.external.get(&id).or_else(|| self.texture(id));
        other.is_some_and(|image| self.has_color_attachment(image))
    }

    pub(crate) fn has_attachment(&self, image: &wgpu::Texture) -> bool {
        self.has_color_attachment(image)
            || self
                .active_depth
                .is_some_and(|depth| self.texture(depth.id) == Some(image))
    }

    fn has_color_attachment(&self, image: &wgpu::Texture) -> bool {
        self.drawn_into
            .iter()
            .flatten()
            .any(|id| self.texture(*id) == Some(image))
    }

    pub(crate) fn check_depth_read(
        &self,
        gpu: &Gpu,
        image: &wgpu::Texture,
        aspect: TextureAspect,
    ) -> Result<(), String> {
        let Some(depth) = self
            .active_depth
            .filter(|d| self.texture(d.id) == Some(image))
        else {
            return Ok(());
        };
        let read_only = match aspect {
            TextureAspect::DepthOnly => depth.depth_read_only,
            TextureAspect::StencilOnly => depth.stencil_read_only,
            TextureAspect::All => false,
        };
        if !read_only {
            return Err(
                "sampling an active depth or stencil aspect requires it to be read-only".into(),
            );
        }
        if !gpu
            .adapter()
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::READ_ONLY_DEPTH_STENCIL)
        {
            return Err(
                "this device cannot sample an attached read-only depth or stencil aspect".into(),
            );
        }
        Ok(())
    }

    /// Resolve only a single layer of a depth attachment. A set with colors
    /// always uses depth layer zero, even when the colors are on a cube face.
    pub(crate) fn depth_view(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        library: &TextureLibrary,
        stats: &mut RenderStats,
        (id, level, layer): (TextureId, u32, u32),
    ) -> Result<wgpu::TextureView, RenderError> {
        let invalid =
            || RenderError::Attachment(format!("invalid depth and stencil target {id:?}"));
        let source = library.get(id).ok_or_else(invalid)?;
        let descriptor = source.descriptor();
        if descriptor.format != TextureFormat::Depth24PlusStencil8
            || *source.content() != rpixi_core::interface::TextureContent::Gpu
            || descriptor.mip_level_count <= level
            || descriptor.shape.layers(level) <= layer
        {
            return Err(invalid());
        }
        self.synchronize(gpu, resources, source, stats, id)
            .ok_or_else(invalid)?;
        let image = self.texture(id).ok_or_else(invalid)?;
        if image.format() != crate::target::DEPTH_STENCIL
            || image.dimension() != wgpu::TextureDimension::D2
            || image.width() != descriptor.width
            || image.height() != descriptor.height
            || image.depth_or_array_layers() != descriptor.shape.layers(0)
            || image.mip_level_count() <= level
            || image.sample_count() != if descriptor.antialias { 4 } else { 1 }
            || !image
                .usage()
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            return Err(invalid());
        }
        Ok(super::subresource(image, level, layer))
    }

    /// A color target's automatic depth attachment. A new allocation or
    /// a different subresource cannot expose an earlier allocation's depth.
    pub(crate) fn kept_depth(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        library: &TextureLibrary,
        stats: &mut RenderStats,
        (id, level, layer): (TextureId, u32, u32),
    ) -> Result<wgpu::Texture, RenderError> {
        let source = library.render_color(id, level, layer)?;
        let missing = || RenderError::Attachment("the selected target has no stored depth".into());
        self.synchronize(gpu, resources, source, stats, id)
            .ok_or_else(missing)?;
        self.copies
            .entries
            .get(&id)
            .and_then(|entry| entry.targets.iter().find(|(at, _)| *at == (level, layer)))
            .and_then(|(_, target)| target.kept_depth())
            .cloned()
            .ok_or_else(missing)
    }

    pub(crate) fn take_set(
        &mut self,
        gpu: &Gpu,
        resources: &mut GpuResources,
        library: &TextureLibrary,
        stats: &mut RenderStats,
        (set_id, set): (AttachmentSetId, &AttachmentSet),
        (level, layer): (u32, u32),
    ) -> Result<Attachments, RenderError> {
        let error = RenderError::Attachment;
        if set.colors.len() > 4 {
            return Err(error("at most four color attachments are supported".into()));
        }
        let mut fresh = false;
        let mut explicit = if let Some(depth) = set.depth_stencil {
            let source = library
                .get(depth.id)
                .ok_or_else(|| error("missing depth attachment".into()))?;
            let descriptor = source.descriptor();
            fresh = descriptor.antialias
                && descriptor.shape == TextureShape::D2
                && descriptor.mip_level_count == 1
                && !source.is_unloaded(source.revision())
                && !self.copies.entries.contains_key(&depth.id)
                && !self.copies.external.contains_key(&depth.id);
            let level = if descriptor.mip_level_count == 1 {
                0
            } else {
                level
            };
            let layer = if set.colors.is_empty() { layer } else { 0 };
            let view = self.depth_view(gpu, resources, library, stats, (depth.id, level, layer))?;
            if set.colors.is_empty() {
                let mut target = Attachments::new(
                    view.clone(),
                    descriptor.level_size(level),
                    view.texture().sample_count(),
                    false,
                );
                self.active_depth = Some(depth);
                target.explicit = Some(Box::new((depth, view)));
                return Ok(target);
            }
            Some(Box::new((depth, view)))
        } else if set.colors.is_empty() {
            return Err(error("the attachment set is empty".into()));
        } else {
            None
        };
        let mut formats = [wgpu::TextureFormat::Rgba8Unorm; 4];
        let mut ids = [None; 4];
        for (index, color) in set.colors.iter().enumerate() {
            let id = color.id;
            let source = library.render_color(id, level, layer)?;
            let descriptor = source.descriptor();
            let invalid = || {
                error(format!(
                    "color {index} needs a compatible renderable texture"
                ))
            };
            self.synchronize(gpu, resources, source, stats, id)
                .ok_or_else(invalid)?;
            let texture = self.texture(id).ok_or_else(invalid)?;
            let format = texture.format();
            if descriptor.antialias && super::integer_format(format) {
                return Err(error(format!(
                    "color {index} is {format:?} and cannot be resolved from multisampling"
                )));
            }
            if !texture
                .usage()
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
                || format.is_depth_stencil_format()
                || texture.sample_count() != 1
                || texture.width() != descriptor.width
                || texture.height() != descriptor.height
                || texture.dimension()
                    != view_dimension(descriptor.shape).compatible_texture_dimension()
                || texture.depth_or_array_layers() != descriptor.shape.layers(0)
                || texture.mip_level_count() <= level
                || descriptor.antialias && sample_count(gpu, format, true) != 4
            {
                return Err(invalid());
            }
            if ids[..index]
                .iter()
                .flatten()
                .any(|other| self.texture(*other) == Some(texture))
            {
                return Err(error(format!("color {index} aliases an earlier texture")));
            }
            ids[index] = Some(id);
            formats[index] = format;
        }
        attachment_cost(&formats[..set.colors.len()], gpu.limits())?;

        let first = set.colors[0].id;
        let place = (first, level, layer);
        let mut target = self.take_target(gpu, resources, library, stats, place)?;
        for &color in &set.colors[1..] {
            match self.take_target(gpu, resources, library, stats, (color.id, level, layer)) {
                Ok(mut additional) => {
                    additional.set_place(level, layer);
                    additional.configure(None, color, false, None, None);
                    target.additional.push((color.id, additional));
                }
                Err(reason) => {
                    self.return_target(resources, place, target);
                    return Err(reason);
                }
            }
        }
        // No copy or resolve can preserve individual MSAA depth and stencil
        // samples. Only replace a new, private allocation, before any view of
        // it has escaped. A texture used first by another set already wins.
        if fresh
            && let Some(pair) = explicit.as_mut()
            && let Some(entry) = self.copies.entries.get_mut(&pair.0.id)
            && let Some(handle) = entry.handle
            && let Some(kept) = target.take_automatic_depth(set_id)
        {
            resources.release_texture(handle);
            entry.handle = Some(kept.handle);
            entry.texture = kept.view.texture().clone();
            entry.binding.view = kept.view;
            pair.1 = super::subresource(&entry.texture, 0, 0);
        }
        target.explicit = explicit;
        self.active_depth = set.depth_stencil;
        self.drawn_into = ids;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;
    use wgpu::TextureFormat::*;

    #[test]
    fn checks_format_cost_and_alignment_in_attachment_order() {
        let mut limits = wgpu::Limits::downlevel_webgl2_defaults();
        attachment_cost(&[Rgba8Unorm; 4], &limits).unwrap();
        assert!(attachment_cost(&[Rgba32Float; 3], &limits).is_err());
        assert!(attachment_cost(&[Depth24PlusStencil8], &limits).is_err());
        limits.max_color_attachments = 1;
        assert!(attachment_cost(&[R8Uint; 2], &limits).is_err());
        limits.max_color_attachments = 2;
        limits.max_color_attachment_bytes_per_sample = 5;
        attachment_cost(&[R32Uint, R8Uint], &limits).unwrap();
        assert!(attachment_cost(&[R8Uint, R32Uint], &limits).is_err());
    }
}
