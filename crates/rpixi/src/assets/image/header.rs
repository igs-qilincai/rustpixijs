//! Sizes from the headers of files, to refuse images before anything is allocated for them.

use super::ImageFormat;

/// Width and height as stored, before any rotation.
pub(super) fn size(bytes: &[u8], format: ImageFormat) -> Option<(u32, u32)> {
    match format {
        ImageFormat::Png => {
            let is_header = bytes.get(12..16)? == b"IHDR";
            is_header.then_some((u32_be(bytes, 16)?, u32_be(bytes, 20)?))
        }
        ImageFormat::Jpeg => jpeg(bytes),
        ImageFormat::Webp => webp(bytes),
        ImageFormat::Avif => avif(bytes),
    }
}

/// Size of the first picture in a GIF file, which has more to say than the one of the whole.
#[cfg(all(feature = "svg", not(target_arch = "wasm32")))]
pub fn gif_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let color_table = |flags: u8| match flags & 0x80 {
        0 => 0,
        _ => 6 << (flags & 7),
    };
    let mut at = 13 + color_table(*bytes.get(10)?);
    loop {
        match *bytes.get(at)? {
            b',' => return Some((u16_le(bytes, at + 5)?, u16_le(bytes, at + 7)?)),
            // An extension: its kind, and blocks up to an empty one
            b'!' => {
                at += 2;
                while let Some(length @ 1..) = bytes.get(at) {
                    at += 1 + usize::from(*length);
                }
                at += 1;
            }
            _ => return None,
        }
    }
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn u16_be(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(|bytes| u16::from_be_bytes(bytes).into())
}

fn u32_be(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(u32::from_be_bytes)
}

fn u16_le(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(|bytes| u16::from_le_bytes(bytes).into())
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        // Between segments there may be any number of fill bytes.
        at += bytes.get(at..)?.iter().position(|byte| *byte == 0xff)?;
        at += bytes.get(at..)?.iter().position(|byte| *byte != 0xff)?;
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            // Without content
            0x00 | 0x01 | 0xd0..=0xd8 => continue,
            // The frame has to come before the first scan.
            0xd9 | 0xda => return None,
            // Tables between the numbers of the frames
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                return Some((u16_be(bytes, at + 5)?, u16_be(bytes, at + 3)?));
            }
            _ => at += u16_be(bytes, at)? as usize,
        }
    }
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    let data = 20;
    match bytes.get(12..16)? {
        b"VP8 " => {
            let is_key_frame = bytes.get(data + 3..data + 6)? == b"\x9d\x01\x2a";
            let size = |at| Some(u16_le(bytes, at)? & 0x3fff);
            is_key_frame.then_some((size(data + 6)?, size(data + 8)?))
        }
        b"VP8L" => {
            let bits = u32::from_le_bytes(array(bytes, data + 1)?);
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        b"VP8X" => {
            let size = |at| {
                let [a, b, c] = array(bytes, at)?;
                Some(u32::from_le_bytes([a, b, c, 0]) + 1)
            };
            Some((size(data + 4)?, size(data + 7)?))
        }
        _ => None,
    }
}

/// The largest of all sizes in the file, since it can consist of several images.
fn avif(bytes: &[u8]) -> Option<(u32, u32)> {
    let sizes = bytes
        .windows(4)
        .enumerate()
        .filter(|(_, name)| name == b"ispe")
        .filter_map(|(at, _)| Some((u32_be(bytes, at + 8)?, u32_be(bytes, at + 12)?)));
    sizes.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
}
