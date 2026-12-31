// Ported from PixiJS v8.24.0 src/assets/loader/parsers/textures/loadSVG.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use super::texture::unload_textures;
use crate::assets::image::ImageData;
use crate::assets::url::{has_extension, is_data_url_of, parse_float, resolution_of_url};
use crate::assets::{
    Asset, AssetError, LoadContext, LoaderParser, LocalFuture, ResolvedAsset, TextureOptions,
};

/// An SVG file to draw, and how large.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgPicture {
    pub source: String,
    /// Size of the picture in pixels.
    pub width: u32,
    pub height: u32,
    /// Size to which the document is stretched, in pixels. Can be a fraction of a pixel smaller than the
    /// picture.
    pub drawn_width: f32,
    pub drawn_height: f32,
}

/// Reads SVG files in the two ways of PixiJS. rpixi has none yet; see
/// [`Assets::set_svg_backend`](super::super::Assets::set_svg_backend).
pub trait SvgBackend {
    /// Draws the document like a browser, with `viewBox` and the transforms of groups. Returns straight
    /// alpha.
    fn draw(&self, picture: SvgPicture) -> LocalFuture<Result<ImageData, AssetError>>;

    /// Reads the shapes for a graphics context, for assets with `parseAsGraphicsContext`. As in PixiJS,
    /// `viewBox` and transforms are ignored.
    fn parse(&self, source: &str) -> Result<Asset, AssetError>;
}

/// The size of an SVG image in Chrome if nothing else is asked for, in CSS pixels.
///
/// Lengths in percent do not count. If width or height is missing, it follows from the other one and the
/// proportions of `viewBox`. If both are missing, the image is as large as fits into 300 x 150.
pub fn svg_size(source: &str) -> (f32, f32) {
    const DEFAULT: (f32, f32) = (300.0, 150.0);
    let attributes = root_attributes(source);
    let find = |name: &str| {
        attributes
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| *value)
    };
    let width = find("width").and_then(length);
    let height = find("height").and_then(length);
    let is_stretched = find("preserveAspectRatio").is_some_and(|value| value.trim() == "none");
    let ratio = find("viewBox")
        .filter(|_| !is_stretched)
        .and_then(view_box_ratio);
    let (width, height) = match (width, height, ratio) {
        (Some(width), Some(height), _) => (width, height),
        (_, _, _) if is_stretched && find("viewBox").and_then(view_box_ratio).is_some() => DEFAULT,
        (Some(width), None, Some(ratio)) => (width, width / ratio),
        (None, Some(height), Some(ratio)) => (height * ratio, height),
        (None, None, Some(ratio)) if ratio > DEFAULT.0 / DEFAULT.1 => {
            (DEFAULT.0, DEFAULT.0 / ratio)
        }
        (None, None, Some(ratio)) => (DEFAULT.1 * ratio, DEFAULT.1),
        (width, height, None) => (width.unwrap_or(DEFAULT.0), height.unwrap_or(DEFAULT.1)),
    };
    (width.round(), height.round())
}

/// Names and values of the attributes of the first `svg` element.
fn root_attributes(source: &str) -> Vec<(&str, &str)> {
    let mut rest = source;
    // Skips the declaration, comments and the document type.
    let mut tag = loop {
        let Some(start) = rest.find('<') else {
            return Vec::new();
        };
        rest = &rest[start + 1..];
        let end = if rest.starts_with("!--") {
            "-->"
        } else if rest.starts_with(['!', '?']) {
            ">"
        } else {
            break rest;
        };
        let Some(at) = rest.find(end) else {
            return Vec::new();
        };
        rest = &rest[at + end.len()..];
    };
    let name_end = tag
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(tag.len());
    let name = &tag[..name_end];
    if name != "svg" && !name.ends_with(":svg") {
        return Vec::new();
    }
    tag = &tag[name_end..];
    let mut attributes = Vec::new();
    loop {
        tag = tag.trim_start();
        let Some((name, value)) = tag.split_once('=') else {
            break;
        };
        if name.contains(['>', '<']) {
            break;
        }
        let value = value.trim_start();
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            break;
        };
        let Some((value, next)) = value[1..].split_once(quote) else {
            break;
        };
        attributes.push((name.trim(), value));
        tag = next;
    }
    attributes
}

/// A length in CSS pixels, at the default font size. `None` for percentages and mistakes.
fn length(text: &str) -> Option<f32> {
    let text = text.trim();
    let number = parse_float(text)?;
    let unit = text.trim_start_matches(|c: char| c.is_ascii_digit() || "+-.".contains(c));
    let unit = match unit.strip_prefix(['e', 'E']) {
        // An exponent, unless it is the unit `em` or `ex`.
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit() || "+-".contains(c)) => {
            rest.trim_start_matches(|c: char| c.is_ascii_digit() || "+-".contains(c))
        }
        _ => unit,
    };
    let pixels = match unit.to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 101.6,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "em" | "rem" => 16.0,
        "ex" => 8.296_875,
        "vw" | "vh" | "vmin" | "vmax" => 0.0,
        _ => return None,
    };
    let value = (number * pixels) as f32;
    value.is_finite().then_some(value.max(0.0))
}

fn view_box_ratio(text: &str) -> Option<f32> {
    let mut numbers = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|part| !part.is_empty())
        .map(parse_float);
    let (_, _) = (numbers.next()??, numbers.next()??);
    let (width, height) = (numbers.next()??, numbers.next()??);
    let ratio = (width / height) as f32;
    (width > 0.0 && height > 0.0 && ratio.is_finite() && ratio > 0.0).then_some(ratio)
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
            let Some(backend) = ctx.shared.svg.borrow().clone() else {
                return Err(AssetError::Unsupported(
                    "SVG files need Assets::set_svg_backend".to_owned(),
                ));
            };
            let source = ctx.fetch_text(&url).await?;
            let parse_shapes = asset.data.flag("parseAsGraphicsContext");
            if parse_shapes.unwrap_or(ctx.shared.preferences.get().parse_as_graphics_context) {
                return backend.parse(&source);
            }

            let mut options = TextureOptions::from_data(&asset.data);
            let resolution = options
                .resolution
                .unwrap_or_else(|| resolution_of_url(&url).map_or(1.0, |value| value as f32));
            options.resolution = Some(resolution);
            let natural = svg_size(&source);
            let size = |key, natural: f32| {
                let own = asset.data.number(key).map(|value| value as f32);
                own.unwrap_or(natural) * resolution
            };
            let (drawn_width, drawn_height) = (size("width", natural.0), size("height", natural.1));
            // Too large numbers are clamped and then refused.
            let (width, height) = (drawn_width.ceil() as u32, drawn_height.ceil() as u32);
            ctx.limits().check_image(width, height)?;
            let picture = SvgPicture {
                source,
                width,
                height,
                drawn_width,
                drawn_height,
            };
            let image = backend.draw(picture).await?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    /// All sizes were measured with `HTMLImageElement` in Chrome 159.
    #[test]
    fn sizes_are_those_of_chrome() {
        for (attributes, expected) in [
            (r#""#, (300.0, 150.0)),
            (r#"width="200" height="100""#, (200.0, 100.0)),
            (r#"width="200""#, (200.0, 150.0)),
            (r#"height="100""#, (300.0, 100.0)),
            (r#"viewBox="0 0 900 900""#, (150.0, 150.0)),
            (r#"viewBox="0 0 100 50""#, (300.0, 150.0)),
            (r#"viewBox="0 0 50 100""#, (75.0, 150.0)),
            (r#"viewBox="0 0 1 3""#, (50.0, 150.0)),
            (r#"viewBox="10 20 7 5""#, (210.0, 150.0)),
            (r#"viewBox="0 0 333 1000""#, (50.0, 150.0)),
            (r#"viewBox="0 0 1000 333""#, (300.0, 100.0)),
            (r#"viewBox="0 0 100 50" width="200""#, (200.0, 100.0)),
            (r#"viewBox="0 0 100 50" height="200""#, (400.0, 200.0)),
            (
                r#"viewBox="0 0 100 50" width="200" height="200""#,
                (200.0, 200.0),
            ),
            (
                r#"viewBox="0 0 100 50" width="100%" height="100%""#,
                (300.0, 150.0),
            ),
            (
                r#"viewBox="0 0 100 50" width="50%" height="80""#,
                (160.0, 80.0),
            ),
            (r#"width="50%" height="80""#, (300.0, 80.0)),
            (r#"width="2in" height="1cm""#, (192.0, 38.0)),
            (r#"width="10em" height="10ex""#, (160.0, 83.0)),
            (r#"width="10rem" height="3pc""#, (160.0, 48.0)),
            (r#"width="30pt" height="20mm""#, (40.0, 76.0)),
            (r#"width="20q" height="10px""#, (19.0, 10.0)),
            (r#"width="20.4" height="20.6""#, (20.0, 21.0)),
            (r#"width="0" height="10" viewBox="0 0 10 10""#, (0.0, 10.0)),
            (r#"width="-5" height="10""#, (0.0, 10.0)),
            (r#"width="abc" height="10""#, (300.0, 10.0)),
            (r#"width="1e2" height="50""#, (100.0, 50.0)),
            (r#"width=" 20 " height="10""#, (20.0, 10.0)),
            (r#"width="20 px" height="10""#, (300.0, 10.0)),
            (r#"width="10vw" height="10vh""#, (0.0, 0.0)),
            (r#"viewBox="0 0 0 10""#, (300.0, 150.0)),
            (r#"viewBox="0 0 -5 10""#, (300.0, 150.0)),
            (r#"viewBox="0,0,30,60""#, (75.0, 150.0)),
            (r#"viewBox="0 0 30""#, (300.0, 150.0)),
            (r#"style="width:70px;height:30px""#, (300.0, 150.0)),
            (
                r#"preserveAspectRatio="none" viewBox="0 0 100 50""#,
                (300.0, 150.0),
            ),
            (
                r#"preserveAspectRatio="none" viewBox="0 0 100 50" width="30""#,
                (300.0, 150.0),
            ),
        ] {
            let source = format!(
                "<?xml version='1.0'?><!DOCTYPE svg><!-- <svg width='1'> --><svg xmlns='a' {attributes}><g/></svg>"
            );
            assert_eq!(svg_size(&source), expected, "{attributes}");
        }
    }

    #[test]
    fn anything_has_a_size() {
        for source in [
            "",
            "<",
            "<svg",
            "<svg a",
            "<svg a=",
            "<svg a='",
            "<!--",
            "<svg width=\"é",
        ] {
            assert_eq!(svg_size(source), (300.0, 150.0), "{source}");
        }
    }
}
