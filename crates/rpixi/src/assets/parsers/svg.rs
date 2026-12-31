// Ported from PixiJS v8.24.0 src/assets/loader/parsers/textures/loadSVG.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::graphics::GraphicsContext;

use super::texture::unload_textures;
use crate::assets::types::is_truthy;
use crate::assets::url::{has_extension, is_data_url_of, resolution_of_url};
use crate::assets::{
    Asset, AssetError, LoadContext, LoaderParser, LocalFuture, ResolvedAsset, SvgOptions,
    TextureOptions,
};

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
        let default = ctx.shared.preferences.get().parse_as_graphics_context;
        let own = asset.data.get("parseAsGraphicsContext").map(is_truthy);
        let is_context = own.unwrap_or(default);
        Box::pin(async move {
            let source = ctx.fetch_text(&url).await?;
            if is_context {
                let context = GraphicsContext::new();
                context
                    .svg(&source)
                    .map_err(|error| AssetError::invalid("SVG file", error))?;
                return Ok(Asset::GraphicsContext(context));
            }

            let data = &asset.data;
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
        if let Asset::GraphicsContext(context) = &asset {
            // Others can still hold it, and show nothing then.
            context.clear();
        }
        unload_textures(asset, ctx)
    }
}
