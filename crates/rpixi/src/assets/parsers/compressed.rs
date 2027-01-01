// Ported from PixiJS v8.24.0 src/compressed-textures: astc/loadASTC.ts, dds/loadDDS.ts, ktx/loadKTX.ts, ktx2/loadKTX2.ts
// and shared/resolveCompressedTextureUrl.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::interface::{Texture, TextureDescriptor, TextureFrame};
use rpixi_core::shapes::Rectangle;

use super::texture::{TextureOptions, unload_textures};
use crate::assets::compressed::{ContainerKind, is_format_name};
use crate::assets::url::{has_extension, retina_prefix};
use crate::assets::{
    Asset, AssetError, LoadContext, LoaderParser, LocalFuture, ResolveParser, ResolvedAsset,
    ResolvedSrc,
};

/// Loads the textures of one kind of files without decoding them.
pub(in crate::assets) struct LoadCompressed(pub ContainerKind);

impl LoaderParser for LoadCompressed {
    fn id(&self) -> &str {
        &self.0.extension()[1..]
    }

    fn name(&self) -> &str {
        match self.0 {
            ContainerKind::Astc => "loadASTC",
            ContainerKind::Dds => "loadDDS",
            ContainerKind::Ktx => "loadKTX",
            ContainerKind::Ktx2 => "loadKTX2",
        }
    }

    fn priority(&self) -> i32 {
        2
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        has_extension(url, &[self.0.extension()])
    }

    fn load(
        &self,
        url: &str,
        asset: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let bytes = ctx.fetch(url);
        let (ctx, url, kind) = (ctx.clone(), url.to_owned(), self.0);
        let options = TextureOptions::from_data(&asset.data);
        let srgb = asset.data.flag("srgb").unwrap_or(false);
        Box::pin(async move {
            let bytes = bytes.await?;
            let container = kind.read(&bytes, srgb)?;
            let (width, height) = container.whole_size();
            ctx.limits().check_image(width, height)?;
            if !ctx.supports_format(container.format) {
                return Err(AssetError::Unsupported(format!(
                    "the GPU does not support textures in the format {:?}, the asset needs another file for it",
                    container.format
                )));
            }
            let by_options = options.descriptor(width, height, &url);
            let descriptor = TextureDescriptor {
                format: container.format,
                alpha_mode: options.alpha_mode.unwrap_or(container.alpha_mode),
                generate_mipmaps: false,
                mip_level_count: container.levels.len() as u32,
                ..by_options
            };
            let resolution = descriptor.resolution;
            let levels = container.take_levels(&bytes);
            let texture = ctx.create_texture(&url, descriptor, levels).await?;
            if (width, height) == (container.width, container.height) {
                return Ok(Asset::Texture(texture));
            }
            let size = [container.width, container.height].map(|side| side as f32 / resolution);
            let frame = TextureFrame {
                frame: Some(Rectangle::new(0.0, 0.0, size[0], size[1])),
                ..TextureFrame::default()
            };
            Ok(Asset::Texture(Texture::new(texture.source(), frame)))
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

/// Finds out the format from names such as `image.bc7.dds`.
pub(in crate::assets) struct ResolveCompressed;

impl ResolveParser for ResolveCompressed {
    fn test(&self, url: &str) -> bool {
        ContainerKind::ALL
            .iter()
            .any(|kind| has_extension(url, &[kind.extension()]))
    }

    fn parse(&self, url: &str) -> ResolvedSrc {
        let path = url.split(['?', '#']).next().unwrap_or_default();
        let mut parts = path.rsplit('.');
        let extension = parts.next().unwrap_or_default();
        let before = parts.next().filter(|_| parts.next().is_some());
        let format = match before {
            _ if is_format_name(extension) => Some(extension),
            Some(before) => Some(before).filter(|name| is_format_name(name)),
            None => Some(extension),
        };
        ResolvedSrc {
            format: format.map(str::to_owned),
            resolution: Some(retina_prefix(url).unwrap_or(1.0)),
            ..ResolvedSrc::new(url)
        }
    }
}
