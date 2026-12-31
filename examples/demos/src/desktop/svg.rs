//! SVG files as Chrome has drawn them. The rasterizer of the desktop has other edges, and pictures of demos that show
//! such a file are not about them.

use std::cell::RefCell;
use std::error::Error;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;
use std::{fs, io};

use demos::list::Entry;
use rpixi::assets::{
    AssetError, AssetLimits, Bytes, DecodeOptions, ImageData, ImageFormat, LocalFuture,
    NativePlatform, Platform, SvgOptions,
};
use serde::{Deserialize, Serialize};

/// The part of `result.json` of PixiJS that matters here.
#[derive(Deserialize)]
struct Reference {
    svgs: Vec<Svg>,
}

#[derive(Deserialize)]
struct Svg {
    /// Below `reference`.
    file: String,
    /// Next to `result.json`.
    picture: String,
    resolution: f64,
    hash: String,
}

/// What `compare` wants to know.
#[derive(Clone, Serialize, PartialEq)]
pub struct UsedSvg {
    file: String,
    hash: String,
}

struct Picture {
    source: String,
    resolution: f64,
    image: ImageData,
    used: UsedSvg,
}

/// The files that a demo has under `rasterized` in `tests/demos.toml`.
#[derive(Clone, Default)]
pub struct Rasterized {
    pictures: Rc<Vec<Picture>>,
    used: Rc<RefCell<Vec<UsedSvg>>>,
}

impl Rasterized {
    pub fn open(root: &Path, reference: &Path, entry: &Entry) -> Result<Self, Box<dyn Error>> {
        if entry.rasterized.is_empty() {
            return Ok(Self::default());
        }
        let cell = if entry.p_gpu == "unsupported" {
            "p_gl"
        } else {
            "p_gpu"
        };
        let directory = root.join("target/demos/pixi").join(cell).join(&entry.id);
        let result = fs::read(directory.join("result.json")).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => {
                "it shows an SVG file as Chrome has drawn it, so the command pixi has to run first".into()
            }
            _ => Box::<dyn Error>::from(error),
        })?;
        let result: Reference = serde_json::from_slice(&result)?;
        let mut pictures = Vec::new();
        for svg in result.svgs {
            let picture = image::open(directory.join(&svg.picture))?.into_rgba8();
            let source = fs::read(reference.join(&svg.file))?;
            pictures.push(Picture {
                source: String::from_utf8_lossy(&source).into_owned(),
                resolution: svg.resolution,
                image: ImageData {
                    width: picture.width(),
                    height: picture.height(),
                    pixels: picture.into_raw(),
                },
                used: UsedSvg {
                    file: svg.file,
                    hash: svg.hash,
                },
            });
        }
        Ok(Self {
            pictures: Rc::new(pictures),
            used: Rc::default(),
        })
    }

    /// Everything else is up to `system`.
    pub fn platform(&self, system: NativePlatform) -> impl Platform + 'static {
        SvgPlatform {
            system,
            rasterized: self.clone(),
        }
    }

    /// Those that the demo has loaded.
    pub fn used(&self) -> Vec<UsedSvg> {
        self.used.borrow().clone()
    }
}

struct SvgPlatform {
    system: NativePlatform,
    rasterized: Rasterized,
}

impl Platform for SvgPlatform {
    fn draw_svg(
        &self,
        source: String,
        options: SvgOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        let mut pictures = self.rasterized.pictures.iter();
        let picture = pictures
            .find(|picture| picture.source == source && picture.resolution == options.resolution);
        let Some(picture) = picture else {
            return self.system.draw_svg(source, options);
        };
        let mut used = self.rasterized.used.borrow_mut();
        if !used.contains(&picture.used) {
            used.push(picture.used.clone());
        }
        Box::pin(std::future::ready(Ok(picture.image.clone())))
    }

    fn fetch(&self, url: &str, limits: AssetLimits) -> LocalFuture<Result<Bytes, AssetError>> {
        self.system.fetch(url, limits)
    }

    fn decode_image(
        &self,
        bytes: Bytes,
        options: DecodeOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        self.system.decode_image(bytes, options)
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
        self.system.base_url()
    }
}
