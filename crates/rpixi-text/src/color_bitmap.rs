//! Color glyphs stored as PNG images, in `sbix` and `CBDT` tables.
//!
//! Swash can draw these too, but it allocates whatever size an image claims to have and panics when it
//! scales one very far.

use std::io::Cursor;

use read_fonts::tables::bitmap::{BitmapContent, BitmapDataFormat, BitmapMetrics, BitmapSize};
use read_fonts::tables::{cbdt::Cbdt, cblc::Cblc, sbix::Strike};
use read_fonts::types::{GlyphId, Tag};
use read_fonts::{FontRef, TableProvider};

use crate::raster::{GlyphContent, GlyphImage, MAX_GLYPH_SIZE, scale_by};

type Pixel = [u8; 4];

/// An image as stored in the font. Distances are in its own pixels.
pub(crate) struct ColorBitmap<'a> {
    png: &'a [u8],
    pixels_per_em: u16,
    left: f32,
    /// Height of an edge of the image above the baseline: the lower edge in `sbix`, the upper one in
    /// `CBDT`.
    edge: f32,
    from_bottom: bool,
}

/// The image that suits `size` pixels per em best, if the font has any for this glyph.
pub(crate) fn find(data: &[u8], index: u32, glyph_id: u16, size: f32) -> Option<ColorBitmap<'_>> {
    let font = FontRef::from_index(data, index).ok()?;
    let glyph_id = GlyphId::from(glyph_id);
    // The smallest one that does not have to be enlarged, else the largest.
    let rank = |bitmap: &ColorBitmap| {
        let pixels = i32::from(bitmap.pixels_per_em);
        let too_small = (pixels as f32) < size;
        (too_small, if too_small { -pixels } else { pixels })
    };
    if let Ok(table) = font.sbix() {
        let strikes = table.strikes();
        let bitmaps = strikes
            .iter()
            .filter_map(|strike| from_sbix(&strike.ok()?, glyph_id));
        bitmaps.min_by_key(rank)
    } else {
        let (locations, images) = (font.cblc().ok()?, font.cbdt().ok()?);
        let sizes = locations.bitmap_sizes().iter();
        let bitmaps = sizes.filter_map(|size| from_cbdt(&locations, &images, size, glyph_id));
        bitmaps.min_by_key(rank)
    }
}

fn from_sbix<'a>(strike: &Strike<'a>, glyph_id: GlyphId) -> Option<ColorBitmap<'a>> {
    let mut glyph = strike.glyph_data(glyph_id).ok()??;
    // Stands for the image of another glyph.
    if glyph.graphic_type() == Tag::new(b"dupe") {
        let other = u16::from_be_bytes(*glyph.data().first_chunk()?);
        glyph = strike.glyph_data(GlyphId::from(other)).ok()??;
    }
    (glyph.graphic_type() == Tag::new(b"png ")).then(|| ColorBitmap {
        png: glyph.data(),
        pixels_per_em: strike.ppem(),
        left: f32::from(glyph.origin_offset_x()),
        edge: f32::from(glyph.origin_offset_y()),
        from_bottom: true,
    })
}

fn from_cbdt<'a>(
    locations: &Cblc<'a>,
    images: &Cbdt<'a>,
    size: &BitmapSize,
    glyph_id: GlyphId,
) -> Option<ColorBitmap<'a>> {
    let location = size.location(locations.offset_data(), glyph_id).ok()?;
    let image = images.data(&location).ok()?;
    let BitmapContent::Data(BitmapDataFormat::Png, png) = image.content else {
        return None;
    };
    let (left, top) = match image.metrics {
        BitmapMetrics::Small(metrics) => (metrics.bearing_x(), metrics.bearing_y()),
        BitmapMetrics::Big(metrics) => (metrics.hori_bearing_x(), metrics.hori_bearing_y()),
    };
    Some(ColorBitmap {
        png,
        pixels_per_em: size.ppem_y().into(),
        left: left.into(),
        edge: top.into(),
        from_bottom: false,
    })
}

/// Draws an image at `size` pixels per em. `None` if it is damaged, or if its stored or its scaled
/// size exceeds `MAX_GLYPH_SIZE`.
pub(crate) fn draw(bitmap: &ColorBitmap, size: f32, is_italic: bool) -> Option<GlyphImage> {
    let scale = size / f32::from(bitmap.pixels_per_em);
    let scaled = |length: u32| {
        let length = (length as f32 * scale).round().max(1.0);
        // Written so that NaN does not pass.
        (length <= MAX_GLYPH_SIZE as f32).then_some(length as u32)
    };

    let mut decoder = png::Decoder::new(Cursor::new(bitmap.png));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().ok()?;
    let (from_width, from_height) = reader.info().size();
    if from_width.max(from_height) > MAX_GLYPH_SIZE {
        return None;
    }
    let (width, height) = (scaled(from_width)?, scaled(from_height)?);

    let mut data = vec![0; reader.output_buffer_size()?];
    let mut pixels: Vec<Pixel> = match reader.next_frame(&mut data).ok()?.color_type {
        png::ColorType::Rgba => {
            let pixels = data.as_chunks::<4>().0.iter();
            pixels.map(|pixel| premultiply(*pixel)).collect()
        }
        png::ColorType::GrayscaleAlpha => {
            let pixels = data.as_chunks::<2>().0.iter();
            pixels
                .map(|[gray, a]| premultiply([*gray, *gray, *gray, *a]))
                .collect()
        }
        _ => return None,
    };
    if (width, height) != (from_width, from_height) {
        // Each call also swaps rows and columns.
        pixels = resize_rows(&pixels, from_width as usize, width as usize);
        pixels = resize_rows(&pixels, from_height as usize, height as usize);
    }

    let above = if bitmap.from_bottom {
        from_height as f32
    } else {
        0.0
    };
    let mut image = GlyphImage {
        content: GlyphContent::Color,
        left: (bitmap.left * scale).round() as i32,
        top: -((bitmap.edge + above) * scale).round() as i32,
        width,
        height,
        data: Vec::new(),
    };
    if is_italic {
        pixels = slant(&pixels, &mut image);
    }
    image.data = pixels.into_flattened();
    (image.width <= MAX_GLYPH_SIZE).then_some(image)
}

/// Moves every row to the right by a quarter of its height above the baseline, as italics are imitated.
fn slant(pixels: &[Pixel], image: &mut GlyphImage) -> Vec<Pixel> {
    let (from, rows) = (image.width as usize, image.height as usize);
    let lowest = -(image.top as f32 + rows as f32 - 0.5) / 4.0;
    image.left = image.left.saturating_add(lowest.floor() as i32);
    // Distance of a row from the new left edge.
    let offset = |row: usize| lowest - lowest.floor() + (rows - 1 - row) as f32 / 4.0;
    let to = from + offset(0) as usize + 1;
    image.width = to as u32;

    let mut out = vec![[0; 4]; to * rows];
    for (row, pixels) in pixels.chunks_exact(from).enumerate() {
        let (whole, part) = (offset(row) as usize, offset(row).fract());
        let pixel = |x: Option<usize>| x.and_then(|x| pixels.get(x)).copied().unwrap_or_default();
        let out = &mut out[row * to..][..to];
        for (x, out) in out.iter_mut().enumerate().skip(whole) {
            let (left, right) = (pixel((x - whole).checked_sub(1)), pixel(Some(x - whole)));
            for (channel, out) in out.iter_mut().enumerate() {
                let (left, right) = (f32::from(left[channel]), f32::from(right[channel]));
                *out = (left * part + right * (1.0 - part)).round() as u8;
            }
        }
    }
    out
}

fn premultiply([r, g, b, a]: Pixel) -> Pixel {
    [scale_by(r, a), scale_by(g, a), scale_by(b, a), a]
}

/// Resizes every row from `from` to `to` pixels and returns the image with rows and columns swapped.
/// The filter is a triangle that reaches the neighboring pixels of the coarser image.
fn resize_rows(pixels: &[Pixel], from: usize, to: usize) -> Vec<Pixel> {
    let ratio = from as f32 / to as f32;
    let reach = ratio.max(1.0);
    let mut out = Vec::with_capacity(pixels.len() / from * to);
    for column in 0..to {
        let center = (column as f32 + 0.5) * ratio - 0.5;
        let first = (center - reach).ceil().max(0.0) as usize;
        let last = ((center + reach).floor() as usize).min(from - 1);
        let weights: Vec<f32> = (first..=last)
            .map(|x| 1.0 - (x as f32 - center).abs() / reach)
            .collect();
        let total: f32 = weights.iter().sum();
        for row in pixels.chunks_exact(from) {
            let mut sums = [0.0; 4];
            for (pixel, weight) in row[first..=last].iter().zip(&weights) {
                for (sum, channel) in sums.iter_mut().zip(pixel) {
                    *sum += f32::from(*channel) * weight;
                }
            }
            out.push(sums.map(|sum| (sum / total).round() as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_limited_by_their_stored_size() {
        let draw_stored = |width: u32, height: u32| {
            let mut png = Vec::new();
            let mut encoder = png::Encoder::new(&mut png, width, height);
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().unwrap();
            let pixels = vec![255; (width * height * 4) as usize];
            writer.write_image_data(&pixels).unwrap();
            writer.finish().unwrap();
            let bitmap = ColorBitmap {
                png: &png,
                pixels_per_em: 2048,
                left: 0.0,
                edge: 0.0,
                from_bottom: true,
            };
            draw(&bitmap, 32.0, false).map(|image| (image.width, image.height))
        };
        assert_eq!(draw_stored(MAX_GLYPH_SIZE, 64), Some((32, 1)));
        assert_eq!(draw_stored(64, MAX_GLYPH_SIZE), Some((1, 32)));
        // Would also be 32 pixels long when drawn.
        assert_eq!(draw_stored(MAX_GLYPH_SIZE + 1, 64), None);
        assert_eq!(draw_stored(64, MAX_GLYPH_SIZE + 1), None);
    }
}
