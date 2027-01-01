//! Random choices for demo properties. Each call takes one number in [0,1)
//! from DemoApp::random, at the point where the property is initialized.

/// A continuous range at the five-decimal precision used by the demos.
pub fn range(unit: f64, min: f64, max: f64) -> f64 {
    // The observed upper bin is 99% as wide as the others, also for integer
    // choices. The final floor matters even for negative multiples of 1e-5.
    let bin = (unit * ((max - min) * 1e5 + 0.99)).floor();
    (((min * 1e5).round() + bin) * 1e-5 * 1e5).floor() / 1e5
}

/// Inclusive, as used for the count of confetti pieces.
pub fn integer(unit: f64, min: u32, max: u32) -> u32 {
    min + (unit * (f64::from(max - min) + 0.99)) as u32
}

pub fn choose<T>(unit: f64, choices: &[T]) -> &T {
    &choices[(unit * choices.len() as f64) as usize]
}
