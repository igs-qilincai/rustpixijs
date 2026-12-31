// Ported from PixiJS v8.24.0 src/assets/loader/parsers/textures/loadTextures.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_core::interface::{AlphaMode, SamplerStyle, ScaleMode, TextureDescriptor, WrapMode};
use serde_json::Value;

use crate::assets::resolver::{IMAGE_EXTENSIONS, IMAGE_MIMES};
use crate::assets::url::{has_extension, is_data_url_of, resolution_of_url};
use crate::assets::{
    Asset, AssetData, AssetError, LoadContext, LoaderParser, LocalFuture, ResolvedAsset,
};

/// How to create the texture of an image. Turns into the [`AssetData`] of an asset and can be read from
/// that of a manifest, where the names are those of PixiJS, such as `scaleMode` and `addressMode`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextureOptions {
    /// Pixels per logical unit. By default from the name of the file, as in `image@2x.png`.
    pub resolution: Option<f32>,
    pub alpha_mode: Option<AlphaMode>,
    /// All filters.
    pub scale_mode: Option<ScaleMode>,
    pub mag_filter: Option<ScaleMode>,
    pub min_filter: Option<ScaleMode>,
    pub mipmap_filter: Option<ScaleMode>,
    /// Along u, v and w.
    pub address_mode: [Option<WrapMode>; 3],
    pub max_anisotropy: Option<u16>,
    pub lod_min_clamp: Option<f32>,
    pub lod_max_clamp: Option<f32>,
    /// Lets the renderer create smaller versions of the image.
    pub generate_mipmaps: Option<bool>,
}

const ADDRESS_KEYS: [&str; 3] = ["addressModeU", "addressModeV", "addressModeW"];

impl TextureOptions {
    pub fn with_resolution(mut self, resolution: f32) -> Self {
        self.resolution = Some(resolution);
        self
    }

    pub fn with_alpha_mode(mut self, mode: AlphaMode) -> Self {
        self.alpha_mode = Some(mode);
        self
    }

    pub fn with_scale_mode(mut self, mode: ScaleMode) -> Self {
        self.scale_mode = Some(mode);
        self
    }

    /// Along all axes.
    pub fn with_address_mode(mut self, mode: WrapMode) -> Self {
        self.address_mode = [Some(mode); 3];
        self
    }

    pub fn with_mipmaps(mut self) -> Self {
        self.generate_mipmaps = Some(true);
        self
    }

    /// Reads the options. Values that make no sense are ignored.
    pub fn from_data(data: &AssetData) -> Self {
        let scale_mode = |key| match data.text(key)? {
            "nearest" => Some(ScaleMode::Nearest),
            "linear" => Some(ScaleMode::Linear),
            _ => None,
        };
        let address_mode = |key| match data.text(key)? {
            "clamp-to-edge" => Some(WrapMode::ClampToEdge),
            "repeat" => Some(WrapMode::Repeat),
            "mirror-repeat" => Some(WrapMode::MirrorRepeat),
            _ => None,
        };
        let all_axes = address_mode("addressMode");
        Self {
            resolution: data
                .number("resolution")
                .map(|value| value as f32)
                .filter(|value| value.is_finite() && *value > 0.0),
            alpha_mode: match data.text("alphaMode") {
                Some("premultiply-alpha-on-upload") => Some(AlphaMode::PremultiplyOnUpload),
                Some("premultiplied-alpha") => Some(AlphaMode::Premultiplied),
                Some("no-premultiply-alpha") => Some(AlphaMode::Straight),
                _ => None,
            },
            scale_mode: scale_mode("scaleMode"),
            mag_filter: scale_mode("magFilter"),
            min_filter: scale_mode("minFilter"),
            mipmap_filter: scale_mode("mipmapFilter"),
            address_mode: ADDRESS_KEYS.map(|key| address_mode(key).or(all_axes)),
            max_anisotropy: data
                .number("maxAnisotropy")
                .map(|value| value.clamp(1.0, 16.0) as u16),
            lod_min_clamp: data.number("lodMinClamp").map(|value| value as f32),
            lod_max_clamp: data.number("lodMaxClamp").map(|value| value as f32),
            generate_mipmaps: data.flag("autoGenerateMipmaps"),
        }
    }

    /// The sampler with these options.
    pub fn style(&self) -> SamplerStyle {
        let default = SamplerStyle::default();
        let filter = |own: Option<ScaleMode>, default| own.or(self.scale_mode).unwrap_or(default);
        let [u, v, w] = self.address_mode;
        SamplerStyle {
            wrap: [
                u.unwrap_or(default.wrap[0]),
                v.unwrap_or(default.wrap[1]),
                w.unwrap_or(default.wrap[2]),
            ],
            mag_filter: filter(self.mag_filter, default.mag_filter),
            min_filter: filter(self.min_filter, default.min_filter),
            mipmap_filter: filter(self.mipmap_filter, default.mipmap_filter),
            lod_min_clamp: self.lod_min_clamp.unwrap_or(default.lod_min_clamp),
            lod_max_clamp: self.lod_max_clamp.unwrap_or(default.lod_max_clamp),
            max_anisotropy: self.max_anisotropy.unwrap_or(default.max_anisotropy),
            compare: None,
        }
    }

    /// Describes a texture with these options. The resolution comes from the URL if there is no other.
    pub fn descriptor(&self, width: u32, height: u32, url: &str) -> TextureDescriptor {
        let by_name = resolution_of_url(url).map(|resolution| resolution as f32);
        let generate_mipmaps = self.generate_mipmaps.unwrap_or(false);
        let resolution = self
            .resolution
            .or(by_name.filter(|value| value.is_finite() && *value > 0.0));
        TextureDescriptor {
            resolution: resolution.unwrap_or(1.0),
            alpha_mode: self.alpha_mode.unwrap_or_default(),
            generate_mipmaps,
            mip_level_count: if generate_mipmaps {
                width.max(height).max(1).ilog2() + 1
            } else {
                1
            },
            style: self.style(),
            ..TextureDescriptor::new(width, height)
        }
    }
}

impl From<TextureOptions> for AssetData {
    fn from(options: TextureOptions) -> Self {
        let mut data = Self::new();
        let mut set = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                data = std::mem::take(&mut data).with(key, value);
            }
        };
        let scale_mode = |mode: Option<ScaleMode>| {
            mode.map(|mode| match mode {
                ScaleMode::Nearest => "nearest".into(),
                ScaleMode::Linear => "linear".into(),
            })
        };
        set("resolution", options.resolution.map(Value::from));
        set(
            "alphaMode",
            options.alpha_mode.map(|mode| match mode {
                AlphaMode::PremultiplyOnUpload => "premultiply-alpha-on-upload".into(),
                AlphaMode::Premultiplied => "premultiplied-alpha".into(),
                AlphaMode::Straight => "no-premultiply-alpha".into(),
            }),
        );
        set("scaleMode", scale_mode(options.scale_mode));
        set("magFilter", scale_mode(options.mag_filter));
        set("minFilter", scale_mode(options.min_filter));
        set("mipmapFilter", scale_mode(options.mipmap_filter));
        for (key, mode) in ADDRESS_KEYS.into_iter().zip(options.address_mode) {
            let name = mode.map(|mode| match mode {
                WrapMode::ClampToEdge => "clamp-to-edge".into(),
                WrapMode::Repeat => "repeat".into(),
                WrapMode::MirrorRepeat => "mirror-repeat".into(),
            });
            set(key, name);
        }
        set("maxAnisotropy", options.max_anisotropy.map(Value::from));
        set("lodMinClamp", options.lod_min_clamp.map(Value::from));
        set("lodMaxClamp", options.lod_max_clamp.map(Value::from));
        set(
            "autoGenerateMipmaps",
            options.generate_mipmaps.map(Value::from),
        );
        data
    }
}

pub(in crate::assets) struct LoadTexture;

impl LoaderParser for LoadTexture {
    fn id(&self) -> &str {
        "texture"
    }

    fn name(&self) -> &str {
        "loadTextures"
    }

    fn priority(&self) -> i32 {
        2
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        is_data_url_of(url, &IMAGE_MIMES) || has_extension(url, &IMAGE_EXTENSIONS)
    }

    fn load(
        &self,
        url: &str,
        asset: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let bytes = ctx.fetch(url);
        let (ctx, url) = (ctx.clone(), url.to_owned());
        let options = TextureOptions::from_data(&asset.data);
        Box::pin(async move {
            let is_premultiplied = options.alpha_mode == Some(AlphaMode::Premultiplied);
            let image = ctx.decode_image(bytes.await?, is_premultiplied).await?;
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

pub(super) fn unload_textures(
    asset: Asset,
    ctx: &LoadContext,
) -> LocalFuture<Result<(), AssetError>> {
    let ctx = ctx.clone();
    Box::pin(async move {
        match asset {
            Asset::Texture(texture) => ctx.unload_texture(&texture).await?,
            Asset::Textures(textures) => {
                for texture in textures.iter() {
                    ctx.unload_texture(texture).await?;
                }
            }
            _ => {}
        }
        Ok(())
    })
}
