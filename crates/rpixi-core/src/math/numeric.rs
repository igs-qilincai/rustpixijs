/// `Math.max`: unlike `f32::max`, a NaN operand makes the result NaN.
pub(crate) fn max<T: PartialOrd + Copy>(a: T, b: T) -> T {
    if a >= b || is_nan(a) { a } else { b }
}

/// `Math.min`: unlike `f32::min`, a NaN operand makes the result NaN.
pub(crate) fn min<T: PartialOrd + Copy>(a: T, b: T) -> T {
    if a <= b || is_nan(a) { a } else { b }
}

fn is_nan<T: PartialOrd>(value: T) -> bool {
    value.partial_cmp(&value).is_none()
}

/// Reads a flat coordinate list the way JavaScript does: a missing entry is NaN, so a list of odd
/// length fails every comparison instead of panicking.
pub(crate) fn coordinate(points: &[f32], index: usize) -> f64 {
    points
        .get(index)
        .map_or(f64::NAN, |&value| f64::from(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_and_max_propagate_nan() {
        assert_eq!(max(1.0, 2.0), 2.0);
        assert_eq!(min(1.0, 2.0), 1.0);
        for (a, b) in [(f32::NAN, 1.0), (1.0, f32::NAN)] {
            assert!(max(a, b).is_nan());
            assert!(min(a, b).is_nan());
        }
    }
}
