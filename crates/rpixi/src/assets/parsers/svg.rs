// Ported from PixiJS v8.24.0 src/assets/loader/parsers/textures/loadSVG.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use super::texture::unload_textures;
use crate::assets::url::{has_extension, is_data_url_of, resolution_of_url};
use crate::assets::{
    Asset, AssetError, LoadContext, LoaderParser, LocalFuture, ResolvedAsset, SvgOptions,
    TextureOptions,
};

/// Reads SVG files as shapes. rpixi has nothing for this yet; see
/// [`Assets::set_svg_backend`](super::super::Assets::set_svg_backend).
pub trait SvgBackend {
    /// Reads the shapes for a graphics context, for assets with `parseAsGraphicsContext`. As in PixiJS,
    /// `viewBox` and transforms are ignored.
    fn parse(&self, source: &str) -> Result<Asset, AssetError>;
}

pub(in crate::assets) struct LoadSvg;

impl LoaderParser for LoadSvg {
    fn id(&self) -> &str {
        "svg"
    }

    fn name(&self) -> &str {
        "loadSVG"
    }

    fn priority(&self) -> i32 {
        0
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        is_data_url_of(url, &["image/svg+xml"]) || has_extension(url, &[".svg"])
    }

    fn load(
        &self,
        url: &str,
        asset: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let (ctx, asset, url) = (ctx.clone(), asset.clone(), url.to_owned());
        Box::pin(async move {
            let data = &asset.data;
            let parse_shapes = data.flag("parseAsGraphicsContext");
            if parse_shapes.unwrap_or(ctx.shared.preferences.get().parse_as_graphics_context) {
                let backend = ctx.shared.svg.borrow().clone();
                let Some(backend) = backend else {
                    return Err(AssetError::Unsupported(
                        "SVG files as shapes need Assets::set_svg_backend".to_owned(),
                    ));
                };
                return backend.parse(&ctx.fetch_text(&url).await?);
            }

            let source = ctx.fetch_text(&url).await?;
            let mut options = TextureOptions::from_data(data);
            let own_resolution = data.number("resolution");
            let resolution = own_resolution
                .filter(|_| options.resolution.is_some())
                .or_else(|| resolution_of_url(&url))
                .unwrap_or(1.0);
            options.resolution = Some(resolution as f32);
            let drawing = SvgOptions {
                width: data.number("width"),
                height: data.number("height"),
                resolution,
                limits: ctx.limits(),
            };
            let image = ctx.draw_svg(source, drawing).await?;
            let descriptor = options.descriptor(image.width, image.height, &url);
            let texture = ctx.create_texture(&url, descriptor, vec![image.pixels]);
            Ok(Asset::Texture(texture.await?))
        })
    }

    fn unload(
        &self,
        asset: Asset,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<(), AssetError>> {
        unload_textures(asset, ctx)
    }
}
