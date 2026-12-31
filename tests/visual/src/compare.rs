//! Decides whether a captured picture matches its reference.

use std::fmt;

use serde::Deserialize;

use crate::frame::Frame;
use crate::pixelmatch::{THRESHOLD, pixelmatch};

/// At most `max_diff` pixels may have a channel that is off by more than `tolerance`.
///
/// The upstream measure weighs colors by how bright they look and takes green on blue for equal, so
/// that whole shapes could be missing. This one catches them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strict {
    pub tolerance: u8,
    pub max_diff: u32,
}

impl Strict {
    pub fn is_off(self, a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > self.tolerance)
    }

    /// The two pictures upstream keeps per scene stay within this, except where they contradict each
    /// other. So does what PixiJS 8.24.0 draws, except for a few scenes whose entries say why.
    pub const fn default_for(max_diff: u32) -> Self {
        Self {
            tolerance: 4,
            max_diff,
        }
    }
}

/// What a picture has to fulfil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Pixels that may differ by the upstream measure.
    pub max_diff: u32,
    pub strict: Strict,
    /// For expected pictures that are empty: the control variant of the scene has to differ from the
    /// scene itself in at least this many pixels, which proves that the content could be drawn.
    pub control: Option<u32>,
}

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
    Strict {
        off: usize,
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
            Self::Strict {
                off,
                limit,
                tolerance,
            } => write!(
                f,
                "{off} pixels are off by more than {tolerance} levels, at most {limit} are allowed"
            ),
            Self::Control {
                different,
                required,
            } => write!(
                f,
                "the control picture differs in {different} pixels, at least {required} are required"
            ),
            Self::ControlMissing => f.write_str("there is no control picture"),
        }
    }
}

#[derive(Debug)]
pub struct Outcome {
    /// Pixels that differ by the upstream measure, `None` when the sizes do not match.
    pub different: Option<usize>,
    /// Pixels that differ, but were taken for anti-aliasing.
    pub antialiased: usize,
    /// Pixels that [`Strict`] counts.
    pub off: usize,
    pub failures: Vec<Failure>,
    /// The picture pixelmatch draws, with the pixels only [`Strict`] objects to in magenta.
    pub diff: Option<Frame>,
}

/// Compares a picture with its reference. `control` is the picture of the control variant, which
/// only scenes with [`Limits::control`] have.
pub fn compare(
    expected: &Frame,
    actual: &Frame,
    limits: &Limits,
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
    if comparison.different > limits.max_diff as usize {
        failures.push(Failure::TooDifferent {
            different: comparison.different,
            limit: limits.max_diff,
        });
    }
    let strict = limits.strict;
    let pixels = expected.pixels().zip(actual.pixels());
    let off: Vec<_> = pixels.map(|(a, b)| strict.is_off(a, b)).collect();
    let off_count = off.iter().filter(|off| **off).count();
    if off_count > strict.max_diff as usize {
        failures.push(Failure::Strict {
            off: off_count,
            limit: strict.max_diff,
            tolerance: strict.tolerance,
        });
    }
    failures.extend(
        limits
            .control
            .and_then(|required| check_control(required, actual, control)),
    );

    let mut off = off.into_iter();
    let diff = comparison.diff.map(|_, _, color| {
        let only_strict = off.next() == Some(true) && color != [255, 0, 0, 255];
        if only_strict {
            [255, 0, 255, 255]
        } else {
            color
        }
    });
    Outcome {
        different: Some(comparison.different),
        antialiased: comparison.antialiased,
        off: off_count,
        failures,
        diff: Some(diff),
    }
}

fn check_control(required: u32, actual: &Frame, control: Option<&Frame>) -> Option<Failure> {
    let Some(control) = control else {
        return Some(Failure::ControlMissing);
    };
    // A control of another size is as useless as an empty one.
    let different = pixelmatch(control, actual, THRESHOLD).map_or(0, |c| c.different);
    (different < required as usize).then_some(Failure::Control {
        different,
        required,
    })
}

/// Whether a scene that draws nothing would pass for this reference. Such scenes need a control.
pub fn accepts_empty(expected: &Frame, limits: &Limits, background: [u8; 4]) -> bool {
    let limits = Limits {
        control: None,
        ..*limits
    };
    Frame::filled(expected.width(), expected.height(), background)
        .is_ok_and(|empty| compare(expected, &empty, &limits, None).failures.is_empty())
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

    const LIMITS: Limits = Limits {
        max_diff: 100,
        strict: Strict::default_for(100),
        control: None,
    };

    fn failures(expected: &Frame, actual: &Frame) -> Vec<Failure> {
        compare(expected, actual, &LIMITS, None).failures
    }

    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn accepts_the_same_picture() {
        assert!(failures(&picture(20, RED), &picture(20, RED)).is_empty());
    }

    #[test]
    fn rejects_blank_shifted_and_recolored_pictures() {
        let expected = picture(20, RED);
        let blank = Frame::filled(128, 128, BACKGROUND).unwrap();
        assert!(failures(&expected, &blank).contains(&Failure::Blank));
        for wrong in [picture(24, RED), picture(20, [0, 0, 255, 255])] {
            let found = failures(&expected, &wrong);
            assert!(
                matches!(
                    found[..],
                    [Failure::TooDifferent { .. }, Failure::Strict { .. }]
                ),
                "{found:?}"
            );
        }
    }

    #[test]
    fn rejects_another_size() {
        let actual = Frame::filled(128, 127, BACKGROUND).unwrap();
        assert_eq!(
            failures(&picture(20, RED), &actual),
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
        assert_eq!(failures(&expected, &blank), [Failure::Blank]);
    }

    #[test]
    fn strict_sees_what_the_upstream_measure_does_not() {
        // The green of `graphics-roundrect` counts as equal to the background.
        let expected = picture(20, [0x22, 0xbb, 0x55, 255]);
        let wrong = picture(80, [0x22, 0xbb, 0x55, 255]);
        let outcome = compare(&expected, &wrong, &LIMITS, None);
        assert_eq!(outcome.different, Some(0));
        let expected = Failure::Strict {
            off: 3200,
            limit: 100,
            tolerance: 4,
        };
        assert_eq!(outcome.failures, [expected]);
        let diff = outcome.diff.unwrap();
        assert_eq!(diff.pixel(20, 30), Some([255, 0, 255, 255]));
        assert_ne!(diff.pixel(0, 0), diff.pixel(20, 30));
    }

    #[test]
    fn empty_references_need_a_visible_control() {
        let empty = Frame::filled(128, 128, BACKGROUND).unwrap();
        assert!(accepts_empty(&empty, &LIMITS, BACKGROUND));
        assert!(!accepts_empty(&picture(20, RED), &LIMITS, BACKGROUND));
        let yellow = Frame::filled(128, 128, [255, 255, 0, 255]).unwrap();
        assert!(!accepts_empty(&yellow, &LIMITS, BACKGROUND));

        let limits = Limits {
            control: Some(500),
            ..LIMITS
        };
        let run = |control: Option<&Frame>| compare(&empty, &empty, &limits, control).failures;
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
