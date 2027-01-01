use rpixi_core::interface::{
    Counters, RenderError, RenderFrame, RenderOptions, RenderTarget, Renderer, Texture, TextureId,
    TextureLibrary,
};

use crate::filter::image;

/// Replaces what is in `target` by a texture, in its own size from the corner.
///
/// Texts with filters in their style need it. What they show has to be there before the frame is made, but
/// [`WgpuRenderer::filter_texture`](crate::WgpuRenderer::filter_texture) returns a new texture.
pub fn copy_texture(
    renderer: &mut dyn Renderer,
    library: &mut TextureLibrary,
    texture: &Texture,
    target: TextureId,
) -> Result<(), RenderError> {
    let descriptor = library.get(target).ok_or(RenderError::Target(target))?;
    let resolution = descriptor.descriptor().resolution;
    let layout = library.layout(texture);
    let Some((groups, root)) = layout.and_then(|layout| image::groups(texture, &layout, &[]))
    else {
        return Ok(());
    };
    let mut frame = RenderFrame {
        root,
        groups: &groups,
        textures: library,
        resolution,
        counters: Counters::default(),
    };
    let options = RenderOptions {
        target: RenderTarget::texture(target),
        clear: Some([0.0; 4]),
        transform: None,
    };
    renderer.render(&mut frame, &options)
}
