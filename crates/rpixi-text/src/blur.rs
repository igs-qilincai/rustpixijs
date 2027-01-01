//! Blurs the shadows of text as Chrome does: `shadowBlur` is twice the standard deviation.

/// Chrome limits the standard deviation to this, in pixels.
const MAX_SIGMA: f32 = 532.0;

/// Below this standard deviation, an exact kernel is small enough.
const MIN_BOX_SIGMA: f32 = 2.0;

/// Memory to work with.
#[derive(Debug, Default)]
pub(crate) struct Blur {
    line: Vec<u64>,
    sums: Vec<u64>,
    kernel: Vec<f32>,
    /// A row with room for the kernel on both sides.
    padded: Vec<f32>,
    blurred: Vec<f32>,
    /// The mask with rows and columns swapped.
    turned: Vec<u8>,
}

/// Pixels by which a blurred mask is larger on every side.
pub(crate) fn spread(sigma: f32) -> usize {
    (clamp(sigma) * 3.0).ceil() as usize
}

fn clamp(sigma: f32) -> f32 {
    if sigma > 0.0 {
        sigma.min(MAX_SIGMA)
    } else {
        0.0
    }
}

impl Blur {
    /// Blurs `mask`, which has room for the [`spread`] on every side.
    pub fn run(&mut self, mask: &mut [u8], width: usize, height: usize, sigma: f32) {
        let sigma = clamp(sigma);
        if sigma == 0.0 || width == 0 || height == 0 {
            return;
        }
        if sigma < MIN_BOX_SIGMA {
            self.make_kernel(sigma);
            self.convolve_rows(mask, width);
            self.convolve_columns(mask, width);
            return;
        }
        let window = sigma * 3.0 * std::f32::consts::TAU.sqrt() / 4.0;
        let window = (window + 0.5) as usize;
        let mut turned = std::mem::take(&mut self.turned);
        turned.clear();
        turned.resize(mask.len(), 0);
        self.box_rows(mask, width, window);
        transpose(mask, width, &mut turned);
        self.box_rows(&mut turned, height, window);
        transpose(&turned, height, mask);
        self.turned = turned;
    }

    fn box_rows(&mut self, mask: &mut [u8], width: usize, window: usize) {
        for row in mask.chunks_exact_mut(width).filter(|row| !is_empty(row)) {
            self.boxes(row, window);
        }
    }

    /// The discrete counterpart of a Gaussian (Lindeberg 1990), made of modified Bessel functions. Samples of a Gaussian
    /// would blur less than they should if sigma is small.
    fn make_kernel(&mut self, sigma: f32) {
        let radius = spread(sigma) as i32;
        let half = sigma * sigma / 2.0;
        let weight = |x: i32| {
            let order = x.unsigned_abs();
            let mut term: f32 = (1..=order).map(|n| half / n as f32).product();
            let mut sum = 0.0;
            for k in 1..20 {
                sum += term;
                term *= half * half / (k * (k + order)) as f32;
            }
            sum
        };
        let total: f32 = (-radius..=radius).map(weight).sum();
        self.kernel.clear();
        self.kernel
            .extend((-radius..=radius).map(|x| weight(x) / total));
    }

    fn convolve_rows(&mut self, mask: &mut [u8], width: usize) {
        let radius = self.kernel.len() / 2;
        self.padded.clear();
        self.padded.resize(width + 2 * radius, 0.0);
        for row in mask.chunks_exact_mut(width).filter(|row| !is_empty(row)) {
            for (to, value) in self.padded[radius..].iter_mut().zip(&*row) {
                *to = f32::from(*value);
            }
            for (out, around) in row.iter_mut().zip(self.padded.windows(self.kernel.len())) {
                let products = around
                    .iter()
                    .zip(&self.kernel)
                    .map(|(value, weight)| value * weight);
                *out = (products.sum::<f32>() + 0.5) as u8;
            }
        }
    }

    /// Adds up whole rows, so that the columns are done at once.
    fn convolve_columns(&mut self, mask: &mut [u8], width: usize) {
        let radius = self.kernel.len() / 2;
        self.padded.clear();
        self.padded.resize(radius * width, 0.0);
        self.padded
            .extend(mask.iter().map(|value| f32::from(*value)));
        self.padded.resize(self.padded.len() + radius * width, 0.0);
        for (y, row) in mask.chunks_exact_mut(width).enumerate() {
            self.blurred.clear();
            self.blurred.resize(width, 0.0);
            let around = self.padded[y * width..].chunks_exact(width);
            for (values, weight) in around.zip(&self.kernel) {
                for (sum, value) in self.blurred.iter_mut().zip(values) {
                    *sum += value * weight;
                }
            }
            for (out, sum) in row.iter_mut().zip(&self.blurred) {
                *out = (sum + 0.5) as u8;
            }
        }
    }

    /// Three box filters in a row are close to a Gaussian. With an even window, the first two are off the center in
    /// opposite directions, and the third one is a pixel wider.
    fn boxes(&mut self, row: &mut [u8], window: usize) {
        let half = window / 2;
        let passes = if window % 2 == 1 {
            [(half, half); 3]
        } else {
            [(half, half - 1), (half - 1, half), (half, half)]
        };
        self.line.clear();
        self.line.extend(row.iter().map(|value| u64::from(*value)));
        let mut divisor = 1;
        for (before, after) in passes {
            divisor *= (before + after + 1) as u64;
            // `sums[i]` is the sum of everything before `i`.
            self.sums.clear();
            self.sums.push(0);
            let mut total = 0;
            self.sums.extend(self.line.iter().map(|value| {
                total += value;
                total
            }));
            let length = self.line.len();
            for (x, out) in self.line.iter_mut().enumerate() {
                let end = (x + after + 1).min(length);
                *out = self.sums[end] - self.sums[x.saturating_sub(before)];
            }
        }
        for (out, value) in row.iter_mut().zip(&self.line) {
            *out = ((value + divisor / 2) / divisor) as u8;
        }
    }
}

/// Most of the room around the text.
fn is_empty(row: &[u8]) -> bool {
    row.iter().all(|value| *value == 0)
}

fn transpose(from: &[u8], width: usize, to: &mut [u8]) {
    let height = from.len() / width;
    for (y, row) in from.chunks_exact(width).enumerate() {
        for (x, value) in row.iter().enumerate() {
            to[x * height + y] = *value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurred_squares_are_like_the_integral_of_a_gaussian() {
        for sigma in [1.5_f32, 2.0, 2.7, 4.0, 9.5] {
            let room = spread(sigma);
            let size = 20 + 2 * room;
            let mut mask = vec![0; size * size];
            for y in room..room + 20 {
                mask[y * size + room..][..20].fill(255);
            }
            Blur::default().run(&mut mask, size, size, sigma);

            // Boxes with whole numbers of pixels are not exactly as wide as they should be.
            let window = (sigma * 3.0 * std::f32::consts::TAU.sqrt() / 4.0 + 0.5).floor();
            let box_variance = |width: f32| (width * width - 1.0) / 12.0;
            let last = window + 1.0 - window % 2.0;
            let boxes = 2.0 * box_variance(window) + box_variance(last);
            assert!((boxes.sqrt() / sigma - 1.0).abs() < 0.1);
            // Three boxes come within about 3% of a Gaussian, in both directions.
            let (variance, allowed) = if sigma < 2.0 {
                (sigma * sigma, 4.0)
            } else {
                (boxes, 6.0)
            };
            // The integral also spreads each pixel over its own width.
            let sigma = (variance - 1.0 / 12.0).sqrt();

            // Of one dimension, by numerical integration.
            let value = |at: f32| {
                let steps = (0..2000).map(|step| step as f32 / 100.0 + 0.005);
                let sum: f32 = steps
                    .map(|x| (-(x - at).powi(2) / (2.0 * sigma * sigma)).exp())
                    .sum();
                sum / 100.0 / (sigma * std::f32::consts::TAU.sqrt())
            };
            for (y, row) in mask.chunks(size).enumerate() {
                for (x, blurred) in row.iter().enumerate() {
                    let at = |index: usize| index as f32 + 0.5 - room as f32;
                    let expected = value(at(x)) * value(at(y)) * 255.0;
                    let difference = (f32::from(*blurred) - expected).abs();
                    assert!(
                        difference < allowed,
                        "{sigma}: {x}, {y}, {blurred}, {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn small_kernels_have_the_right_width() {
        let mut blur = Blur::default();
        for sigma in [0.3, 0.5, 1.0, 1.9] {
            blur.make_kernel(sigma);
            let center = (blur.kernel.len() / 2) as f32;
            let weights = blur.kernel.iter().enumerate();
            let variance: f32 = weights
                .map(|(at, weight)| (at as f32 - center).powi(2) * weight)
                .sum();
            let found = variance.sqrt();
            assert!((found / sigma - 1.0).abs() < 0.05, "{sigma}: {found}");
        }
    }

    #[test]
    fn odd_numbers_are_harmless() {
        let mut blur = Blur::default();
        for sigma in [f32::NAN, f32::INFINITY, -1.0, 0.0, 1e9] {
            let mut mask = vec![255; 12];
            blur.run(&mut mask, 4, 3, sigma);
            blur.run(&mut [], 0, 0, sigma);
        }
        assert_eq!(spread(f32::NAN), 0);
        assert_eq!(spread(f32::INFINITY), 1596);
    }
}
