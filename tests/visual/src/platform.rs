//! Lets the assets of rpixi read the files of the upstream checkout.

use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use rpixi::assets::NativePlatform as SystemPlatform;
#[cfg(target_arch = "wasm32")]
use rpixi::assets::WebPlatform as SystemPlatform;
use rpixi::assets::{
    AssetError, AssetLimits, Bytes, DecodeOptions, ImageData, ImageFormat, LocalFuture, Platform,
    SvgOptions,
};

use crate::scene::Assets;

/// Where the upstream checkout seems to be. Nothing is ever sent there.
const ROOT: &str = "https://upstream.invalid/";
/// What names in the upstream scenes refer to.
const BASE: &str = "https://upstream.invalid/tests/visual/assets/";

/// Reads files through [`Assets`], which keep the reference pictures away from scenes, and leaves everything else to the
/// system.
pub struct UpstreamPlatform {
    files: Assets,
    system: SystemPlatform,
}

impl UpstreamPlatform {
    pub fn new(files: Assets) -> Self {
        Self {
            files,
            system: SystemPlatform::new(),
        }
    }
}

impl Platform for UpstreamPlatform {
    fn fetch(&self, url: &str, limits: AssetLimits) -> LocalFuture<Result<Bytes, AssetError>> {
        if url.starts_with("data:") {
            return self.system.fetch(url, limits);
        }
        let path = url
            .strip_prefix(ROOT)
            .and_then(|path| path.split(['?', '#']).next())
            .map(str::to_owned);
        let files = self.files.clone();
        let url = url.to_owned();
        Box::pin(async move {
            let path = path.ok_or(AssetError::NotFound(url))?;
            let file = files.load_upstream(&path).await;
            file.map(Bytes::from)
                .map_err(|error| AssetError::Io(error.to_string()))
        })
    }

    fn decode_image(
        &self,
        bytes: Bytes,
        options: DecodeOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        self.system.decode_image(bytes, options)
    }

    fn draw_svg(
        &self,
        source: String,
        options: SvgOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        self.system.draw_svg(source, options)
    }

    fn decompress_font(&self, bytes: Bytes) -> LocalFuture<Result<Bytes, AssetError>> {
        self.system.decompress_font(bytes)
    }

    fn supports(&self, format: ImageFormat) -> LocalFuture<bool> {
        self.system.supports(format)
    }

    fn sleep(&self, duration: Duration) -> LocalFuture<()> {
        self.system.sleep(duration)
    }

    fn base_url(&self) -> String {
        BASE.to_owned()
    }
}
