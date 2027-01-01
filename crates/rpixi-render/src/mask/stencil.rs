//! What the values in the stencil mean.
//!
//! The lower bits count the masks around a pixel, like those of PixiJS. Masks that hide what is inside of them cannot be
//! counted: what they hide would look like the inside of the next mask. They take one of the upper bits instead, and so
//! do masks that have masks themselves. Everything is taken back at the end of a mask, so the stencil is 0 everywhere
//! between the frames.
//!
//! The counting is ported from PixiJS v8.24.0 src/rendering/mask/stencil/StencilMaskPipe.ts and
//! src/rendering/renderers/gpu/state/GpuStencilModesToPixi.ts (MIT, see THIRD_PARTY_NOTICES.md).

use wgpu::StencilOperation;

/// What drawing does to the stencil. It only happens, and something is only visible, where the stencil has the value of
/// [`TargetInfo::stencil_reference`](crate::registry::TargetInfo::stencil_reference).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StencilUse {
    pub operation: StencilOperation,
    /// The bits that are compared.
    pub read_mask: u8,
    /// The bits that the operation may change.
    pub write_mask: u8,
}

impl StencilUse {
    /// Changes nothing. This is what everything visible is drawn with.
    pub const TEST: Self = Self {
        operation: StencilOperation::Keep,
        read_mask: !0,
        write_mask: !0,
    };
}

impl Default for StencilUse {
    fn default() -> Self {
        Self::TEST
    }
}

/// Bits for anything but counting are not below this one, so that there is always room to count a few masks.
const LOWEST_BIT: u8 = 1 << 3;

/// What the things are for that are drawn now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Purpose {
    /// They are visible.
    #[default]
    Content,
    /// They are the shapes of a mask that is counted. Only the first one counts at a pixel.
    Count,
    /// They are the shapes of a mask with a bit of its own.
    Bit(u8, StencilOperation),
}

/// The stencil masks around what is drawn next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stencil {
    /// The value of pixels that are inside of all masks.
    reference: u8,
    /// The bits that do not count.
    taken: u8,
    /// The bits of masks that are being drawn. They already differ between pixels that are inside of all other masks.
    ignored: u8,
    purpose: Purpose,
}

/// How a mask is drawn, used and taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StencilMask {
    /// For drawing its shapes.
    pub shapes: Stencil,
    pub content: Stencil,
    /// For drawing the same shapes again, or something that covers them exactly once.
    pub undo: (u32, StencilUse),
}

impl Stencil {
    /// The reference value, and what to do where the stencil has it.
    pub const fn current(&self) -> (u32, StencilUse) {
        let read_mask = !self.ignored;
        let (reference, operation, write_mask) = match self.purpose {
            Purpose::Content => (self.reference, StencilOperation::Keep, !0),
            Purpose::Count => (self.reference, StencilOperation::IncrementClamp, !0),
            Purpose::Bit(bit, operation) => (self.reference | bit, operation, bit),
        };
        let stencil = StencilUse {
            operation,
            read_mask,
            write_mask,
        };
        (reference as u32, stencil)
    }

    /// Whether the shapes of a mask are drawn now, instead of something visible.
    pub fn draws_mask(&self) -> bool {
        self.purpose != Purpose::Content
    }

    /// The lowest bit that does not count.
    const fn limit(&self) -> u32 {
        1 << if self.taken == 0 {
            u8::BITS
        } else {
            self.taken.trailing_zeros()
        }
    }

    /// Begins a mask that shows what is inside of its shapes. `None` if the stencil has no more room.
    pub fn count(self) -> Option<StencilMask> {
        let limit = self.limit();
        let count = u32::from(self.reference) & (limit - 1);
        // The shapes of a counted mask have no masks.
        if count + 1 >= limit || self.purpose == Purpose::Count {
            return None;
        }
        let shapes = Self {
            purpose: Purpose::Count,
            ..self
        };
        let content = Self {
            reference: self.reference + 1,
            ..self
        };
        let undo = StencilUse {
            operation: StencilOperation::DecrementClamp,
            read_mask: !self.ignored,
            write_mask: !0,
        };
        Some(StencilMask {
            shapes,
            content,
            undo: (content.reference.into(), undo),
        })
    }

    /// Begins a mask that gets a bit of its own. Its shapes can have masks. `operation` is either
    /// [`StencilOperation::Replace`], or [`StencilOperation::Invert`] to hide what is drawn twice. `None` if the stencil
    /// has no more room.
    pub fn bit(self, inverse: bool, operation: StencilOperation) -> Option<StencilMask> {
        let limit = self.limit();
        let bit = (limit / 2) as u8;
        let count = u32::from(self.reference) & (limit - 1);
        if bit < LOWEST_BIT || count >= u32::from(bit) || self.purpose == Purpose::Count {
            return None;
        }
        let around = Self {
            taken: self.taken | bit,
            ..self
        };
        let shapes = Self {
            ignored: self.ignored | bit,
            purpose: Purpose::Bit(bit, operation),
            ..around
        };
        let content = Self {
            reference: self.reference | if inverse { 0 } else { bit },
            ..around
        };
        let undo = StencilUse {
            operation: StencilOperation::Zero,
            read_mask: !self.ignored,
            write_mask: bit,
        };
        Some(StencilMask {
            shapes,
            content,
            undo: ((self.reference | bit).into(), undo),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mask made of other masks, whose shapes are bits that say at which of the pixels they are.
    enum Shape {
        Plain(u8),
        Masked(Box<Mask>, Vec<Shape>),
    }

    struct Mask {
        inverse: bool,
        shapes: Vec<Shape>,
    }

    impl Mask {
        fn is_simple(&self) -> bool {
            !self.inverse
                && self
                    .shapes
                    .iter()
                    .all(|shape| matches!(shape, Shape::Plain(_)))
        }

        /// The pixels that are inside of it.
        fn inside(&self) -> u8 {
            let shapes = covered(&self.shapes);
            if self.inverse { !shapes } else { shapes }
        }
    }

    fn covered(shapes: &[Shape]) -> u8 {
        shapes.iter().fold(0, |all, shape| {
            all | match shape {
                Shape::Plain(pixels) => *pixels,
                Shape::Masked(mask, shapes) => mask.inside() & covered(shapes),
            }
        })
    }

    /// The stencil of eight pixels.
    #[derive(Default)]
    struct Pixels([u8; 8]);

    impl Pixels {
        /// Draws like a GPU. Returns the pixels that passed the test.
        fn draw(&mut self, (reference, stencil): (u32, StencilUse), pixels: u8) -> u8 {
            let mut passed = 0;
            for (index, value) in self.0.iter_mut().enumerate() {
                let is_equal = (*value ^ reference as u8) & stencil.read_mask == 0;
                if pixels >> index & 1 == 0 || !is_equal {
                    continue;
                }
                passed |= 1 << index;
                let new = match stencil.operation {
                    StencilOperation::IncrementClamp => value.saturating_add(1),
                    StencilOperation::DecrementClamp => value.saturating_sub(1),
                    StencilOperation::Replace => reference as u8,
                    StencilOperation::Invert => !*value,
                    StencilOperation::Zero => 0,
                    _ => *value,
                };
                *value = *value & !stencil.write_mask | new & stencil.write_mask;
            }
            passed
        }

        /// Draws the shapes of a mask, and returns how to go on.
        fn begin(&mut self, around: Stencil, mask: &Mask) -> Option<StencilMask> {
            let plan = if mask.is_simple() {
                around.count()
            } else {
                around.bit(mask.inverse, StencilOperation::Replace)
            }?;
            self.shapes(plan.shapes, &mask.shapes)?;
            Some(plan)
        }

        fn shapes(&mut self, around: Stencil, shapes: &[Shape]) -> Option<()> {
            for shape in shapes {
                match shape {
                    Shape::Plain(pixels) => {
                        self.draw(around.current(), *pixels);
                    }
                    Shape::Masked(mask, shapes) => {
                        let plan = self.begin(around, mask)?;
                        self.shapes(plan.content, shapes)?;
                        self.draw(plan.undo, !0);
                    }
                }
            }
            Some(())
        }

        /// Nests masks, and compares what is visible in each of them and behind it.
        fn nest(&mut self, around: Stencil, visible: u8, masks: &[Mask]) -> Option<()> {
            assert_eq!(self.draw(around.current(), !0), visible);
            let Some((mask, others)) = masks.split_first() else {
                return Some(());
            };
            let plan = self.begin(around, mask)?;
            self.nest(plan.content, visible & mask.inside(), others)?;
            if mask.is_simple() {
                let (reference, stencil) = plan.undo;
                for shape in &mask.shapes {
                    if let Shape::Plain(pixels) = shape {
                        self.draw((reference, stencil), *pixels);
                    }
                }
            } else {
                self.draw(plan.undo, !0);
            }
            assert_eq!(self.draw(around.current(), !0), visible);
            Some(())
        }
    }

    fn random_mask(next: &mut impl FnMut() -> u32, depth: u32) -> Mask {
        let shapes = (0..next() % 4)
            .map(|_| {
                if depth > 0 && next().is_multiple_of(3) {
                    let mask = random_mask(next, depth - 1);
                    Shape::Masked(Box::new(mask), random_mask(next, depth - 1).shapes)
                } else {
                    Shape::Plain(next() as u8)
                }
            })
            .collect();
        Mask {
            inverse: next().is_multiple_of(3),
            shapes,
        }
    }

    #[test]
    fn any_masks_can_be_nested() {
        let mut state = 1_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state >> 8
        };
        let mut complete = 0;
        for _ in 0..2000 {
            let masks: Vec<_> = (0..next() % 5).map(|_| random_mask(&mut next, 2)).collect();
            let mut pixels = Pixels::default();
            if pixels.nest(Stencil::default(), !0, &masks).is_some() {
                complete += 1;
                assert_eq!(pixels.0, [0; 8]);
            }
        }
        assert!(complete > 1500, "{complete}");
    }

    #[test]
    fn there_is_room_for_many_masks() {
        let levels = |mut stencil: Stencil, next: fn(Stencil) -> Option<StencilMask>| {
            (0..1000)
                .map_while(|_| {
                    stencil = next(stencil)?.content;
                    Some(())
                })
                .count()
        };
        assert_eq!(levels(Stencil::default(), Stencil::count), 255);
        let hide = |stencil: Stencil| stencil.bit(true, StencilOperation::Replace);
        assert_eq!(levels(Stencil::default(), hide), 5);
        let hidden = hide(Stencil::default()).unwrap().content;
        assert_eq!(levels(hidden, Stencil::count), 127);
    }

    /// Drawn as a fan of triangles, which overlap outside of the polygon.
    #[test]
    fn what_is_drawn_twice_can_be_hidden() {
        for inverse in [false, true] {
            let mut pixels = Pixels::default();
            let plan = Stencil::default().bit(inverse, StencilOperation::Invert);
            let plan = plan.unwrap();
            for triangle in [0b0011_1100, 0b0000_1110, 0b0000_0011] {
                pixels.draw(plan.shapes.current(), triangle);
            }
            let inside = 0b0011_0001;
            let visible = pixels.draw(plan.content.current(), !0);
            assert_eq!(visible, if inverse { !inside } else { inside });
            for triangle in [0b0011_1100, 0b0000_1110, 0b0000_0011] {
                pixels.draw(plan.undo, triangle);
            }
            assert_eq!(pixels.0, [0; 8]);
        }
    }
}
