use std::collections::HashMap;
use std::sync::Arc;

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::roxmltree::{Document, ParsingOptions};
use resvg::usvg::{ImageHrefResolver, ImageKind, ImageRendering, Options, Resolvers, Tree};

use super::circle::{self, Circle};
use super::fonts::{self, FONTS};
use super::size::Layout;
use super::{SvgOptions, colors, depth, guard};
use crate::assets::image::{self, ImageData, ImageFormat};
use crate::assets::{AssetError, AssetLimits};

/// The parser refuses 1024 elements in each other, this times as many are allowed if the way leads through links.
const PATH_PER_DEPTH: u32 = 8;

/// Draws a document like Chrome. This can take very long and needs much stack, see
/// `NativePlatform::draw_svg`.
pub fn draw(source: &str, options: &SvgOptions) -> Result<ImageData, AssetError> {
    let layout = Layout::new(source);
    let canvas = options.canvas((layout.width.into(), layout.height.into()))?;
    let limits = options.limits;
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: Box::new(move |mime, data, options, resolvers| {
                embedded_image(mime, data, options, resolvers, limits)
            }),
            // Neither files nor addresses, as in browsers.
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &FONTS,
    };
    let settings = Options {
        font_family: fonts::DEFAULT.to_owned(),
        font_size: 16.0,
        image_rendering: ImageRendering::Smooth,
        ..Options::default()
    };
    let document = layout.document((canvas.width as f32, canvas.height as f32));
    let (tree, is_circle) = read(&document, &settings, &resolvers)?;
    let mut pixels = Pixmap::new(canvas.width, canvas.height)
        .ok_or_else(|| AssetError::invalid("SVG file", "it has no pixels"))?;
    let scale = Transform::from_scale(
        (canvas.drawn_width / f64::from(layout.exact.0)) as f32,
        (canvas.drawn_height / f64::from(layout.exact.1)) as f32,
    );
    if !layout.is_blank {
        guard::check(&tree, scale, (canvas.width, canvas.height), limits)?;
        if is_circle && let Some(circle) = Circle::from_tree(&tree, scale) {
            circle.draw(&mut pixels);
        } else {
            resvg::render(&tree, scale, &mut pixels.as_mut());
        }
    }
    Ok(ImageData {
        width: canvas.width,
        height: canvas.height,
        pixels: pixels.take_demultiplied(),
    })
}

/// Whether entities make a small document so large that there may not be enough memory for it. Chrome refuses
/// documents with such entities in each other.
fn is_expanded_too_far(source: &str) -> bool {
    let entities: Vec<(&str, &str)> = source
        .split("<!ENTITY")
        .skip(1)
        .filter_map(|rest| {
            let (name, rest) = rest.trim_start().split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            Some((name, rest[1..].split(quote).next()?))
        })
        .collect();
    let mut sizes = HashMap::<&str, usize>::new();
    let expanded = |text: &str, sizes: &HashMap<&str, usize>| {
        let names = text
            .split('&')
            .skip(1)
            .filter_map(|rest| rest.split_once(';'));
        let sizes = names.filter_map(|(name, _)| sizes.get(name));
        sizes.fold(0, |sum: usize, size| sum.saturating_add(*size))
    };
    // The parser refuses more than ten in each other.
    for _ in 0..10 {
        for (name, value) in &entities {
            let size = expanded(value, &sizes).saturating_add(value.len());
            let known = sizes.entry(name).or_default();
            *known = size.max(*known);
        }
    }
    expanded(source, &sizes) > (source.len() * 5).max(1_000_000)
}

fn read(
    source: &str,
    options: &Options,
    resolvers: &Resolvers,
) -> Result<(Tree, bool), AssetError> {
    let invalid = |message: &dyn ToString| AssetError::invalid("SVG file", message.to_string());
    let parse = |source| {
        let options = ParsingOptions {
            allow_dtd: true,
            ..ParsingOptions::default()
        };
        Document::parse_with_options(source, options)
    };
    if is_expanded_too_far(source) {
        return Err(invalid(&"its entities make it too large"));
    }
    let mut xml = parse(source).map_err(|error| invalid(&error))?;
    let rewritten = colors::rewrite(&xml);
    // Changes in entities can go wrong.
    if let Some(Ok(document)) = rewritten.as_deref().map(parse) {
        xml = document;
    }
    if !depth::is_within(&xml, options.max_depth * PATH_PER_DEPTH) {
        return Err(invalid(&"it is nested too deeply or refers to itself"));
    }
    let tree = Tree::from_xmltree(&xml, options, resolvers).map_err(|error| invalid(&error))?;
    Ok((tree, circle::is_single_circle(&xml)))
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
    let layout = Layout::new(str::from_utf8(&data).ok()?);
    let document = layout.document((layout.width, layout.height));
    let (tree, _) = read(&document, &options, resolvers).ok()?;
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
