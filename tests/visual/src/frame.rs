//! Captured pictures: tightly packed RGBA8, sRGB-encoded, straight alpha, origin at the top left.

use std::io::Cursor;

/// The format every engine hands to the comparison, whatever backend produced it.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("{width}x{height} needs {expected} bytes of RGBA8, got {actual}")]
    Length {
        width: u32,
        height: u32,
        expected: u64,
        actual: usize,
    },
    #[error("frame is empty ({width}x{height})")]
    Empty { width: u32, height: u32 },
    #[error("PNG: {0}")]
    Png(#[from] image::ImageError),
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame({}x{})", self.width, self.height)
    }
}

impl Frame {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, FrameError> {
        if width == 0 || height == 0 {
            return Err(FrameError::Empty { width, height });
        }
        let expected = u64::from(width) * u64::from(height) * 4;
        if rgba.len() as u64 != expected {
            return Err(FrameError::Length {
                width,
                height,
                expected,
                actual: rgba.len(),
            });
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    pub fn filled(width: u32, height: u32, color: [u8; 4]) -> Result<Self, FrameError> {
        let pixels = width as usize * height as usize;
        Self::new(width, height, color.repeat(pixels))
    }

    pub fn from_png(bytes: &[u8]) -> Result<Self, FrameError> {
        let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?;
        let rgba = image.into_rgba8();
        Self::new(rgba.width(), rgba.height(), rgba.into_raw())
    }

    pub fn to_png(&self) -> Result<Vec<u8>, FrameError> {
        let mut out = Cursor::new(Vec::new());
        image::write_buffer_with_format(
            &mut out,
            &self.rgba,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )?;
        Ok(out.into_inner())
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The color at `(x, y)`, or `None` outside the frame.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.pixels()
            .nth(y as usize * self.width as usize + x as usize)
    }

    pub fn pixels(&self) -> impl ExactSizeIterator<Item = [u8; 4]> + '_ {
        self.rgba.as_chunks::<4>().0.iter().copied()
    }

    /// A frame of the same size with every pixel replaced by `f(x, y, color)`.
    pub fn map(&self, mut f: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4]) -> Self {
        let width = self.width as usize;
        let rgba = self
            .pixels()
            .enumerate()
            .flat_map(|(i, color)| f((i % width) as u32, (i / width) as u32, color))
            .collect();
        Self { rgba, ..*self }
    }

    /// The color that covers the most pixels. Ties go to the color seen first.
    pub fn dominant_color(&self) -> [u8; 4] {
        let mut counts = std::collections::HashMap::<[u8; 4], (usize, usize)>::new();
        for (index, color) in self.pixels().enumerate() {
            counts.entry(color).or_insert((0, index)).0 += 1;
        }
        counts
            .into_iter()
            .max_by_key(|&(_, (count, first))| (count, std::cmp::Reverse(first)))
            .map_or([0; 4], |(color, _)| color)
    }

    /// Whether every pixel has the same color, which is what a renderer that drew nothing returns.
    pub fn is_uniform(&self) -> bool {
        let mut pixels = self.pixels();
        let first = pixels.next();
        pixels.all(|pixel| Some(pixel) == first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_buffers_of_the_wrong_size() {
        assert!(matches!(
            Frame::new(2, 2, vec![0; 15]),
            Err(FrameError::Length { expected: 16, .. })
        ));
        assert!(matches!(
            Frame::new(0, 2, Vec::new()),
            Err(FrameError::Empty { .. })
        ));
    }

    #[test]
    fn png_round_trip_keeps_straight_alpha() {
        let frame = Frame::new(2, 1, vec![200, 100, 50, 0, 1, 2, 3, 128]).unwrap();
        assert_eq!(Frame::from_png(&frame.to_png().unwrap()).unwrap(), frame);
        assert!(Frame::from_png(b"not a png").is_err());
    }

    #[test]
    fn finds_the_background() {
        let mut frame = Frame::filled(3, 3, [1, 2, 3, 255]).unwrap();
        assert!(frame.is_uniform());
        frame = frame.map(|x, y, c| if (x, y) == (1, 1) { [9; 4] } else { c });
        assert!(!frame.is_uniform());
        assert_eq!(frame.dominant_color(), [1, 2, 3, 255]);
        assert_eq!(frame.pixel(1, 1), Some([9; 4]));
        assert_eq!(frame.pixel(3, 0), None);
    }
}
