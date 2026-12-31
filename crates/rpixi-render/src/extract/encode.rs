//! Captured images as files.

use rpixi_core::interface::CapturedImage;

/// An image without pixels, or with another number of them than its size says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{length} bytes are no image of {width}x{height} pixels")]
pub struct EncodeError {
    pub width: u32,
    pub height: u32,
    pub length: usize,
}

/// Compresses an image as PNG.
pub fn encode_png(image: &CapturedImage) -> Result<Vec<u8>, EncodeError> {
    let CapturedImage {
        width,
        height,
        ref pixels,
    } = *image;
    let error = EncodeError {
        width,
        height,
        length: pixels.len(),
    };
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| {
            writer.write_image_data(pixels)?;
            writer.finish()
        })
        .map_err(|_| error)?;
    Ok(file)
}

/// An image as the URL that a browser shows or downloads.
pub fn png_data_url(image: &CapturedImage) -> Result<String, EncodeError> {
    let mut url = String::from("data:image/png;base64,");
    push_base64(&mut url, &encode_png(image)?);
    Ok(url)
}

fn push_base64(text: &mut String, bytes: &[u8]) {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    text.reserve(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let byte = |index| u32::from(group.get(index).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for index in 0..4 {
            text.push(if index <= group.len() {
                DIGITS[(bits >> (18 - 6 * index) & 63) as usize].into()
            } else {
                '='
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_padded() {
        for (bytes, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("~~~???", "fn5+Pz8/"),
        ] {
            let mut text = String::new();
            push_base64(&mut text, bytes.as_bytes());
            assert_eq!(text, expected);
        }
    }

    #[test]
    fn files_contain_the_same_pixels() {
        let image = CapturedImage {
            width: 3,
            height: 2,
            pixels: (0..24).map(|value| value * 10).collect(),
        };
        let file = encode_png(&image).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&file))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(pixels, image.pixels);
        assert!(
            png_data_url(&image)
                .unwrap()
                .starts_with("data:image/png;base64,iVBORw0KGgo")
        );
    }

    #[test]
    fn broken_images_are_errors() {
        for (width, height, length) in [(0, 0, 0), (1, 1, 3), (1, 1, 5), (0, 5, 0)] {
            let pixels = vec![0; length];
            let image = CapturedImage {
                width,
                height,
                pixels,
            };
            let error = EncodeError {
                width,
                height,
                length,
            };
            assert_eq!(encode_png(&image), Err(error));
        }
    }
}
