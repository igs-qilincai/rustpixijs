//! Finds out which parts of a reference picture could be missing without a comparison noticing.

use std::collections::HashMap;

use serde::Deserialize;

use crate::compare::{Limits, compare};
use crate::frame::Frame;

/// Colors that differ by at most this much per channel from one pixel to the next form one block, so
/// that gradients and antialiased edges do not fall apart.
const BLOCK_STEP: u8 = 8;

/// Parts whose absence stays within the limits of a scene.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unnoticed {
    /// Connected areas that stand out from the background, filled with the background instead.
    #[serde(default)]
    pub shapes: usize,
    /// Connected areas of similar color, filled with the most frequent color around them instead. Those
    /// that are not larger than both limits are never noticed. They are not counted, because textures
    /// consist of thousands of them.
    #[serde(default)]
    pub blocks: usize,
    /// Pixels of the largest of them.
    pub largest: usize,
}

impl Unnoticed {
    /// The numbers for a scene with several reference pictures.
    pub fn worst(self, other: Self) -> Self {
        Self {
            shapes: self.shapes.max(other.shapes),
            blocks: self.blocks.max(other.blocks),
            largest: self.largest.max(other.largest),
        }
    }
}

/// Takes every part out of the picture, one at a time, and compares the rest with the original.
pub fn unnoticed(expected: &Frame, limits: &Limits, background: [u8; 4]) -> Unnoticed {
    let limits = Limits {
        control: None,
        ..*limits
    };
    let picture = Picture::new(expected);
    let background = if picture.pixels.contains(&background) {
        background
    } else {
        expected.dominant_color()
    };
    let goes_unnoticed = |part: &[usize], instead: [u8; 4]| {
        let without = picture.replace(part, instead);
        compare(expected, &without, &limits, None)
            .failures
            .is_empty()
    };

    let shapes = picture
        .regions(true, |a, b| (a == background) == (b == background))
        .into_iter()
        .filter(|part| picture.pixels[part[0]] != background)
        .filter(|part| goes_unnoticed(part, background));
    let shapes: Vec<_> = shapes.map(|part| part.len()).collect();

    let similar =
        |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= BLOCK_STEP);
    let always_missed = limits.max_diff.min(limits.strict.max_diff) as usize;
    let blocks = picture
        .regions(false, similar)
        .into_iter()
        .filter(|part| part.len() > always_missed)
        .filter(|part| {
            let around = picture.color_around(part);
            around.is_some_and(|color| goes_unnoticed(part, color))
        });
    let blocks: Vec<_> = blocks.map(|part| part.len()).collect();

    Unnoticed {
        shapes: shapes.len(),
        blocks: blocks.len(),
        largest: shapes.into_iter().chain(blocks).max().unwrap_or(0),
    }
}

struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 4]>,
}

impl Picture {
    fn new(frame: &Frame) -> Self {
        Self {
            width: frame.width() as usize,
            height: frame.height() as usize,
            pixels: frame.pixels().collect(),
        }
    }

    fn neighbors(&self, index: usize, diagonal: bool) -> impl Iterator<Item = usize> {
        let (x, y) = (index % self.width, index / self.width);
        let (width, height) = (self.width, self.height);
        let steps = [
            (0, 1),
            (1, 0),
            (1, 2),
            (2, 1),
            (0, 0),
            (0, 2),
            (2, 0),
            (2, 2),
        ];
        steps
            .into_iter()
            .take(if diagonal { 8 } else { 4 })
            // The steps are one too high, so that they need no sign.
            .filter_map(move |(dx, dy)| Some(((x + dx).checked_sub(1)?, (y + dy).checked_sub(1)?)))
            .filter(move |(x, y)| *x < width && *y < height)
            .map(move |(x, y)| y * width + x)
    }

    /// Splits the picture into areas whose neighboring pixels are `connected`.
    fn regions(
        &self,
        diagonal: bool,
        connected: impl Fn([u8; 4], [u8; 4]) -> bool,
    ) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.pixels.len()];
        let mut regions = Vec::new();
        for start in 0..self.pixels.len() {
            if std::mem::replace(&mut seen[start], true) {
                continue;
            }
            let mut region = vec![start];
            let mut next = 0;
            while let Some(&index) = region.get(next) {
                next += 1;
                for other in self.neighbors(index, diagonal) {
                    if !seen[other] && connected(self.pixels[index], self.pixels[other]) {
                        seen[other] = true;
                        region.push(other);
                    }
                }
            }
            regions.push(region);
        }
        regions
    }

    /// The most frequent color next to an area, unless the area fills the picture.
    fn color_around(&self, part: &[usize]) -> Option<[u8; 4]> {
        let mut inside = vec![false; self.pixels.len()];
        for index in part {
            inside[*index] = true;
        }
        let mut colors: HashMap<[u8; 4], usize> = HashMap::new();
        for index in part {
            for other in self.neighbors(*index, false) {
                if !inside[other] {
                    *colors.entry(self.pixels[other]).or_default() += 1;
                }
            }
        }
        let most = colors
            .into_iter()
            .max_by_key(|(color, count)| (*count, *color));
        most.map(|(color, _)| color)
    }

    fn replace(&self, part: &[usize], color: [u8; 4]) -> Frame {
        let mut pixels = self.pixels.clone();
        for index in part {
            pixels[*index] = color;
        }
        let (width, height) = (self.width as u32, self.height as u32);
        Frame::new(width, height, pixels.into_flattened()).expect("the size did not change")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::Strict;

    const BACKGROUND: [u8; 4] = [16, 153, 187, 255];
    const LIMITS: Limits = Limits {
        max_diff: 100,
        // More than `BLOCK_STEP`, so that even a block of its own can be too faint to be noticed.
        strict: Strict {
            tolerance: 16,
            max_diff: 100,
        },
        control: None,
    };

    /// Squares next to each other: their size and color.
    fn squares(squares: &[(u32, [u8; 4])]) -> Frame {
        let background = Frame::filled(128, 128, BACKGROUND).unwrap();
        background.map(|x, y, color| {
            let square = squares.get(x as usize / 32);
            square
                .filter(|(size, _)| x % 32 < *size && y < *size)
                .map_or(color, |(_, color)| *color)
        })
    }

    #[test]
    fn counts_only_what_stays_within_the_limits() {
        let run = |frame: &Frame| unnoticed(frame, &LIMITS, BACKGROUND);
        let green = [0x22, 0xbb, 0x55, 255];
        assert_eq!(
            run(&squares(&[(20, [255, 0, 0, 255]), (20, green)])),
            Unnoticed::default()
        );
        let small = Unnoticed {
            shapes: 1,
            blocks: 0,
            largest: 81,
        };
        assert_eq!(run(&squares(&[(20, green), (9, green)])), small);
        // Too close to the background for the tolerance: missed as a shape and as a block.
        let faint = Unnoticed {
            shapes: 1,
            blocks: 1,
            largest: 400,
        };
        assert_eq!(
            run(&squares(&[(20, [28, 153, 187, 255]), (20, green)])),
            faint
        );
        // Without it nothing would be left, which is never accepted.
        assert_eq!(
            run(&squares(&[(20, [28, 153, 187, 255])])),
            Unnoticed::default()
        );
    }

    #[test]
    fn finds_blocks_inside_a_shape() {
        let inner = |color: [u8; 4]| {
            let frame = squares(&[(32, [200, 0, 0, 255])]);
            let frame = frame.map(|x, y, old| if x < 11 && y < 11 { color } else { old });
            unnoticed(&frame, &LIMITS, BACKGROUND)
        };
        assert_eq!(inner([0, 0, 200, 255]), Unnoticed::default());
        let faint = Unnoticed {
            shapes: 0,
            blocks: 1,
            largest: 121,
        };
        assert_eq!(inner([188, 0, 0, 255]), faint);
    }
}
