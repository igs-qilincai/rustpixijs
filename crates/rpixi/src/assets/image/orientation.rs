//! The EXIF orientation of photos.

use super::ImageData;

/// How the stored picture has to be turned, 1 to 8 as in EXIF. 1 means not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Orientation(u8);

const TAG: u16 = 0x0112;
const TYPE_SHORT: u16 = 3;

impl Orientation {
    pub const NONE: Self = Self(1);

    /// Reads the TIFF structure of an EXIF block, with or without the name in front of it.
    pub fn from_exif(exif: &[u8]) -> Self {
        Self::find(exif).unwrap_or(Self::NONE)
    }

    fn find(exif: &[u8]) -> Option<Self> {
        let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
        let is_big_endian = match tiff.get(..4)? {
            b"MM\0*" => true,
            b"II*\0" => false,
            _ => return None,
        };
        let short = |at: usize| {
            let bytes = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
            Some(if is_big_endian {
                u16::from_be_bytes(bytes)
            } else {
                u16::from_le_bytes(bytes)
            })
        };
        let long = |at: usize| {
            let bytes = tiff.get(at..at.checked_add(4)?)?.try_into().ok()?;
            Some(if is_big_endian {
                u32::from_be_bytes(bytes)
            } else {
                u32::from_le_bytes(bytes)
            })
        };
        let directory = long(4)? as usize;
        let count = usize::from(short(directory)?);
        for index in 0..count {
            let entry = directory + 2 + index * 12;
            if short(entry)? == TAG {
                let is_valid = short(entry + 2)? == TYPE_SHORT && long(entry + 4)? == 1;
                let value = u8::try_from(short(entry + 8)?).ok()?;
                return (is_valid && (1..=8).contains(&value)).then_some(Self(value));
            }
        }
        None
    }

    pub fn apply(self, image: ImageData) -> ImageData {
        let (width, height) = (image.width as usize, image.height as usize);
        let is_turned = self.0 >= 5;
        let (new_width, new_height) = if is_turned {
            (height, width)
        } else {
            (width, height)
        };
        // Where the pixel in row `y` and column `x` of the result comes from.
        let source: fn(usize, usize, usize, usize) -> (usize, usize) = match self.0 {
            2 => |x, y, w, _| (w - 1 - x, y),
            3 => |x, y, w, h| (w - 1 - x, h - 1 - y),
            4 => |x, y, _, h| (x, h - 1 - y),
            5 => |x, y, _, _| (y, x),
            6 => |x, y, _, h| (y, h - 1 - x),
            7 => |x, y, w, h| (w - 1 - y, h - 1 - x),
            8 => |x, y, w, _| (w - 1 - y, x),
            _ => return image,
        };
        let mut pixels = Vec::with_capacity(image.pixels.len());
        for y in 0..new_height {
            for x in 0..new_width {
                let (from_x, from_y) = source(x, y, width, height);
                let at = (from_y * width + from_x) * 4;
                pixels.extend_from_slice(image.pixels.get(at..at + 4).unwrap_or(&[0; 4]));
            }
        }
        ImageData {
            width: new_width as u32,
            height: new_height as u32,
            pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_turned_as_exif_says() {
        // Two rows of three pixels: 1 2 3 / 4 5 6
        let image = ImageData {
            width: 3,
            height: 2,
            pixels: (1..=6).flat_map(|value| [value; 4]).collect(),
        };
        for (orientation, size, expected) in [
            (1, (3, 2), [1, 2, 3, 4, 5, 6]),
            (2, (3, 2), [3, 2, 1, 6, 5, 4]),
            (3, (3, 2), [6, 5, 4, 3, 2, 1]),
            (4, (3, 2), [4, 5, 6, 1, 2, 3]),
            (5, (2, 3), [1, 4, 2, 5, 3, 6]),
            (6, (2, 3), [4, 1, 5, 2, 6, 3]),
            (7, (2, 3), [6, 3, 5, 2, 4, 1]),
            (8, (2, 3), [3, 6, 2, 5, 1, 4]),
        ] {
            let turned = Orientation(orientation).apply(image.clone());
            assert_eq!((turned.width, turned.height), size, "{orientation}");
            let values: Vec<_> = turned.pixels.iter().step_by(4).copied().collect();
            assert_eq!(values, expected, "{orientation}");
        }
    }

    #[test]
    fn damaged_exif_is_ignored() {
        let exif = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0";
        assert_eq!(Orientation::from_exif(exif), Orientation(6));
        for length in 0..exif.len() - 3 {
            Orientation::from_exif(&exif[..length]);
        }
        let mut wrong = *exif;
        wrong[19] = 9;
        assert_eq!(Orientation::from_exif(&wrong), Orientation::NONE);
        assert_eq!(
            Orientation::from_exif(b"II*\0\xff\xff\xff\xff"),
            Orientation::NONE
        );
    }
}
