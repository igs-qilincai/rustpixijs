// Ported from pixelmatch v5.3.0 index.js (ISC, see THIRD_PARTY_NOTICES.md).

//! The image comparison upstream uses for its visual tests, bit for bit.
//!
//! The order of the floating point operations is part of the port: it decides pixels that sit right
//! on the threshold.

use crate::frame::Frame;

/// Threshold of the upstream visual tests.
pub const THRESHOLD: f64 = 0.2;

const DIFF_ALPHA: f64 = 0.1;
const AA_COLOR: [u8; 3] = [255, 255, 0];
const DIFF_COLOR: [u8; 3] = [255, 0, 0];

#[derive(Debug)]
pub struct Comparison {
    /// Pixels that differ visibly. This is the number upstream compares with its limit.
    pub different: usize,
    /// Pixels that differ, but look like anti-aliasing. They do not count.
    pub antialiased: usize,
    /// Different pixels in red, anti-aliased ones in yellow, over a faded copy of the first image.
    pub diff: Frame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("sizes differ: {}x{} and {}x{}", .left.0, .left.1, .right.0, .right.1)]
pub struct SizeMismatch {
    pub left: (u32, u32),
    pub right: (u32, u32),
}

pub fn pixelmatch(a: &Frame, b: &Frame, threshold: f64) -> Result<Comparison, SizeMismatch> {
    if a.size() != b.size() {
        return Err(SizeMismatch {
            left: a.size(),
            right: b.size(),
        });
    }
    let left = Pixels::new(a);
    let right = Pixels::new(b);
    // 35215 is the largest possible value of the YIQ difference metric.
    let max_delta = 35215.0 * threshold * threshold;
    let mut different = 0;
    let mut antialiased = 0;

    let diff = a.map(|x, y, color| {
        let delta = color_delta(color, right.at(x, y), false);
        let rgb = if delta.abs() > max_delta {
            if is_antialiased(left, right, x, y) || is_antialiased(right, left, x, y) {
                antialiased += 1;
                AA_COLOR
            } else {
                different += 1;
                DIFF_COLOR
            }
        } else {
            [faded(color); 3]
        };
        [rgb[0], rgb[1], rgb[2], 255]
    });

    Ok(Comparison {
        different,
        antialiased,
        diff,
    })
}

#[derive(Clone, Copy)]
struct Pixels<'a> {
    rgba: &'a [[u8; 4]],
    width: u32,
    height: u32,
}

impl<'a> Pixels<'a> {
    fn new(frame: &'a Frame) -> Self {
        Self {
            rgba: frame.rgba().as_chunks::<4>().0,
            width: frame.width(),
            height: frame.height(),
        }
    }

    fn at(self, x: u32, y: u32) -> [u8; 4] {
        self.rgba[y as usize * self.width as usize + x as usize]
    }

    /// The up to 8 neighbours of a pixel, column by column.
    fn neighbours(self, x: u32, y: u32) -> impl Iterator<Item = (u32, u32)> {
        let (x0, x2) = (x.saturating_sub(1), (x + 1).min(self.width - 1));
        let (y0, y2) = (y.saturating_sub(1), (y + 1).min(self.height - 1));
        (x0..=x2)
            .flat_map(move |i| (y0..=y2).map(move |j| (i, j)))
            .filter(move |&p| p != (x, y))
    }

    fn on_edge(self, x: u32, y: u32) -> bool {
        x == 0 || y == 0 || x == self.width - 1 || y == self.height - 1
    }

    /// Whether at least 3 neighbours have exactly the same color. An image edge counts as one.
    fn has_many_siblings(self, (x, y): (u32, u32)) -> bool {
        let color = self.at(x, y);
        let mut equal = u32::from(self.on_edge(x, y));
        self.neighbours(x, y).any(|(i, j)| {
            equal += u32::from(self.at(i, j) == color);
            equal > 2
        })
    }
}

/// Based on "Anti-aliased Pixel and Intensity Slope Detector" by V. Vysniauskas, 2009.
fn is_antialiased(image: Pixels<'_>, other: Pixels<'_>, x: u32, y: u32) -> bool {
    let center = image.at(x, y);
    let mut equal = u32::from(image.on_edge(x, y));
    let (mut min, mut max) = (0.0, 0.0);
    let (mut darkest, mut brightest) = ((0, 0), (0, 0));

    for (i, j) in image.neighbours(x, y) {
        let delta = color_delta(center, image.at(i, j), true);
        if delta == 0.0 {
            equal += 1;
            if equal > 2 {
                return false;
            }
        } else if delta < min {
            min = delta;
            darkest = (i, j);
        } else if delta > max {
            max = delta;
            brightest = (i, j);
        }
    }

    if min == 0.0 || max == 0.0 {
        return false;
    }
    [darkest, brightest]
        .into_iter()
        .any(|p| image.has_many_siblings(p) && other.has_many_siblings(p))
}

/// Squared YIQ distance, negative when the second color is darker; or only the difference in
/// brightness. Based on "Measuring perceived color difference using YIQ NTSC transmission color
/// space in mobile applications" by Y. Kotsarenko and F. Ramos.
fn color_delta(a: [u8; 4], b: [u8; 4], brightness_only: bool) -> f64 {
    if a == b {
        return 0.0;
    }
    let [r1, g1, b1] = over_white(a);
    let [r2, g2, b2] = over_white(b);

    let y1 = rgb_to_y(r1, g1, b1);
    let y2 = rgb_to_y(r2, g2, b2);
    let y = y1 - y2;
    if brightness_only {
        return y;
    }
    let i = rgb_to_i(r1, g1, b1) - rgb_to_i(r2, g2, b2);
    let q = rgb_to_q(r1, g1, b1) - rgb_to_q(r2, g2, b2);
    let delta = 0.5053 * y * y + 0.299 * i * i + 0.1957 * q * q;
    if y1 > y2 { -delta } else { delta }
}

fn rgb_to_y(r: f64, g: f64, b: f64) -> f64 {
    r * 0.29889531 + g * 0.58662247 + b * 0.11448223
}

fn rgb_to_i(r: f64, g: f64, b: f64) -> f64 {
    r * 0.59597799 - g * 0.27417610 - b * 0.32180189
}

fn rgb_to_q(r: f64, g: f64, b: f64) -> f64 {
    r * 0.21147017 - g * 0.52261711 + b * 0.31114694
}

fn over_white([r, g, b, a]: [u8; 4]) -> [f64; 3] {
    let rgb = [r, g, b].map(f64::from);
    if a == 255 {
        return rgb;
    }
    let alpha = f64::from(a) / 255.0;
    rgb.map(|c| blend(c, alpha))
}

fn blend(channel: f64, alpha: f64) -> f64 {
    255.0 + (channel - 255.0) * alpha
}

fn faded([r, g, b, a]: [u8; 4]) -> u8 {
    let luma = rgb_to_y(f64::from(r), f64::from(g), f64::from(b));
    // The cast truncates, as storing into a `Uint8Array` does.
    blend(luma, DIFF_ALPHA * f64::from(a) / 255.0) as u8
}
