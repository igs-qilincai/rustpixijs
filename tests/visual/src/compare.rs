//! Decides whether a captured picture matches its reference.

use std::fmt;

use crate::frame::Frame;
use crate::manifest::Guard;
use crate::pixelmatch::{THRESHOLD, pixelmatch};

/// Channel difference from which a pixel counts as off in [`Outcome::off`].
pub const OFF_TOLERANCE: u8 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    SizeMismatch {
        expected: (u32, u32),
        actual: (u32, u32),
    },
    /// The output is a single color although the reference is not.
    Blank,
    TooDifferent {
        different: usize,
        limit: u32,
    },
    Guard {
        different: usize,
        limit: u32,
        tolerance: u8,
    },
    /// The control picture shows nothing either, so an empty output proves nothing.
    Control {
        different: usize,
        required: u32,
    },
    ControlMissing,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SizeMismatch { expected, actual } => write!(
                f,
                "size is {}x{}, expected {}x{}",
                actual.0, actual.1, expected.0, expected.1
            ),
            Self::Blank => f.write_str("the picture is a single color"),
            Self::TooDifferent { different, limit } => {
                write!(f, "{different} pixels differ, at most {limit} are allowed")
            }
            Self::Guard {
                different,
                limit,
                tolerance,
            } => write!(
                f,
                "guard: {different} pixels are off by more than {tolerance} levels, at most {limit} are allowed"
            ),
            Self::Control {
                different,
                required,
            } => write!(
                f,
                "guard: the control picture differs in {different} pixels, at least {required} are required"
            ),
            Self::ControlMissing => f.write_str("guard: there is no control picture"),
        }
    }
}

#[derive(Debug)]
pub struct Outcome {
    /// Pixels that differ by the upstream measure, `None` when the sizes do not match.
    pub different: Option<usize>,
    /// Pixels that differ, but were taken for anti-aliasing.
    pub antialiased: usize,
    /// Pixels with a channel that is off by more than [`OFF_TOLERANCE`]. The upstream measure is
    /// lenient (it accepts green on blue in `graphics-roundrect`), so this is reported as a hint.
    pub off: usize,
    pub failures: Vec<Failure>,
    pub diff: Option<Frame>,
}

/// Compares a picture with its reference. `control` is the picture of the control variant, which
/// only scenes with [`Guard::Control`] have.
pub fn compare(
    expected: &Frame,
    actual: &Frame,
    max_diff: u32,
    guard: Option<&Guard>,
    control: Option<&Frame>,
) -> Outcome {
    let comparison = match pixelmatch(expected, actual, THRESHOLD) {
        Ok(comparison) => comparison,
        Err(mismatch) => {
            return Outcome {
                different: None,
                antialiased: 0,
                off: 0,
                failures: vec![Failure::SizeMismatch {
                    expected: mismatch.left,
                    actual: mismatch.right,
                }],
                diff: None,
            };
        }
    };

    let mut failures = Vec::new();
    if actual.is_uniform() && !expected.is_uniform() {
        failures.push(Failure::Blank);
    }
    if comparison.different > max_diff as usize {
        failures.push(Failure::TooDifferent {
            different: comparison.different,
            limit: max_diff,
        });
    }
    failures.extend(guard.and_then(|guard| check_guard(guard, expected, actual, control)));

    Outcome {
        different: Some(comparison.different),
        antialiased: comparison.antialiased,
        off: count_off(expected, actual, OFF_TOLERANCE),
        failures,
        diff: Some(comparison.diff),
    }
}

fn check_guard(
    guard: &Guard,
    expected: &Frame,
    actual: &Frame,
    control: Option<&Frame>,
) -> Option<Failure> {
    match *guard {
        Guard::Strict {
            tolerance,
            max_diff,
        } => {
            let different = count_off(expected, actual, tolerance);
            (different > max_diff as usize).then_some(Failure::Guard {
                different,
                limit: max_diff,
                tolerance,
            })
        }
        Guard::Control { min_diff } => {
            let Some(control) = control else {
                return Some(Failure::ControlMissing);
            };
            // A control of another size is as useless as an empty one.
            let different = pixelmatch(control, actual, THRESHOLD).map_or(0, |c| c.different);
            (different < min_diff as usize).then_some(Failure::Control {
                different,
                required: min_diff,
            })
        }
    }
}

fn count_off(a: &Frame, b: &Frame, tolerance: u8) -> usize {
    a.pixels()
        .zip(b.pixels())
        .filter(|(a, b)| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > tolerance))
        .count()
}

/// Whether a picture of a single color would pass for this reference. Such scenes need a guard.
pub fn accepts_blank(expected: &Frame, max_diff: u32, background: [u8; 4]) -> bool {
    [expected.dominant_color(), background]
        .into_iter()
        .filter_map(|color| Frame::filled(expected.width(), expected.height(), color).ok())
        .filter_map(|blank| pixelmatch(expected, &blank, THRESHOLD).ok())
        .any(|comparison| comparison.different <= max_diff as usize)
}

/// Expected, actual and difference picture next to each other.
pub fn side_by_side(expected: &Frame, actual: &Frame, diff: Option<&Frame>) -> Option<Frame> {
    const GAP: u32 = 4;
    let panels = [Some(expected), Some(actual), diff];
    let height = panels.iter().flatten().map(|p| p.height()).max()?;
    let width = panels
        .iter()
        .flatten()
        .map(|p| p.width() + GAP)
        .sum::<u32>()
        - GAP;
    let mut rgba = [0, 0, 0, 255].repeat(width as usize * height as usize);
    let mut left = 0;
    for panel in panels.into_iter().flatten() {
        let row = panel.width() as usize * 4;
        for (y, source) in panel.rgba().chunks_exact(row).enumerate() {
            let start = (y * width as usize + left as usize) * 4;
            rgba[start..start + row].copy_from_slice(source);
        }
        left += panel.width() + GAP;
    }
    Frame::new(width, height, rgba).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKGROUND: [u8; 4] = [0x10, 0x99, 0xbb, 255];

    /// A 40x40 square on the default background.
    fn picture(left: u32, color: [u8; 4]) -> Frame {
        Frame::filled(128, 128, BACKGROUND)
            .unwrap()
            .map(|x, y, background| {
                if (left..left + 40).contains(&x) && (30..70).contains(&y) {
                    color
                } else {
                    background
                }
            })
    }

    fn failures(expected: &Frame, actual: &Frame, guard: Option<Guard>) -> Vec<Failure> {
        compare(expected, actual, 100, guard.as_ref(), None).failures
    }

    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn accepts_the_same_picture() {
        assert!(failures(&picture(20, RED), &picture(20, RED), None).is_empty());
    }

    #[test]
    fn rejects_blank_shifted_and_recolored_pictures() {
        let expected = picture(20, RED);
        let blank = Frame::filled(128, 128, BACKGROUND).unwrap();
        assert!(failures(&expected, &blank, None).contains(&Failure::Blank));
        let shifted = failures(&expected, &picture(24, RED), None);
        assert!(
            matches!(shifted[..], [Failure::TooDifferent { .. }]),
            "{shifted:?}"
        );
        let recolored = failures(&expected, &picture(20, [0, 0, 255, 255]), None);
        assert!(
            matches!(recolored[..], [Failure::TooDifferent { .. }]),
            "{recolored:?}"
        );
    }

    #[test]
    fn rejects_another_size() {
        let actual = Frame::filled(128, 127, BACKGROUND).unwrap();
        assert_eq!(
            failures(&picture(20, RED), &actual, None),
            [Failure::SizeMismatch {
                expected: (128, 128),
                actual: (128, 127)
            }]
        );
    }

    #[test]
    fn rejects_blank_even_within_the_limit() {
        // Nine pixels of content are far below the limit of 100.
        let dot = |x, y| (60..63).contains(&x) && (60..63).contains(&y);
        let expected = Frame::filled(128, 128, BACKGROUND)
            .unwrap()
            .map(|x, y, c| if dot(x, y) { RED } else { c });
        let blank = Frame::filled(128, 128, BACKGROUND).unwrap();
        assert_eq!(failures(&expected, &blank, None), [Failure::Blank]);
        assert!(accepts_blank(&expected, 100, BACKGROUND));
        assert!(!accepts_blank(&picture(20, RED), 100, BACKGROUND));
    }

    #[test]
    fn strict_guard_sees_what_the_upstream_measure_does_not() {
        // The green of `graphics-roundrect` counts as equal to the background.
        let expected = picture(20, [0x22, 0xbb, 0x55, 255]);
        let wrong = picture(80, [0x22, 0xbb, 0x55, 255]);
        assert!(failures(&expected, &wrong, None).is_empty());
        let guard = Guard::Strict {
            tolerance: 8,
            max_diff: 100,
        };
        assert!(matches!(
            failures(&expected, &wrong, Some(guard))[..],
            [Failure::Guard {
                different: 3200,
                ..
            }]
        ));
    }

    #[test]
    fn control_guard_needs_a_visible_control() {
        let empty = Frame::filled(128, 128, BACKGROUND).unwrap();
        let guard = Guard::Control { min_diff: 500 };
        let run =
            |control: Option<&Frame>| compare(&empty, &empty, 100, Some(&guard), control).failures;
        assert_eq!(run(None), [Failure::ControlMissing]);
        assert!(matches!(run(Some(&empty))[..], [Failure::Control { .. }]));
        assert!(run(Some(&picture(20, RED))).is_empty());
    }

    #[test]
    fn puts_panels_of_different_sizes_side_by_side() {
        let small = Frame::filled(2, 1, RED).unwrap();
        let large = Frame::filled(3, 4, BACKGROUND).unwrap();
        let joined = side_by_side(&small, &large, None).unwrap();
        assert_eq!(joined.size(), (9, 4));
        assert_eq!(joined.pixel(1, 0), Some(RED));
        assert_eq!(joined.pixel(1, 1), Some([0, 0, 0, 255]));
        assert_eq!(joined.pixel(6, 3), Some(BACKGROUND));
    }
}
