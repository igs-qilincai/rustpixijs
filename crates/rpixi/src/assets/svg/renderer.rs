use std::sync::{Arc, LazyLock};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::roxmltree::{Document, ParsingOptions};
use resvg::usvg::{
    FontdbResolver, ImageHrefResolver, ImageKind, ImageRendering, Options, Resolvers, Tree,
    fontdb::Database,
};

use super::size::Sized;
use super::{SvgOptions, depth, guard, size};
use crate::assets::image::{self, ImageData, ImageFormat};
use crate::assets::{AssetError, AssetLimits};

/// What Chrome in English uses for text that names no font.
const FONT: &str = if cfg!(target_os = "macos") {
    "Times"
} else {
    "Times New Roman"
};

/// The parser refuses 1024 elements in each other, this times as many are allowed if the way leads through links.
const PATH_PER_DEPTH: u32 = 8;

/// The fonts of the system, which are looked for when there is text for the first time.
static FONTS: LazyLock<FontdbResolver> = LazyLock::new(|| {
    FontdbResolver::new(|| {
        let mut fonts = Database::new();
        fonts.load_system_fonts();
        if cfg!(target_os = "macos") {
            fonts.set_serif_family(FONT);
            fonts.set_sans_serif_family("Helvetica");
            fonts.set_cursive_family("Apple Chancery");
            fonts.set_fantasy_family("Papyrus");
            fonts.set_monospace_family("Menlo");
        }
        fonts
    })
});

/// Draws a document like Chrome. This can take very long and needs much stack, see
/// `NativePlatform::draw_svg`.
pub fn draw(source: &str, options: &SvgOptions) -> Result<ImageData, AssetError> {
    let document = size::resolve(source);
    let canvas = options.canvas((document.width.into(), document.height.into()))?;
    let limits = options.limits;
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: Box::new(move |mime, data, options, resolvers| {
                embedded_image(mime, data, options, resolvers, limits)
            }),
            // Neither files nor addresses, as in browsers.
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &*FONTS,
    };
    let settings = Options {
        font_family: FONT.to_owned(),
        font_size: 16.0,
        image_rendering: ImageRendering::Smooth,
        ..Options::default()
    };
    let tree = read(&document, &settings, &resolvers)?;
    let mut pixels = Pixmap::new(canvas.width, canvas.height)
        .ok_or_else(|| AssetError::invalid("SVG file", "it has no pixels"))?;
    let scale = Transform::from_scale(
        (canvas.drawn_width / f64::from(document.width)) as f32,
        (canvas.drawn_height / f64::from(document.height)) as f32,
    );
    if !document.is_blank {
        guard::check(&tree, scale, (canvas.width, canvas.height), limits)?;
        resvg::render(&tree, scale, &mut pixels.as_mut());
    }
    Ok(ImageData {
        width: canvas.width,
        height: canvas.height,
        pixels: pixels.take_demultiplied(),
    })
}

fn read(document: &Sized, options: &Options, resolvers: &Resolvers) -> Result<Tree, AssetError> {
    let invalid = |message: &dyn ToString| AssetError::invalid("SVG file", message.to_string());
    let xml_options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let xml = Document::parse_with_options(&document.source, xml_options)
        .map_err(|error| invalid(&error))?;
    if !depth::is_within(&xml, options.max_depth * PATH_PER_DEPTH) {
        return Err(invalid(&"it is nested too deeply or refers to itself"));
    }
    Tree::from_xmltree(&xml, options, resolvers).map_err(|error| invalid(&error))
}

/// Reads the image in a data URL.
fn embedded_image(
    mime: &str,
    data: Arc<Vec<u8>>,
    options: &Options,
    resolvers: &Resolvers,
    limits: AssetLimits,
) -> Option<ImageKind> {
    if data.starts_with(b"GIF8") {
        let (width, height) = image::gif_size(&data)?;
        limits.check_image(width, height).ok()?;
        return Some(ImageKind::GIF(data));
    }
    if ImageFormat::detect(&data).is_some() {
        return match image::inspect(&data, limits).ok()? {
            ImageFormat::Png => Some(ImageKind::PNG(data)),
            ImageFormat::Jpeg => Some(ImageKind::JPEG(data)),
            ImageFormat::Webp => Some(ImageKind::WEBP(data)),
            ImageFormat::Avif => None,
        };
    }
    if mime != "image/svg+xml" {
        return None;
    }
    // Documents in documents need the stack at the same time.
    let options = Options {
        max_depth: options.max_depth / 2,
        ..options.clone()
    };
    let document = size::resolve(str::from_utf8(&data).ok()?);
    let tree = read(&document, &options, resolvers).ok()?;
    Some(ImageKind::SVG(tree))
}

#[cfg(test)]
mod tests {
    use resvg::tiny_skia::PremultipliedColorU8;

    /// The colors that were drawn have to come back when a renderer multiplies them by alpha again.
    #[test]
    fn dividing_by_alpha_loses_nothing() {
        for alpha in 0..=255 {
            for value in 0..=alpha {
                let drawn = PremultipliedColorU8::from_rgba(value, 0, alpha, alpha).unwrap();
                let color = drawn.demultiply();
                let again = |value: u8| (u32::from(value) * u32::from(alpha) * 2 + 255) / 510;
                assert_eq!(again(color.red()), u32::from(value), "{value}, {alpha}");
                assert_eq!(again(color.blue()), u32::from(alpha));
            }
        }
    }
}
